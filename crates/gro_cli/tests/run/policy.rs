//! The project's policy file under `gro run`: what it accepts a package, what
//! it's refused for before anything runs, and the runs that read none.

use std::os::unix::fs::symlink;

use crate::support::{GRANT_FLAGS_GO, Scratch, fgro_command, spawn};
use crate::{REFUSALS_FAIL, Run, run_command, run_in, run_with, temp_fixtures};

/// The policy file's name.
const POLICY: &str = "gro.policy.json";

/// A package that imports what it's asked to, by `import()`, and statically.
const DEP: [(&str, &str); 5] = [
    (
        "node_modules/dep/package.json",
        r#"{"name": "dep", "type": "module", "exports": {".": "./index.js", "./*": "./*"}}"#,
    ),
    (
        "node_modules/dep/index.js",
        "export const load = (name) => import(`@fuzdev/gro/${name}.ts`);\n",
    ),
    (
        "node_modules/dep/static.js",
        "import { args } from '@fuzdev/gro/args.ts';\n\
         import { set_exit_code } from '@fuzdev/gro/exit.ts';\n\
         import { stdin } from '@fuzdev/gro/stdin.ts';\n\
         import { stdout } from '@fuzdev/gro/stdout.ts';\n\
         import { stderr } from '@fuzdev/gro/stderr.ts';\n\
         export const speak = async () => {\n\
         \tawait stdout.write(`out ${args.length}\\n`);\n\
         \tawait stderr.write('err\\n');\n\
         \tfor await (const chunk of stdin) await stdout.write(chunk);\n\
         \tset_exit_code(6);\n\
         };\n",
    ),
    (
        "node_modules/other/package.json",
        r#"{"name": "other", "type": "module", "exports": "./index.js"}"#,
    ),
    (
        "node_modules/other/index.js",
        "export const load = (name) => import(`@fuzdev/gro/${name}.ts`);\n",
    ),
];

/// Every kind a package can be accepted, for `dep`.
const ALL: &str = r#"{"packages": {"dep": {"args": true, "exit": true, "stdin": true, "stdout": true, "stderr": true}}}"#;

/// A project named `name` of [`DEP`]'s packages with `main.js` as `main`, and
/// the policy `policy` unless unset.
fn project(name: &str, main: &str, policy: Option<&str>) -> Scratch {
    let mut files = DEP.to_vec();
    files.push(("main.js", main));
    if let Some(policy) = policy {
        files.push((POLICY, policy));
    }
    temp_fixtures(name, &files)
}

/// `run` in full: its code, its stdout, and its stderr.
fn said(run: &Run) -> (i32, &str, &str) {
    (run.code, &run.stdout, &run.stderr)
}

/// A main that imports each kind through `package`, printing what it got.
fn loads(package: &str, kinds: &[&str]) -> String {
    format!(
        "import {{ load }} from '{package}';\n\
         for (const name of {}) {{\n\
         \tconsole.log(await load(name).then((ns) => Object.keys(ns).length > 1, (e) => e.message));\n\
         }}\n",
        serde_json::to_string(kinds).unwrap()
    )
}

