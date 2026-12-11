//! The policy file's reading, its parse, and where its packages are found.

use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;

use super::parse::parse_policy;
use super::*;
use crate::resolver::test_tree::MemoryTree;
use crate::resolver::{BUILTINS, gro_module_path};
use crate::test_support::TestDir;

/// The message of the fault `text` is refused for.
fn fault(text: &str) -> String {
    match parse_policy(text.as_bytes()) {
        Ok(policy) => panic!("{text}: {policy:?}"),
        Err(fault) => fault.to_string(),
    }
}

/// `text`'s packages.
fn packages(text: &str) -> Vec<(String, AcceptedGrants)> {
    parse_policy(text.as_bytes()).unwrap().packages
}

/// A policy accepts each package what its entry lists, in the file's order,
/// and none is a policy too.
#[test]
fn a_policy_lists_what_each_package_is_accepted() {
    assert_eq!(packages(r#"{"packages": {}}"#), []);
    let all = AcceptedGrants {
        args: Some(ArgsGrant {}),
        exit: Some(ExitGrant {}),
        stdout: Some(StdoutGrant {}),
        stderr: Some(StderrGrant {}),
        fs: None,
    };
    assert_eq!(
        packages(
            r#"{"packages": {
                "z": {"stdout": true},
                "@a/b.c": {"args": true, "exit": true, "stdout": true, "stderr": true}
            }}"#
        ),
        [
            (
                "z".to_owned(),
                AcceptedGrants {
                    stdout: Some(StdoutGrant {}),
                    ..AcceptedGrants::default()
                }
            ),
            ("@a/b.c".to_owned(), all),
        ]
    );
}

/// Each kind of grant is accepted alone by its own key.
#[test]
fn each_acceptable_kind_is_accepted_alone() {
    let kinds = [
        Capability::Args,
        Capability::Exit,
        Capability::Stdout,
        Capability::Stderr,
        Capability::Env,
        Capability::Fs,
        Capability::Spawn,
    ];
    for kind in kinds.into_iter().filter(|kind| is_acceptable(*kind)) {
        let value = if kind == Capability::Fs {
            "{\"temp\": true}"
        } else {
            "true"
        };
        let entry = format!("{{\"packages\": {{\"a\": {{\"{kind}\": {value}}}}}}}");
        let [(_, accepted)] = &packages(&entry)[..] else {
            panic!("{entry}");
        };
        for other in kinds {
            assert_eq!(accepted.accepts(other), other == kind, "{kind}, {other}");
        }
    }
}