/// An accepted package imports each kind it's accepted, statically and by
/// `import()`, and uses what it got: the streams are written, stdin is read, and
/// the code is the one it set.
#[test]
fn an_accepted_package_imports_what_it_s_accepted() {
    let kinds = ["args", "exit", "stdin", "stdout", "stderr"];
    let fixtures = project("policy_accepted", &loads("dep", &kinds), Some(ALL));
    assert_eq!(
        said(&run_in(&fixtures, "main.js")),
        (0, "true\ntrue\ntrue\ntrue\ntrue\n", "")
    );
    let main = "import { speak } from 'dep/static.js';\nawait speak();\n";
    let fixtures = project("policy_accepted_static", main, Some(ALL));
    let mut command = fgro_command(&["run", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"typed\n");
    assert_eq!(
        (output.status.code(), &output.stdout[..], &output.stderr[..]),
        (Some(6), &b"out 0\ntyped\n"[..], &b"err\n"[..])
    );
}

/// Each kind a package isn't accepted is refused, failing the run, with one
/// hint naming each package and kind by its JSON path in the file, `fs`, an
/// object, in a line of its own; a kind no package can be accepted is
/// refused as such, with none. With no file every
/// kind is refused so, and an entry in no file changes nothing.
#[test]
fn what_a_package_isn_t_accepted_is_hinted() {
    let main = format!(
        "{}{}",
        loads("dep", &["stdout", "exit", "fs"]),
        loads("other", &["stdout"]).replace("load", "load_other")
    )
    .replace("import { load_other }", "import { load as load_other }");
    for (name, policy) in [
        ("absent", None),
        ("empty", Some(r#"{"packages": {}}"#)),
        (
            "missing",
            Some(r#"{"packages": {"gone": {"stdout": true}}}"#),
        ),
    ] {
        let fixtures = project(&format!("policy_hint_{name}"), &main, policy);
        let refusal = |package: &str, kind: &str, why: &str| {
            format!(
                "cannot import '@fuzdev/gro/{kind}.ts' from {}/node_modules/{package}/index.js: \
                 it needs the grant '{kind}', which package '{package}' isn't granted: {why}\n",
                fixtures.url()
            )
        };
        let unaccepted = "gro.policy.json doesn't accept it";
        let refusals = [
            refusal("dep", "stdout", unaccepted),
            refusal("dep", "exit", unaccepted),
            refusal("dep", "fs", unaccepted),
            refusal("other", "stdout", unaccepted),
        ];
        let listed = refusals
            .each_ref()
            .map(|refusal| format!("error: import() refused: {refusal}"))
            .concat();
        assert_eq!(
            said(&run_in(&fixtures, "main.js")),
            (
                1,
                refusals.concat().as_str(),
                format!(
                    "{listed}{REFUSALS_FAIL}hint: set packages[\"dep\"].stdout, \
                     packages[\"dep\"].exit, and packages[\"other\"].stdout to true in the project's \
                     gro.policy.json to grant what packages imported\n\
                     hint: add packages[\"dep\"].fs, naming the directories each reads and writes, \
                     in the project's gro.policy.json to grant what packages imported\n"
                )
                .as_str()
            ),
            "{name}"
        );
    }
    // a static import's refusal is the run's error, hinted the same
    let fixtures = project("policy_hint_static", "import 'dep/static.js';\n", None);
    let run = run_in(&fixtures, "main.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stderr.ends_with(
            "\nhint: set packages[\"dep\"].args to true in the project's gro.policy.json to grant \
             what packages imported\n"
        ),
        "{}",
        run.stderr
    );
}

/// A package that imports `net` needs it accepted and the run granted a host, each
/// hinted alone: with no entry, the file's line; with one and no `--allow-net`, the
/// flag's. Accepted and granted, it links, its handle its own; a host its entry
/// lacks is refused naming it, before anything is looked up. Under `-A` no file is
/// read, and it's handed the project's.
#[test]
fn a_package_s_net_needs_its_entry_and_the_run_s_flag() {
    let main = "import { net } from 'dep/net.js';
console.log(await net.fetch('http://b.test/').then(() => 'ok', (error) => error.message));
";
    let own = "import { net as own } from '@fuzdev/gro/net.ts';
import { net } from 'dep/net.js';
console.log(own === net);
";
    let mut files = DEP.to_vec();
    files.extend([
        (
            "node_modules/dep/net.js",
            "export { net } from '@fuzdev/gro/net.ts';\n",
        ),
        ("main.js", main),
        ("own.js", own),
    ]);
    let fixtures = temp_fixtures("policy_net", &files);
    let accept = |hosts: &str| {
        let text = format!("{{\"packages\": {{\"dep\": {{\"net\": {{\"hosts\": [{hosts}]}}}}}}}}");
        std::fs::write(fixtures.0.join(POLICY), text).unwrap();
    };
    let import = "hint: add packages[\"dep\"].net, naming the hosts it reaches, in the project's \
                  gro.policy.json to grant what packages imported\n";
    let run = run_with(&fixtures, &["--allow-net=b.test"], "main.js", &[]);
    assert_eq!((run.code, &*run.stdout), (1, ""), "{}", run.stderr);
    assert!(
        run.stderr.ends_with(&format!("\n{import}")),
        "{}",
        run.stderr
    );

    accept("\"a.test\"");
    let run = run_in(&fixtures, "main.js");
    assert_eq!((run.code, &*run.stdout), (1, ""), "{}", run.stderr);
    assert!(run.stderr.contains("--allow-net"), "{}", run.stderr);
    assert!(!run.stderr.contains("packages[\"dep\"]"), "{}", run.stderr);

    let run = run_with(&fixtures, &["--allow-net=b.test"], "main.js", &[]);
    assert_eq!(
        said(&run),
        (
            1,
            "not_granted: b.test:80\n",
            format!(
                "error: net refused package 'dep': not_granted: b.test:80\n{REFUSALS_FAIL}\
                 hint: add the host to packages[\"dep\"].net.hosts in the project's \
                 gro.policy.json to grant what net refused package 'dep'\n"
            )
            .as_str()
        )
    );
    let run = run_with(&fixtures, &["--allow-net=b.test"], "own.js", &[]);
    assert_eq!(said(&run), (0, "false\n", ""));
    let run = run_with(&fixtures, &["-A"], "own.js", &[]);
    assert_eq!((run.code, &*run.stdout), (0, "true\n"), "{}", run.stderr);
}

/// A file that's there and isn't a policy refuses the run before any of it,
/// exit 2, naming the file, and the fault's place in it.
#[test]
fn a_refused_file_runs_nothing() {
    let fixtures = project("policy_refused", "console.log('ran');\n", None);
    let path = fixtures.0.join(POLICY);
    let shown = path.display();
    for (text, expected) in [
        (
            "{",
            "it isn't valid JSON: EOF while parsing an object at line 1 column 1",
        ),
        (
            "{}",
            "it accepts nothing: name \"packages\" or \"tasks\", or remove the file",
        ),
        (
            r#"{"packages": {"dep": {"env": ["HOME"]}}}"#,
            "packages[\"dep\"].env can't be accepted for a package yet, only args, exit, stdin, \
             stdout, stderr, fs, and net can",
        ),
        (
            r#"{"packages": {"dep": {"fs": {"write": ["out"]}}}}"#,
            "packages[\"dep\"].fs.write[0] is at or beneath no directory packages[\"dep\"].fs.read \
             names: a package is accepted a write only where it's accepted a read",
        ),
        (
            r#"{"packages": {"dep": {"fs": {"read": ["../x"]}}}}"#,
            "packages[\"dep\"].fs.read[0] names no directory a package can be accepted: a \
             directory is \".\" or names joined by \"/\", relative to the project root, with no \
             empty name, control character, \".\", \"..\", \"\\\", or glob character (*, ?, [, \
             {), and none starting with \"~\"",
        ),
        (
            r#"{"packages": {"dep>x": {"args": true}}}"#,
            "packages[\"dep>x\"] names no package: a key is a package's whole name in npm's \
             ASCII form, of letters, digits, '.', '_', '~', and '-', each part starting with a \
             letter or a digit, scoped or not",
        ),
        // a bidi override prints escaped, as a key the file refuses
        (
            "{\"packages\": {\"a\\u202eb\": {\"args\": true}}}",
            "packages[\"a\\u{202e}b\"] names no package: a key is a package's whole name in \
             npm's ASCII form, of letters, digits, '.', '_', '~', and '-', each part starting \
             with a letter or a digit, scoped or not",
        ),
        // a control character prints as JSON escapes it
        (
            "{\"packages\": {\"dep\": {\"\\u001b[31m\": true}}}",
            "packages[\"dep\"][\"\\u001b[31m\"] is no kind of grant: a package can be accepted \
             args, exit, stdin, stdout, stderr, fs, and net",
        ),
    ] {
        std::fs::write(&path, text).unwrap();
        let run = run_in(&fixtures, "main.js");
        assert_eq!(
            (run.code, run.stdout.as_str(), run.stderr.as_str()),
            (2, "", format!("error: {shown}: {expected}\n").as_str()),
            "{text}"
        );
    }
    std::fs::remove_file(&path).unwrap();
    std::fs::write(fixtures.0.join("real.json"), ALL).unwrap();
    symlink("real.json", &path).unwrap();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (
            2,
            "",
            format!("error: {shown}: it's a symlink, and gro follows none to a policy\n").as_str()
        )
    );
}

/// An entry that names the project itself, through a link, and two that name
/// one package refuse the run, exit 2.
#[test]
fn an_entry_the_project_s_links_lead_wrong_runs_nothing() {
    // in no world-writable directory, which would hold the links' lookups
    let mut files = DEP.to_vec();
    files.push(("package.json", r#"{"name": "app", "type": "module"}"#));
    files.push(("main.js", "console.log('ran');\n"));
    let fixtures = Scratch::new("run_policy_links", &files);
    let path = fixtures.0.join(POLICY);
    let shown = path.display();
    symlink("..", fixtures.0.join("node_modules/self")).unwrap();
    symlink("dep", fixtures.0.join("node_modules/twin")).unwrap();
    let dep = fixtures.0.join("node_modules/dep");
    for (text, expected) in [
        (
            r#"{"packages": {"self": {"args": true}}}"#,
            "packages[\"self\"] is the project itself, whose own modules a run grants".to_owned(),
        ),
        (
            r#"{"packages": {"dep": {"args": true}, "twin": {"exit": true}}}"#,
            format!(
                "packages[\"dep\"] and packages[\"twin\"] are one package, at {}: keep one",
                dep.display()
            ),
        ),
    ] {
        std::fs::write(&path, text).unwrap();
        let run = run_in(&fixtures, "main.js");
        assert_eq!(
            (run.code, run.stdout.as_str(), run.stderr.as_str()),
            (2, "", format!("error: {shown}: {expected}\n").as_str()),
            "{text}"
        );
    }
}

/// A refusal's path and text are escaped, so a directory's name sets nothing
/// on the terminal.
#[test]
fn a_refusal_is_escaped() {
    let fixtures = project("policy_escaped", "", None);
    let dir = fixtures.0.join("a\u{1b}[31mb");
    std::fs::create_dir(&dir).unwrap();
    for (file, text) in [
        ("package.json", r#"{"name": "app", "type": "module"}"#),
        ("main.js", "console.log('ran');\n"),
        (POLICY, "{}"),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let run = run_in(&fixtures, "a\u{1b}[31mb/main.js");
    assert_eq!((run.code, run.stdout.as_str()), (2, ""));
    assert!(!run.stderr.contains('\u{1b}'), "{:?}", run.stderr);
    assert!(
        run.stderr.ends_with(
            "gro.policy.json: it accepts nothing: name \"packages\" or \"tasks\", or remove \
                 the file\n"
        ),
        "{:?}",
        run.stderr
    );
}

/// A package is found by its real directory however `node_modules` is laid
/// out: linked whole from another checkout, or each package linked into a
/// store beneath it, as pnpm lays one out.
#[test]
fn a_linked_layout_s_package_is_accepted() {
    let dep = |at: &str| {
        DEP.iter()
            .filter(|(path, _)| path.starts_with("node_modules/dep/"))
            .map(|(path, text)| (path.replace("node_modules/dep", at), *text))
            .collect::<Vec<_>>()
    };
    let main = loads("dep", &["stdout"]);
    let app = [
        ("app/package.json", r#"{"name": "app", "type": "module"}"#),
        ("app/main.js", main.as_str()),
        (
            "app/gro.policy.json",
            r#"{"packages": {"dep": {"stdout": true}}}"#,
        ),
        (
            "other/package.json",
            r#"{"name": "other", "type": "module"}"#,
        ),
    ];
    for (name, store, link, target) in [
        (
            "run_policy_linked",
            "other/node_modules/dep",
            "app/node_modules",
            "../other/node_modules",
        ),
        (
            "run_policy_store",
            "app/node_modules/.pnpm/dep@1.0.0/node_modules/dep",
            "app/node_modules/dep",
            ".pnpm/dep@1.0.0/node_modules/dep",
        ),
    ] {
        let files = dep(store);
        let mut all = app.to_vec();
        all.extend(files.iter().map(|(path, text)| (path.as_str(), *text)));
        let fixtures = Scratch::new(name, &all);
        symlink(target, fixtures.0.join(link)).unwrap();
        let project = fixtures.0.join("app");
        let run = || {
            let mut command = fgro_command(&["run", "main.js"]);
            command.current_dir(&project);
            run_command(command)
        };
        // either build follows a linked `node_modules`, and a run in its box says so
        let note = if cfg!(feature = "snapshot") && link == "app/node_modules" {
            format!(
                "note: node_modules is a symlink to {}, which the box follows to read\n",
                fixtures.0.join("other/node_modules").display()
            )
        } else {
            String::new()
        };
        assert_eq!(said(&run()), (0, "true\n", note.as_str()), "{name}");
        std::fs::remove_file(project.join(POLICY)).unwrap();
        let refused = run();
        assert_eq!(refused.code, 1, "{name}: {}", refused.stderr);
        assert!(
            refused
                .stderr
                .contains("hint: set packages[\"dep\"].stdout to true"),
            "{name}: {}",
            refused.stderr
        );
    }
}

/// A package first imported by a link another package holds, under a name the
/// project's `node_modules` doesn't have, is told that, its root there shown,
/// with no hint; first imported by its own, it's hinted.
#[test]
fn a_package_first_imported_by_another_s_link_is_told_so() {
    let mut files = DEP.to_vec();
    files.push(("package.json", r#"{"name": "app", "type": "module"}"#));
    files.push((
        "node_modules/other/alias.js",
        "export const load = async (name) => (await import('alias')).load(name);\n",
    ));
    files[3].1 =
        r#"{"name": "other", "type": "module", "exports": {".": "./index.js", "./*": "./*"}}"#;
    let main = loads("other/alias.js", &["stdout"]);
    files.push(("main.js", &main));
    let own = format!("import 'dep';\n{main}");
    files.push(("own.js", &own));
    let fixtures = Scratch::new("run_policy_alias", &files);
    let links = fixtures.0.join("node_modules/other/node_modules");
    std::fs::create_dir(&links).unwrap();
    symlink("../../dep", links.join("alias")).unwrap();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stdout.ends_with(&format!(
            "which package 'alias' at {} isn't granted: gro.policy.json doesn't accept it, and an \
             entry names a package by its name in the project root's own node_modules, and this \
             one isn't there by that name. Fix: install it in the project root's node_modules and \
             import it by that name first, or hand it what it needs from the project's code\n",
            fixtures.0.join("node_modules/dep").display()
        )),
        "{}",
        run.stdout
    );
    assert!(!run.stderr.contains("hint:"), "{}", run.stderr);
    let run = run_in(&fixtures, "own.js");
    assert!(
        run.stderr
            .contains("hint: set packages[\"dep\"].stdout to true"),
        "{}",
        run.stderr
    );
}

/// `gro eval` beside a file that would refuse a run reads none.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "confined eval runs only from a snapshot build"
)]
fn eval_reads_no_policy() {
    let fixtures = project("policy_eval", "export default 1;\n", Some("nope"));
    let mut command = fgro_command(&["eval", "main.js"]);
    command.current_dir(&fixtures.0);
    let run = run_command(command);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
}

/// The runs that read no policy run beside a file that would refuse one: one
/// under `-A`, an entry in no project, and `gro run --help`.
#[test]
fn a_run_outside_the_policy_reads_none() {
    let main = "console.log('ran');\n";
    let fixtures = project("policy_unread", main, Some("nope"));
    assert_eq!(run_in(&fixtures, "main.js").code, 2);
    let mut unconfined = fgro_command(&["run", "-A", "main.js"]);
    unconfined.current_dir(&fixtures.0);
    assert_eq!(said(&run_command(unconfined)), (0, "ran\n", ""));
    let run = run_in(&fixtures, "--help");
    assert_eq!(run.code, 0, "{}", run.stderr);

    let unbounded =
        Scratch::in_system_temp("policy_unbounded", &[("main.mjs", main), (POLICY, "nope")]);
    assert_eq!(said(&run_in(&unbounded, "main.mjs")), (0, "ran\n", ""));
}

/// A policy file with another name refuses the run before anything runs,
/// exit 2, whatever it holds, and runs again once the name is gone.
#[test]
fn a_hard_linked_file_runs_nothing() {
    let fixtures = project("policy_linked", "console.log('ran');\n", Some(ALL));
    assert_eq!(said(&run_in(&fixtures, "main.js")), (0, "ran\n", ""));
    let other = fixtures.0.join("other.json");
    std::fs::hard_link(fixtures.0.join(POLICY), &other).unwrap();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (
            2,
            "",
            format!(
                "error: {}: it has another name (a hard link), and a run that can write that \
                 name could change the policy\n",
                fixtures.0.join(POLICY).display()
            )
            .as_str()
        )
    );
    std::fs::remove_file(&other).unwrap();
    assert_eq!(said(&run_in(&fixtures, "main.js")), (0, "ran\n", ""));
}

/// A world-writable project directory's file accepts nothing: an entry there
/// is in no project, so its run reads none, where an entry inside its
/// `node_modules`, whose project it is, is refused.
#[test]
fn a_world_writable_project_s_file_accepts_nothing() {
    let files = [DEP.as_slice(), &[("main.mjs", "console.log('ran');\n")]].concat();
    let fixtures = temp_fixtures("policy_world_writable", &files);
    std::fs::write(
        fixtures.0.join("node_modules/dep/entry.mjs"),
        "console.log('ran');\n",
    )
    .unwrap();
    std::fs::write(fixtures.0.join(POLICY), ALL).unwrap();
    let entry = "node_modules/dep/entry.mjs";
    for (file, text) in [("main.mjs", "ran\n"), (entry, "ran\n")] {
        assert_eq!(said(&run_in(&fixtures, file)), (0, text, ""), "{file}");
    }
    fixtures.set_mode(".", 0o777);
    assert_eq!(said(&run_in(&fixtures, "main.mjs")), (0, "ran\n", ""));
    let run = run_in(&fixtures, entry);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (
            2,
            "",
            format!(
                "error: {}: its directory is world-writable, so any user could have put it \
                 there\n",
                fixtures.0.join(POLICY).display()
            )
            .as_str()
        )
    );
    // the same file, refused where it's malformed only where it's read
    std::fs::write(fixtures.0.join(POLICY), "nope").unwrap();
    assert_eq!(said(&run_in(&fixtures, "main.mjs")), (0, "ran\n", ""));
    fixtures.set_mode(".", 0o755);
    assert_eq!(run_in(&fixtures, "main.mjs").code, 2);
}

/// An entry inside a package is that package's: accepted what its project's
/// file accepts it, refused what it doesn't, and the file read as any run's.
#[test]
fn an_entry_in_a_package_is_accepted_as_the_package() {
    let fixtures = project("policy_entry", "", Some(ALL));
    std::fs::write(
        fixtures.0.join("node_modules/dep/entry.js"),
        "import { stdout } from '@fuzdev/gro/stdout.ts';\nawait stdout.write('entry\\n');\n",
    )
    .unwrap();
    let entry = "node_modules/dep/entry.js";
    assert_eq!(said(&run_in(&fixtures, entry)), (0, "entry\n", ""));
    let path = fixtures.0.join(POLICY);
    std::fs::write(&path, r#"{"packages": {"dep": {"args": true}}}"#).unwrap();
    let run = run_in(&fixtures, entry);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stderr.contains("which package 'dep' isn't granted"),
        "{}",
        run.stderr
    );
    std::fs::write(&path, "nope").unwrap();
    assert_eq!(run_in(&fixtures, entry).code, 2);
}

/// The file is read once, before any of the run: code that rewrites it widens
/// the next run, never its own. Only a run in no box writes it, as a build
/// with no snapshot runs `gro run`: the run's box leaves it out of what a
/// flag naming the root writes (`run_boxed.rs`, the escape suite).
#[test]
#[cfg_attr(
    feature = "snapshot",
    ignore = "fgro run's box refuses the write, which a build with no snapshot runs in no box"
)]
fn a_run_s_own_rewrite_of_the_file_widens_only_the_next() {
    let main = format!(
        "import {{ fs }} from '@fuzdev/gro/fs.ts';\n\
         await fs.project.write('{POLICY}', '{ALL}');\n\
         {}",
        loads("dep", &["stdout"])
    );
    let fixtures = project("policy_rewrite", &main, Some(r#"{"packages": {}}"#));
    let run = run_with(&fixtures, &["--allow-write=."], "main.js", &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stdout.contains("gro.policy.json doesn't accept it"),
        "{}",
        run.stdout
    );
    let run = run_with(&fixtures, &["--allow-write=."], "main.js", &[]);
    assert_eq!(said(&run), (0, "true\n", ""));
}

/// A package accepted `fs` reaches the directories its entry names where the
/// run reaches them: a read within them; a read past them refused, failing
/// the run, the line naming the package and the hint its entry's JSON path;
/// and a write its entry accepts where the run grants none refused naming
/// only the run's flag, never a write the file grants past the run.
#[test]
fn an_accepted_package_s_fs_is_its_own() {
    let probe = (
        "node_modules/dep/fs.js",
        "import { fs } from '@fuzdev/gro/fs.ts';\n\
         const kind = async (call) => { try { return String(await call()); } catch (error) { return error.kind; } };\n\
         export const probe = async (root) => [\n\
         \tawait kind(async () => (await fs.open_dir(`${root}/pub`)).read_text('p.txt')),\n\
         \tawait kind(() => fs.open_dir(`${root}/secret`)),\n\
         \tawait kind(async () => (await fs.open_dir(`${root}/pub/w`)).write('x.txt', 'x')),\n\
         ];\n",
    );
    let main = "import { fs } from '@fuzdev/gro/fs.ts';\n\
                import { probe } from 'dep/fs.js';\n\
                console.log(JSON.stringify(await probe(fs.project.path)));\n";
    let mut files = DEP.to_vec();
    files.extend([
        probe,
        ("main.js", main),
        ("pub/p.txt", "P"),
        ("pub/w/.keep", ""),
        ("secret/s.txt", "S"),
        (
            POLICY,
            r#"{"packages": {"dep": {"fs": {"read": ["pub"], "write": ["pub/w"]}}}}"#,
        ),
    ]);
    let fixtures = temp_fixtures("policy_fs", &files);
    let root = std::fs::canonicalize(&fixtures.0).unwrap();
    let root = root.display();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(
        said(&run),
        (
            1,
            "[\"P\",\"not_granted\",\"not_granted\"]\n",
            format!(
                "error: fs refused package 'dep' a read: not_granted: {root}/secret\n\
                 error: fs refused package 'dep' a write: not_granted: {root}/pub/w/x.txt\n\
                 {REFUSALS_FAIL}\
                 hint: add the directory to packages[\"dep\"].fs.read in the project's \
                 gro.policy.json to grant what fs refused package 'dep'\n\
                 hint: add --allow-write naming the directory to grant what fs refused, then open \
                 it with fs.open_dir and write through that handle\n{GRANT_FLAGS_GO}"
            )
            .as_str()
        )
    );
    // granted the write, the run writes there
    let run = run_with(&fixtures, &["--allow-write=pub/w"], "main.js", &[]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "[\"P\",\"not_granted\",\"undefined\"]\n");
    assert_eq!(
        std::fs::read_to_string(fixtures.0.join("pub/w/x.txt")).unwrap(),
        "x"
    );
}