/// A file that's no policy is refused, each fault naming where it is.
#[test]
fn a_fault_names_its_json_path() {
    for (text, expected) in [
        ("[]", "it must be an object"),
        ("true", "it must be an object"),
        ("null", "it must be an object"),
        (
            "{}",
            "it accepts nothing: name \"packages\" or \"tasks\", or remove the file",
        ),
        (
            r#"{"packages": {}, "version": 1}"#,
            "version isn't a key here: the ones taken are \"packages\" and \"tasks\"",
        ),
        (
            r#"{"a b": {}}"#,
            "[\"a b\"] isn't a key here: the ones taken are \"packages\" and \"tasks\"",
        ),
        (
            r#"{"packages": {}, "packages": {}}"#,
            "packages is given twice",
        ),
        (
            r#"{"packages": {}, "\u0070ackages": {}}"#,
            "packages is given twice",
        ),
        (
            r#"{"packages": {"a": {"args": true}, "\u0061": {"exit": true}}}"#,
            "packages[\"a\"] is given twice",
        ),
        (r#"{"packages": []}"#, "packages must be an object"),
        (r#"{"packages": true}"#, "packages must be an object"),
        (
            r#"{"packages": {"a": true}}"#,
            "packages[\"a\"] must be an object",
        ),
        (
            r#"{"packages": {"a": {}}}"#,
            "packages[\"a\"] accepts nothing: name a grant or remove the entry",
        ),
        (
            r#"{"packages": {"a": {"args": true}, "a": {"exit": true}}}"#,
            "packages[\"a\"] is given twice",
        ),
        (
            r#"{"packages": {"a": {"args": true, "args": true}}}"#,
            "packages[\"a\"].args is given twice",
        ),
        (
            r#"{"packages": {"a": {"args": true}, "b": {"exit": true, "exit": true}}}"#,
            "packages[\"b\"].exit is given twice",
        ),
    ] {
        assert_eq!(fault(text), expected, "{text}");
    }
    for value in [
        "false", "1", "-1", "1.5", "null", "\"true\"", "[true]", "{}",
    ] {
        for kind in ["args", "exit", "stdout", "stderr"] {
            assert_eq!(
                fault(&format!(
                    "{{\"packages\": {{\"a\": {{\"{kind}\": {value}}}}}}}"
                )),
                format!("packages[\"a\"].{kind} must be true"),
                "{value}"
            );
        }
    }
    for text in [
        "",
        "{",
        r#"{"packages": {}} x"#,
        "{'packages': {}}",
        "\u{feff}{}",
    ] {
        let message = fault(text);
        assert!(message.starts_with("it isn't valid JSON: "), "{message}");
    }
}

/// A kind no package can be accepted is refused as such, the grants and the
/// host modules not built yet alike, whatever it holds; one that needs no
/// grant says so; and a key that's none says what is.
#[test]
fn a_kind_no_package_can_be_accepted_is_refused() {
    let key = |key: &str, value: &str| {
        fault(&format!(
            "{{\"packages\": {{\"a\": {{\"{key}\": {value}}}}}}}"
        ))
    };
    for value in ["true", "[\"HOME\"]", "{}"] {
        for kind in ["env", "spawn", "net", "watch", "stdin"] {
            assert_eq!(
                key(kind, value),
                format!(
                    "packages[\"a\"].{kind} can't be accepted for a package yet, only args, exit, \
                     stdout, stderr, and fs can"
                )
            );
        }
        let mut free = 0;
        for builtin in BUILTINS.iter().filter(|builtin| builtin.grant.is_none()) {
            let name = gro_module_path(builtin.specifier).unwrap();
            let name = name.strip_suffix(".ts").unwrap();
            assert_eq!(
                key(name, value),
                format!(
                    "packages[\"a\"].{name} needs no grant, so every package may import it: \
                     remove it"
                )
            );
            free += 1;
        }
        assert!(free > 0);
        for (unknown, path) in [
            ("process", ".process"),
            ("", "[\"\"]"),
            ("Args", ".Args"),
            ("args.ts", "[\"args.ts\"]"),
            ("@fuzdev/gro/args.ts", "[\"@fuzdev/gro/args.ts\"]"),
        ] {
            assert_eq!(
                key(unknown, value),
                format!(
                    "packages[\"a\"]{path} is no kind of grant: a package can be accepted args, \
                     exit, stdout, stderr, and fs"
                )
            );
        }
    }
}

/// A key is a package's whole name in npm's ASCII form, so none reads as
/// another or as more than a name, uppercase taken; and Gro's is none.
#[test]
fn a_key_is_one_package_s_name() {
    let entry = |name: &str| {
        format!(
            "{{\"packages\": {{{}: {{\"args\": true}}}}}}",
            serde_json::Value::from(name)
        )
    };
    for name in [
        "",
        ".",
        "..",
        ".bin",
        "a/b",
        "a/",
        "/a",
        "./a",
        "../a",
        "@a",
        "@a/",
        "@a/b/c",
        "@a/..",
        "a%62",
        "a\\b",
        "a>b",
        "a *",
        "*",
        "@a/*",
        "a b",
        " a",
        "a\t",
        "a\n",
        "a\u{a0}",
        "a\u{0}",
        "a\u{1b}[31m",
        // a bidi override, a Cyrillic homoglyph, a blank filler
        "a\u{202e}b",
        "\u{441}hal",
        "\u{3164}",
        "a\u{3164}",
        "\u{fc}",
        "@a/\u{fc}",
        // npm's legacy characters
        "a!",
        "a(b)",
        "a'b",
        // each part starts with a letter or a digit
        "_a",
        "-a",
        "~a",
        "@_a/b",
        "@a/_b",
        "@a/.b",
        "@.a/b",
        "@-a/b",
    ] {
        assert_eq!(
            fault(&entry(name)),
            format!(
                "packages[{}] names no package: a key is a package's whole name in npm's ASCII \
                 form, of letters, digits, '.', '_', '~', and '-', each part starting with a \
                 letter or a digit, scoped or not",
                serde_json::Value::from(name)
            ),
            "{name}"
        );
    }
    assert_eq!(
        fault(&entry("@fuzdev/gro")),
        "packages[\"@fuzdev/gro\"] is Gro itself, whose library holds no grant, whatever a \
         policy accepts"
    );
    for name in [
        "a",
        "a.b",
        "a-b_c~d",
        "@a/b",
        "@fuzdev/gro_x",
        "A",
        "React",
        "@Scope/Name.js",
        "0a",
        "a.",
        "a_",
        "a~",
        "@a0/9-b",
    ] {
        assert_eq!(packages(&entry(name)).len(), 1, "{name}");
    }
}

/// Every name a policy key takes is one resolution takes, so an entry never
/// names what no lookup can find. Every string up to five characters over
/// the characters the two rules read differently is held to both.
#[test]
fn a_key_s_name_is_a_package_name_resolution_takes() {
    const ALPHABET: [char; 14] = [
        'a', 'Z', '0', '.', '_', '~', '-', '/', '@', '%', '\\', '!', ' ', '\u{fc}',
    ];
    let mut names = vec![String::new()];
    let (mut taken, mut scoped) = (0, 0);
    for _ in 0..5 {
        names = names
            .iter()
            .flat_map(|name| {
                ALPHABET.iter().map(move |c| {
                    let mut longer = name.clone();
                    longer.push(*c);
                    longer
                })
            })
            .collect();
        for name in &names {
            if is_npm_name(name) {
                assert!(crate::resolver::is_package_name(name), "{name:?}");
                taken += 1;
                scoped += usize::from(name.starts_with('@'));
            }
        }
    }
    // the enumeration reaches scoped names, so the scoped branch is held too
    assert!(taken > 0 && scoped > 0);
}

/// The fault [`read_policy`] refuses `root`'s file for.
fn refused(root: &Path) -> PolicyFault {
    let error = read_policy(root).unwrap_err();
    assert_eq!(error.path, root.join(POLICY_FILE));
    assert_eq!(
        error.to_string(),
        format!("{}: {}", error.path.display(), error.fault)
    );
    error.fault
}

/// A project with no file has no packages; one that's there is read, and one
/// that isn't a regular file, is too large, or can't be read is refused, never
/// taken as absent: a symlink, to a policy or to nothing, a directory, a FIFO,
/// which is never waited on, and a socket.
#[test]
fn a_file_that_s_there_is_read_or_refused() {
    let dir = TestDir::on_disk("policy_read");
    let root = dir.path();
    let path = root.join(POLICY_FILE);
    assert_eq!(read_policy(root).unwrap(), None);

    std::fs::write(&path, r#"{"packages": {"a": {"args": true}}}"#).unwrap();
    assert_eq!(read_policy(root).unwrap().unwrap().packages.len(), 1);
    let mut text = r#"{"packages": {"a": {"args": true}}}"#.to_owned();
    let size = usize::try_from(MAX_POLICY_SIZE).unwrap();
    text.push_str(&" ".repeat(size - text.len()));
    std::fs::write(&path, &text).unwrap();
    assert_eq!(read_policy(root).unwrap().unwrap().packages.len(), 1);
    text.push(' ');
    std::fs::write(&path, &text).unwrap();
    assert!(matches!(refused(root), PolicyFault::TooLarge));
    assert_eq!(
        refused(root).to_string(),
        "it's larger than 1 MiB, the most a policy may be"
    );
    std::fs::remove_file(&path).unwrap();

    std::fs::write(root.join("real.json"), r#"{"packages": {}}"#).unwrap();
    for target in ["real.json", "missing.json", POLICY_FILE] {
        symlink(target, &path).unwrap();
        assert!(matches!(refused(root), PolicyFault::Symlink), "{target}");
        std::fs::remove_file(&path).unwrap();
    }

    std::fs::create_dir(&path).unwrap();
    assert!(matches!(refused(root), PolicyFault::NotAFile));
    std::fs::remove_dir(&path).unwrap();

    let made = std::process::Command::new("mkfifo").arg(&path).status();
    assert!(made.unwrap().success());
    assert!(matches!(refused(root), PolicyFault::NotAFile));
    std::fs::remove_file(&path).unwrap();

    std::fs::write(&path, "nope").unwrap();
    assert!(matches!(refused(root), PolicyFault::Json(_)));
    std::fs::write(&path, b"{\"packages\": {\"\xff\": {}}}").unwrap();
    assert!(matches!(refused(root), PolicyFault::Json(_)));
    std::fs::write(&path, r#"{"packages": 1}"#).unwrap();
    assert!(matches!(refused(root), PolicyFault::Shape(_)));
    // root reads whatever the mode says
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&path).is_err() {
        assert!(matches!(refused(root), PolicyFault::Unreadable(_)));
    }
    std::fs::remove_file(&path).unwrap();
    assert_eq!(read_policy(root).unwrap(), None);
}

/// A file with another name is refused, wherever that name is, since the
/// box leaves out only the name in the root; one whose other name is gone
/// is read again.
#[test]
fn a_hard_linked_file_is_refused() {
    let dir = TestDir::on_disk("policy_linked");
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("src")).unwrap();
    let path = root.join(POLICY_FILE);
    std::fs::write(&path, r#"{"packages": {}}"#).unwrap();
    assert_eq!(read_policy(&root).unwrap(), Some(Policy::default()));
    for other in [root.join("src/other.json"), dir.path().join("outside.json")] {
        std::fs::hard_link(&path, &other).unwrap();
        assert!(matches!(refused(&root), PolicyFault::Linked));
        assert_eq!(
            refused(&root).to_string(),
            "it has another name (a hard link), and a run that can write that name could change \
             the policy"
        );
        std::fs::remove_file(&other).unwrap();
        assert_eq!(read_policy(&root).unwrap(), Some(Policy::default()));
    }
}

/// A file is read only with one link: a count of 0, which no file made on
/// disk here reads, can't say whether another name holds it, and more than
/// one is another name.
#[test]
fn a_link_count_other_than_one_is_refused() {
    assert!(check_links(1).is_ok());
    let zero = check_links(0).unwrap_err();
    assert!(matches!(zero, PolicyFault::ZeroLinks));
    assert_eq!(
        zero.to_string(),
        "its link count reads 0, so gro can't tell whether it has another name"
    );
    for links in [2, u64::MAX] {
        assert!(matches!(check_links(links), Err(PolicyFault::Linked)));
    }
}

/// A socket in the file's place is no file.
#[test]
fn a_socket_is_no_policy() {
    // a socket's path is short
    let dir = TestDir::in_system_temp("policy_socket");
    let path = dir.path().join(POLICY_FILE);
    let _listener = UnixListener::bind(&path).unwrap();
    assert!(matches!(refused(dir.path()), PolicyFault::NotAFile));
}

/// A file in a world-writable directory is refused, its sticky bit aside,
/// where none there reads as none.
#[test]
fn a_world_writable_directory_holds_no_policy() {
    let dir = TestDir::on_disk("policy_world_writable");
    let root = dir.path().join("root");
    std::fs::create_dir(&root).unwrap();
    for mode in [0o777, 0o1777] {
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(read_policy(&root).unwrap(), None);
        std::fs::write(root.join(POLICY_FILE), r#"{"packages": {}}"#).unwrap();
        assert!(matches!(refused(&root), PolicyFault::WorldWritableDir));
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o775)).unwrap();
        read_policy(&root).unwrap();
        std::fs::remove_file(root.join(POLICY_FILE)).unwrap();
    }
}

/// A project at `/w/p` with `a` and `@fuzdev/gro` installed, `b` nested in
/// `a`, `c` in a `node_modules` beneath the root's, `lnk` linked to a sibling,
/// `self` to the project, `up` to the directory holding it, `top` to the one
/// holding that, and `twin` to `a`.
fn tree() -> MemoryTree {
    MemoryTree {
        files: [
            ("/w/p/package.json", r#"{"name": "p", "type": "module"}"#),
            ("/w/p/node_modules/a/package.json", "{}"),
            ("/w/p/node_modules/a/node_modules/b/package.json", "{}"),
            ("/w/lnk/package.json", "{}"),
            ("/w/p/src/node_modules/c/package.json", "{}"),
            ("/w/p/node_modules/@fuzdev/gro/package.json", "{}"),
        ]
        .into(),
        links: [
            ("/w/p/node_modules/lnk", "/w/lnk"),
            ("/w/p/node_modules/self", "/w/p"),
            ("/w/p/node_modules/up", "/w"),
            ("/w/p/node_modules/top", "/"),
            ("/w/p/node_modules/twin", "/w/p/node_modules/a"),
        ]
        .into(),
        ..MemoryTree::default()
    }
}

/// The packages the entries `names` are in `tree`, each by where it's
/// installed, or the message of their refusal.
fn found(tree: &MemoryTree, names: &[&str]) -> Result<Vec<Installed>, String> {
    let policy = Policy {
        packages: names
            .iter()
            .map(|name| ((*name).to_owned(), AcceptedGrants::default()))
            .collect(),
        tasks: Vec::new(),
    };
    accepted_packages(tree, Path::new("/w/p"), &policy)
        .map(|packages| {
            packages
                .into_iter()
                .map(|package| package.installed)
                .collect()
        })
        .map_err(|error| error.to_string())
}

/// An entry is the package in the project root's own `node_modules`, by its
/// real root, a linked one's included; one that isn't there, in a nested
/// `node_modules` alone included, is nowhere, which refuses nothing.
#[test]
fn an_entry_is_found_in_the_project_root_s_node_modules() {
    assert_eq!(
        found(&tree(), &["a", "lnk", "b", "c", "missing"]).unwrap(),
        [
            Installed::At("/w/p/node_modules/a".into()),
            Installed::At("/w/lnk".into()),
            Installed::Nowhere,
            Installed::Nowhere,
            Installed::Nowhere,
        ]
    );
}

/// A package that can't be looked for is held, never refusing the run.
#[test]
fn a_lookup_s_failure_is_held() {
    let mut tree = tree();
    tree.world_writable.push("/w/p/node_modules/a");
    let [Installed::Unread(kind)] = &found(&tree, &["a"]).unwrap()[..] else {
        panic!("{:?}", found(&tree, &["a"]));
    };
    assert!(
        matches!(**kind, ResolveErrorKind::WorldWritablePackage { .. }),
        "{kind:?}"
    );
}

/// An entry for the project itself, or for a package that holds it, is
/// refused, as are two for one package.
#[test]
fn an_entry_that_reaches_the_project_or_another_s_is_refused() {
    let path = "/w/p/gro.policy.json";
    for (names, expected) in [
        (
            &["self"][..],
            "packages[\"self\"] is the project itself, whose own modules a run grants",
        ),
        (
            &["a", "up"],
            "packages[\"up\"] is linked to /w, which holds the project",
        ),
        (
            &["top"],
            "packages[\"top\"] is linked to /, which holds the project",
        ),
        (
            &["a", "twin"],
            "packages[\"a\"] and packages[\"twin\"] are one package, at /w/p/node_modules/a: keep \
             one",
        ),
        (
            &["twin", "lnk", "a"],
            "packages[\"twin\"] and packages[\"a\"] are one package, at /w/p/node_modules/a: keep \
             one",
        ),
    ] {
        assert_eq!(
            found(&tree(), names).unwrap_err(),
            format!("{path}: {expected}")
        );
    }
}

/// An entry can name a package exactly where the file would take it and it's
/// the one the entry finds, and each that it can't says why.
#[test]
fn an_entry_can_name_what_the_file_takes() {
    let mut tree = tree();
    tree.files
        .insert("/w/p/node_modules/held/package.json", "{}");
    tree.world_writable.push("/w/p/node_modules/held");
    let nameable =
        |name: &str, root: &str| check_nameable(&tree, Path::new("/w/p"), name, Path::new(root));
    for (name, root) in [
        ("a", "/w/p/node_modules/a"),
        ("twin", "/w/p/node_modules/a"),
        ("lnk", "/w/lnk"),
    ] {
        assert_eq!(nameable(name, root), Ok(()), "{name}");
    }
    for (name, root, why) in [
        ("a", "/w/lnk", Unnameable::NotAtName),
        (
            "b",
            "/w/p/node_modules/a/node_modules/b",
            Unnameable::NotAtName,
        ),
        ("c", "/w/p/src/node_modules/c", Unnameable::NotAtName),
        (
            "missing",
            "/w/p/node_modules/missing",
            Unnameable::NotAtName,
        ),
        ("self", "/w/p", Unnameable::HoldsProject),
        ("up", "/w", Unnameable::HoldsProject),
        // a directory further up holds it too
        ("root", "/", Unnameable::HoldsProject),
        (
            "@fuzdev/gro",
            "/w/p/node_modules/@fuzdev/gro",
            Unnameable::Gro,
        ),
        ("a>b", "/w/p/node_modules/a>b", Unnameable::Name),
        (
            "a\u{202e}b",
            "/w/p/node_modules/a\u{202e}b",
            Unnameable::Name,
        ),
        (
            "\u{441}hal",
            "/w/p/node_modules/\u{441}hal",
            Unnameable::Name,
        ),
        ("\u{3164}", "/w/p/node_modules/\u{3164}", Unnameable::Name),
        ("a!", "/w/p/node_modules/a!", Unnameable::Name),
        ("_a", "/w/p/node_modules/_a", Unnameable::Name),
        (
            "held",
            "/w/p/node_modules/held",
            Unnameable::Unread(Box::new(ResolveErrorKind::WorldWritablePackage {
                name: "held".to_owned(),
                dir: "/w/p/node_modules/held".into(),
            })),
        ),
    ] {
        assert_eq!(nameable(name, root), Err(why), "{name}");
    }
}

/// An entry's `fs` is an object of `read` and `write`, each a list of the
/// project's directories, and `temp`, `true`: each directory `.` or names
/// joined by `/`, spaces and characters past the controls taken, each
/// list's names in its order.
#[test]
fn an_fs_entry_names_its_directories() {
    let fs = |value: &str| {
        let text = format!("{{\"packages\": {{\"a\": {{\"fs\": {value}}}}}}}");
        let [(_, accepted)] = &packages(&text)[..] else {
            panic!("{text}");
        };
        accepted.fs.clone().unwrap()
    };
    let dirs = |dirs: &[&str]| dirs.iter().map(|dir| (*dir).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        fs(
            r#"{"read": ["src", "static", "a b/c.d", "x~", "\u00a0\u00e9"], "write": ["static/gen", "src"], "temp": true}"#
        ),
        PackageFsGrant {
            read: dirs(&["src", "static", "a b/c.d", "x~", "\u{a0}\u{e9}"]),
            write: dirs(&["static/gen", "src"]),
            temp: true,
        }
    );
    assert_eq!(
        fs(r#"{"read": ["."], "write": ["."]}"#),
        PackageFsGrant {
            read: dirs(&["."]),
            write: dirs(&["."]),
            temp: false,
        }
    );
    assert_eq!(
        fs(r#"{"read": ["."], "write": ["deep/er"]}"#).write,
        dirs(&["deep/er"])
    );
    assert_eq!(
        fs(r#"{"temp": true}"#),
        PackageFsGrant {
            temp: true,
            ..PackageFsGrant::default()
        }
    );
}

/// An `fs` entry that's none is refused naming the JSON path of the fault,
/// a write at or beneath no read of the same entry among them.
#[test]
fn an_fs_entry_s_fault_names_its_json_path() {
    let fs = |value: &str| {
        fault(&format!(
            "{{\"packages\": {{\"dep\": {{\"fs\": {value}}}}}}}"
        ))
    };
    let no_directory = "names no directory a package can be accepted: a directory is \".\" or \
                        names joined by \"/\", relative to the project root, with no empty name, \
                        control character, \".\", \"..\", \"\\\", or glob character (*, ?, [, {), \
                        and none starting with \"~\"";
    for (value, expected) in [
        (
            "true",
            "packages[\"dep\"].fs must be an object of \"read\", \"write\", and \"temp\"",
        ),
        (
            "[\"src\"]",
            "packages[\"dep\"].fs must be an object of \"read\", \"write\", and \"temp\"",
        ),
        (
            "{}",
            "packages[\"dep\"].fs accepts nothing: name a directory or temp, or remove it",
        ),
        (
            r#"{"exec": ["bin"]}"#,
            "packages[\"dep\"].fs.exec isn't a key here: the ones taken are \"read\", \"write\", \
             and \"temp\"",
        ),
        (
            r#"{"read": ["a"], "read": ["b"]}"#,
            "packages[\"dep\"].fs.read is given twice",
        ),
        (
            r#"{"read": "src"}"#,
            "packages[\"dep\"].fs.read must be an array of directories",
        ),
        (
            r#"{"write": {}}"#,
            "packages[\"dep\"].fs.write must be an array of directories",
        ),
        (
            r#"{"read": []}"#,
            "packages[\"dep\"].fs.read lists nothing: name a directory or remove it",
        ),
        (
            r#"{"read": [1]}"#,
            "packages[\"dep\"].fs.read[0] must be a string",
        ),
        (
            r#"{"read": ["a", "a"]}"#,
            "packages[\"dep\"].fs.read[1] is given twice",
        ),
        (
            r#"{"temp": false}"#,
            "packages[\"dep\"].fs.temp must be true",
        ),
        (
            r#"{"temp": "true"}"#,
            "packages[\"dep\"].fs.temp must be true",
        ),
        (
            r#"{"write": ["src"]}"#,
            "packages[\"dep\"].fs.write[0] is at or beneath no directory packages[\"dep\"].fs.read \
             names: a package is accepted a write only where it's accepted a read",
        ),
        (
            r#"{"read": ["src"], "write": ["src", "srcs"]}"#,
            "packages[\"dep\"].fs.write[1] is at or beneath no directory packages[\"dep\"].fs.read \
             names: a package is accepted a write only where it's accepted a read",
        ),
        (
            r#"{"read": ["src/a"], "write": ["src"]}"#,
            "packages[\"dep\"].fs.write[0] is at or beneath no directory packages[\"dep\"].fs.read \
             names: a package is accepted a write only where it's accepted a read",
        ),
        (
            r#"{"write": ["src"], "read": ["lib"]}"#,
            "packages[\"dep\"].fs.write[0] is at or beneath no directory packages[\"dep\"].fs.read \
             names: a package is accepted a write only where it's accepted a read",
        ),
    ] {
        assert_eq!(fs(value), expected, "{value}");
    }
    for dir in [
        "",
        "/",
        "/src",
        "src/",
        "./src",
        "src/.",
        "a//b",
        "..",
        "../x",
        "a/../b",
        "a\\b",
        "*",
        "a*",
        "a?",
        "[a]",
        "{a,b}",
        "~",
        "~/x",
        "a/~b",
        "pub\u{0}",
        "a\u{1}b",
        "a/\tb",
        "a\u{1f}",
        "a\u{7f}",
        "a\u{80}",
        "a/\u{9b}b",
        "a\u{9f}",
        ".",
    ] {
        // `.` alone is the root, taken; in `read` beside a write of it, a duplicate
        if dir == "." {
            continue;
        }
        let value = format!("{{\"read\": [\"ok\", {}]}}", serde_json::Value::from(dir));
        assert_eq!(
            fs(&value),
            format!("packages[\"dep\"].fs.read[1] {no_directory}"),
            "{dir}"
        );
        let value = format!(
            "{{\"read\": [\".\"], \"write\": [{}]}}",
            serde_json::Value::from(dir)
        );
        assert_eq!(
            fs(&value),
            format!("packages[\"dep\"].fs.write[0] {no_directory}"),
            "{dir}"
        );
    }
}

/// `text`'s tasks.
fn tasks(text: &str) -> Vec<(String, PolicyTask)> {
    parse_policy(text.as_bytes()).unwrap().tasks
}

/// A policy lists each task by its path with the builtins it may invoke, in
/// the file's order; `tasks` alone, `packages` alone, and none listed are
/// policies too.
#[test]
fn a_policy_lists_each_task_with_its_invokes() {
    let task = |invokes: &[&str]| PolicyTask {
        invokes: invokes.iter().map(|&name| name.to_owned()).collect(),
    };
    assert_eq!(tasks(r#"{"tasks": {}}"#), []);
    assert_eq!(tasks(r#"{"packages": {}}"#), []);
    let parsed = tasks(
        r#"{"tasks": {
            "src/routes/post.task.ts": {"invokes": {"gen": {}, "format": {}}},
            "report.task.js": {},
            "src/a b/c~.task.ts": {"invokes": {"lint": {}, "test": {}, "typecheck": {}}}
        }, "packages": {"a": {"args": true}}}"#,
    );
    assert_eq!(
        parsed,
        [
            (
                "src/routes/post.task.ts".to_owned(),
                task(&["gen", "format"])
            ),
            ("report.task.js".to_owned(), task(&[])),
            (
                "src/a b/c~.task.ts".to_owned(),
                task(&["lint", "test", "typecheck"])
            ),
        ]
    );
    let policy =
        parse_policy(br#"{"tasks": {"src/a.task.ts": {"invokes": {"gen": {}}}}}"#).unwrap();
    assert_eq!(policy.task("src/a.task.ts"), Some(&task(&["gen"])));
    for other in ["./src/a.task.ts", "src/b.task.ts", "a.task.ts", ""] {
        assert_eq!(policy.task(other), None, "{other}");
    }
}

/// A task key is a path of the project's own, by its text, ending in a task
/// suffix; a package's task is its own fault.
#[test]
fn a_task_key_is_a_project_path_ending_in_a_task_suffix() {
    for key in [
        "a.task.ts",
        "a.task.js",
        "src/routes/post.task.ts",
        "src/a b/c.task.ts",
        "src/x~/a.task.ts",
        "src/caf\u{e9}.task.ts",
    ] {
        assert_eq!(task_key_fault(key), None, "{key}");
    }
    for key in [
        "",
        ".",
        "a.ts",
        "a.task.mts",
        "src/a.task.ts/",
        "/src/a.task.ts",
        "./src/a.task.ts",
        "src/../a.task.ts",
        "src//a.task.ts",
        "../a.task.ts",
        "~/a.task.ts",
        "src/~a.task.ts",
        "src\\a.task.ts",
        "src/*.task.ts",
        "src/?.task.ts",
        "src/[a].task.ts",
        "src/{a}.task.ts",
        "src/a\u{7}.task.ts",
        "src/a\u{9b}.task.ts",
        "src/a\n.task.ts",
    ] {
        assert_eq!(task_key_fault(key), Some(TaskKeyFault::Path), "{key:?}");
    }
    for key in [
        "node_modules/@fuzdev/fuz_blog/dist/init.task.js",
        "src/node_modules/a.task.ts",
    ] {
        assert_eq!(task_key_fault(key), Some(TaskKeyFault::Package), "{key}");
    }
    // a key with a fault of both kinds is no path first
    assert_eq!(
        task_key_fault("node_modules/../a.task.ts"),
        Some(TaskKeyFault::Path)
    );
}

/// A `tasks` that's no list of tasks is refused, each fault naming its JSON
/// path, the task's key always quoted.
#[test]
fn a_task_fault_names_its_json_path() {
    let no_task = "names no task a policy can list: a task is names joined by \"/\", relative \
                   to the project root, ending in .task.ts or .task.js, with no empty name, \
                   control character, \".\", \"..\", \"\\\", or glob character (*, ?, [, {), \
                   none starting with \"~\", and none named node_modules, whose tasks run on the \
                   Node gro";
    for (text, expected) in [
        (
            r#"{"tasks": {}, "tasks": {}}"#,
            "tasks is given twice".to_owned(),
        ),
        (r#"{"tasks": []}"#, "tasks must be an object".to_owned()),
        (r#"{"tasks": true}"#, "tasks must be an object".to_owned()),
        (
            r#"{"tasks": {"src/a.ts": {}}}"#,
            format!("tasks[\"src/a.ts\"] {no_task}"),
        ),
        (
            r#"{"tasks": {"node_modules/p/a.task.js": {}}}"#,
            format!("tasks[\"node_modules/p/a.task.js\"] {no_task}"),
        ),
        (
            r#"{"tasks": {"a\u001b.task.ts": {}}}"#,
            format!("tasks[\"a\\u001b.task.ts\"] {no_task}"),
        ),
        (
            r#"{"tasks": {"a.task.ts": {}, "a.task.ts": {"invokes": {"gen": {}}}}}"#,
            "tasks[\"a.task.ts\"] is given twice".to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": true}}"#,
            "tasks[\"a.task.ts\"] must be an object".to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"grants": {}}}}"#,
            "tasks[\"a.task.ts\"].grants isn't a key here: the only one is \"invokes\"".to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {"gen": {}}, "invokes": {"gen": {}}}}}"#,
            "tasks[\"a.task.ts\"].invokes is given twice".to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": ["gen"]}}}"#,
            "tasks[\"a.task.ts\"].invokes must be an object, each key a builtin the task may \
             invoke"
                .to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {}}}}"#,
            "tasks[\"a.task.ts\"].invokes lists nothing: name a builtin or remove it".to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {"check": {}}}}}"#,
            "tasks[\"a.task.ts\"].invokes.check is no builtin a listed task invokes: it invokes \
             only format, gen, lint, test, and typecheck"
                .to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {"sync": {}}}}}"#,
            "tasks[\"a.task.ts\"].invokes.sync is no builtin a listed task invokes: it invokes \
             only format, gen, lint, test, and typecheck"
                .to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {"src/b.task.ts": {}}}}}"#,
            "tasks[\"a.task.ts\"].invokes[\"src/b.task.ts\"] is no builtin a listed task \
             invokes: it invokes only format, gen, lint, test, and typecheck"
                .to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {"gen": {}, "gen": {}}}}}"#,
            "tasks[\"a.task.ts\"].invokes.gen is given twice".to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {"gen": true}}}}"#,
            "tasks[\"a.task.ts\"].invokes.gen must be {}".to_owned(),
        ),
        (
            r#"{"tasks": {"a.task.ts": {"invokes": {"gen": {"a": true}}}}}"#,
            "tasks[\"a.task.ts\"].invokes.gen.a isn't a key here: an invoke takes no options"
                .to_owned(),
        ),
        // the file's order: the first fault
        (
            r#"{"tasks": {"a.ts": {}}, "packages": {"a": {}}}"#,
            format!("tasks[\"a.ts\"] {no_task}"),
        ),
        (
            r#"{"packages": {"a": {}}, "tasks": {"a.ts": {}}}"#,
            "packages[\"a\"] accepts nothing: name a grant or remove the entry".to_owned(),
        ),
    ] {
        assert_eq!(fault(text), expected, "{text}");
    }
}

/// A message lists every builtin a listed task may invoke and every kind
/// of grant a package can be accepted, each in its list's order.
#[test]
fn the_list_texts_name_each_item_of_their_lists() {
    assert_eq!(listable_text(), "format, gen, lint, test, and typecheck");
    assert_eq!(acceptable_text(), "args, exit, stdout, stderr, and fs");
}
