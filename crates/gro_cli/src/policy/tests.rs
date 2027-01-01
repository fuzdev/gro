//! `gro policy`'s printed listing and its exit codes.

use std::path::PathBuf;

use gro_runtime::policy::inference::diff::NeedsAcceptance;
use gro_runtime::policy::inference::{
    Chain, EntryKind, EntryRefusal, Holder, Hop, Inference, InferredEntry, Link, Need, Needs,
    RefusalWhy, RunEntries, RunEntry,
};
use gro_runtime::policy::listing::{PackageCopy, Unacceptable};

use super::diff::{TREE_DEPTH, render_diff};
use super::*;

/// `capabilities` as a set.
fn set(capabilities: &[Capability]) -> Capabilities {
    capabilities.iter().copied().collect()
}

/// A listed package.
fn listed(name: &str, capabilities: &[Capability]) -> Listed {
    Listed {
        name: name.to_owned(),
        capabilities: set(capabilities),
        fs: None,
        hosts: None,
    }
}

/// `listed` accepted `net` of `hosts`.
fn reaching(listed: Listed, hosts: &str) -> Listed {
    Listed {
        hosts: Some(hosts.to_owned()),
        ..listed
    }
}

/// An accepted `fs` shows each part its entry has, and a directory whose name holds the
/// line's own punctuation, a space, or what a terminal obeys is quoted, so none reads as
/// more than itself.
#[test]
fn a_listed_fs_shows_its_directories() {
    let line = |read: &[&str], write: &[&str], temp: bool| {
        let owned = |dirs: &[&str]| dirs.iter().map(|dir| (*dir).to_owned()).collect();
        let row = Listed {
            fs: Some(PackageFsGrant {
                read: owned(read),
                write: owned(write),
                temp,
            }),
            ..reaching(listed("dep", &[Capability::Fs, Capability::Net]), "a.test")
        };
        let mut out = String::new();
        push_listed(&mut out, &row, "");
        out
    };
    for (read, write, temp, shown) in [
        (
            &["src", "static"][..],
            &["static/generated"][..],
            true,
            "reads src, static; writes static/generated; temp",
        ),
        (&["."], &[], false, "reads ."),
        (&[], &[], true, "temp"),
        (&["a", "b"], &["b"], false, "reads a, b; writes b"),
        (&["a,b"], &[], false, r#"reads "a,b""#),
        (&["a; writes b"], &[], false, r#"reads "a; writes b""#),
        (&["a), net (*"], &[], false, r#"reads "a), net (*""#),
        (&["a\"; temp"], &[], false, r#"reads "a\"; temp""#),
        (&["a b"], &[], false, r#"reads "a b""#),
        // each mark alone, with no space to have it quoted
        (
            &["a;b", "a(b", "a)b", "a\"b"],
            &[],
            false,
            r#"reads "a;b", "a(b", "a)b", "a\"b""#,
        ),
        (&["a\u{202e}b"], &[], false, r#"reads "a\u{202e}b""#),
        // a fullwidth comma
        (&["a\u{ff0c}b"], &[], false, "reads \"a\u{ff0c}b\""),
    ] {
        assert_eq!(
            line(read, write, temp),
            format!("  dep: fs ({shown}), net (a.test)\n")
        );
    }
}

/// Every group prints, in order, each name and path escaped and a path
/// beneath the project shown relative to it, then what was read, what
/// wasn't, and what the listing doesn't see.
#[test]
fn a_listing_prints_each_group() {
    let root = PathBuf::from("/p");
    let listing = PolicyListing {
        accepted_named: vec![
            listed("a", &[Capability::Args, Capability::Stdout]),
            reaching(
                listed("n", &[Capability::Fs, Capability::Net]),
                "*, *.b.test, a.test:80",
            ),
        ],
        accepted_unnamed: vec![
            (listed("b", &[Capability::Exit]), Unnamed::Read),
            (
                reaching(listed("bn", &[Capability::Net]), "a.test"),
                Unnamed::Read,
            ),
            (listed("c", &[Capability::Stderr]), Unnamed::NotInstalled),
            (
                listed("d", &[Capability::Args]),
                Unnamed::Unread(Box::new(ResolveErrorKind::InvalidPackageName)),
            ),
        ],
        named_unaccepted: vec![
            listed("a", &[Capability::Fs, Capability::Spawn, Capability::Net]),
            listed("e\u{1b}[2J", &[Capability::Exit]),
        ],
        unacceptable: vec![
            Unacceptable {
                name: "f".to_owned(),
                root: PathBuf::from("/p/node_modules/e/node_modules/f"),
                capabilities: set(&[Capability::Args]),
                why: Unnameable::NotAtName,
            },
            Unacceptable {
                name: "g\u{1b}h".to_owned(),
                root: PathBuf::from("/elsewhere/node_modules/g\u{1b}h"),
                capabilities: set(&[Capability::Env]),
                why: Unnameable::Name,
            },
        ],
        computed: vec!["a".to_owned(), "\u{202e}z".to_owned()],
    };
    let census = Census {
        copies: Vec::<PackageCopy>::new(),
        packages: 12,
        files: 340,
        not_read: NotRead {
            links: 1,
            dangling: 2,
            holding_project: 1,
            unlistable: 2,
            too_large: 1,
            unparsed: 3,
            unreadable: 1,
        },
    };
    assert_eq!(
        render(&listing, Some(&census), &root, true),
        format!(
            "{LISTING_HEADER}accepted and named:
  a: args, stdout
  n: fs, net (*, *.b.test, a.test:80)
accepted, named by no file read:
  b: exit
  bn: net (a.test)
  c: stderr (not installed)
  d: args (not found, because it's no valid package name)
named, not accepted:
  a: fs, spawn, net
  e\\u{{1b}}[2J: exit
  (spawn can't be accepted for a package yet)
named by a copy no entry can accept:
  f at node_modules/e/node_modules/f: args
  g\\u{{1b}}h at /elsewhere/node_modules/g\\u{{1b}}h: env (no entry can name the package, because a key is a \
         package's whole name in npm's ASCII form, of letters, digits, '.', '_', '~', and '-', \
         each part starting with a letter or a digit, scoped or not)
unknown, an import() of a computed name:
  a, \\u{{202e}}z
read 340 files of 12 packages in node_modules; not read: 1 link it doesn't follow, to \
         nothing it read, 2 top-level links that lead to no directory, 1 top-level link to the \
         project, its node_modules, or a directory above them, 2 directories that can't be \
         listed, 1 file over 16 MiB, 3 files that don't parse as a module, 1 file that can't be \
         read
{REVIEW_SIGNAL}"
        )
    );
}

/// With nothing accepted or named, a line says so, naming the file only
/// where there is one, and with everything read, no count of what wasn't.
#[test]
fn an_empty_listing_says_so() {
    let census = Census {
        packages: 1,
        files: 1,
        ..Census::default()
    };
    assert_eq!(
        render(
            &PolicyListing::default(),
            Some(&census),
            Path::new("/p"),
            true
        ),
        format!(
            "{LISTING_HEADER}gro.policy.json accepts no package, and no package's files name a \
             host module that needs a grant
read 1 file of 1 package in node_modules
{REVIEW_SIGNAL}"
        )
    );
    assert_eq!(
        render(
            &PolicyListing::default(),
            Some(&census),
            Path::new("/p"),
            false
        ),
        format!(
            "{LISTING_HEADER}no package's files name a host module that needs a grant
read 1 file of 1 package in node_modules
{REVIEW_SIGNAL}"
        )
    );
}

/// With no `node_modules`, the summary says so, and an accepted package is
/// listed as not installed.
#[test]
fn no_node_modules_says_so() {
    let listing = PolicyListing {
        accepted_unnamed: vec![(listed("a", &[Capability::Args]), Unnamed::NotInstalled)],
        ..PolicyListing::default()
    };
    assert_eq!(
        render(&listing, None, Path::new("/p"), true),
        format!(
            "{LISTING_HEADER}accepted, named by no file read:
  a: args (not installed)
the project has no node_modules, so no package's files were read
{REVIEW_SIGNAL}"
        )
    );
}

/// With nothing accepted or named, the line saying so comes before the
/// packages with a computed `import()`.
#[test]
fn the_empty_line_comes_before_the_unknown_ones() {
    let listing = PolicyListing {
        computed: vec!["vite".to_owned()],
        ..PolicyListing::default()
    };
    assert_eq!(
        render(&listing, Some(&Census::default()), Path::new("/p"), true),
        format!(
            "{LISTING_HEADER}gro.policy.json accepts no package, and no package's files name a host module that \
             needs a grant
unknown, an import() of a computed name:
  vite
read 0 files of 0 packages in node_modules
{REVIEW_SIGNAL}"
        )
    );
}

/// The listing's header sets it apart from the diff, and the last line
/// says what both are and what gets past them.
#[test]
fn the_header_and_the_last_line_say_what_it_is() {
    assert_eq!(
        LISTING_HEADER,
        "every installed package's files, whether gro runs them or not:\n"
    );
    assert_eq!(
        REVIEW_SIGNAL,
        "this lists what files import by name, a review signal; it doesn't see what a module is \
         handed by a call or a re-export, what a computed import() or a patched intrinsic \
         reaches, an unlisted task, a gro run script, or a file changed after it ran"
    );
}

/// Each refusal before a listing exits 2, but a tree that can't be read,
/// which exits 1.
#[test]
fn a_refusal_exits_by_whose_change_it_needs() {
    let census = CensusError {
        dir: PathBuf::from("/p/node_modules/a"),
        source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    };
    for (error, code, text) in [
        (
            ListingError::NoPackageJson {
                by: ProjectUse::List,
                dir: PathBuf::from("/p\u{1b}"),
            },
            EXIT_USAGE,
            "gro policy lists the packages of the project at the working directory, and \
             /p\\u{1b} holds no package.json",
        ),
        (
            ListingError::TypeMarker {
                by: ProjectUse::List,
                path: PathBuf::from("/p/package.json"),
            },
            EXIT_USAGE,
            "gro policy lists the packages of the project at the working directory, and \
             /p/package.json only marks a module type, as no project's package.json does",
        ),
        (
            ListingError::Project {
                by: ProjectUse::List,
                kind: ResolveErrorKind::NoPackageJson(PathBuf::from("/p")),
            },
            EXIT_USAGE,
            &*format!(
                "gro policy can't read the project: {}",
                ResolveErrorKind::NoPackageJson(PathBuf::from("/p"))
            ),
        ),
        (
            ListingError::Project {
                by: ProjectUse::List,
                kind: ResolveErrorKind::Io {
                    path: PathBuf::from("/p/package.json"),
                    kind: std::io::ErrorKind::PermissionDenied,
                    message: "denied\u{7}".to_owned(),
                },
            },
            EXIT_FAILURE,
            "gro policy can't read the project: failed to read /p/package.json: denied\\u{7}",
        ),
        (
            ListingError::NoPackageJson {
                by: ProjectUse::Trust,
                dir: PathBuf::from("/p"),
            },
            EXIT_USAGE,
            "gro trust trusts directories for the project at the working directory, and /p holds \
             no package.json",
        ),
        (
            ListingError::Census(census),
            EXIT_FAILURE,
            "gro policy can't list /p/node_modules/a: permission denied",
        ),
    ] {
        assert_eq!(
            (error.to_string(), error.exit_code()),
            (text.replace("gro ", &format!("{BINARY_NAME} ")), code)
        );
    }
}

/// What a chain of `paths` is.
fn chain(paths: &[&str]) -> Chain {
    Chain::of_static(paths.iter().map(|path| Hop::File(PathBuf::from(path))))
}

/// What `needs` holds, each with its chain.
fn needs(needs: &[(Need, &[&str])]) -> Needs {
    let mut capabilities = Capabilities::default();
    let mut unbuilt = Vec::new();
    for (need, _) in needs {
        match need {
            Need::Grant(capability) => capabilities.insert(*capability),
            Need::Unbuilt(stem) => unbuilt.push(*stem),
        }
    }
    Needs {
        capabilities,
        unbuilt,
        chains: needs
            .iter()
            .map(|(need, paths)| (*need, chain(paths)))
            .collect(),
    }
}

/// An entry of `kind` at `shown` in `/p`.
fn run_entry(shown: &str, kind: EntryKind) -> RunEntry {
    RunEntry {
        path: Path::new("/p").join(shown),
        shown: shown.to_owned(),
        kind,
    }
}

/// An entry's graph with nothing refused.
fn inferred(shown: &str, kind: EntryKind) -> InferredEntry {
    InferredEntry {
        shown: shown.to_owned(),
        kind,
        refused: Vec::new(),
        more_fatal: 0,
        more_if_run: 0,
        computed: Vec::new(),
    }
}

/// The chain of `paths`, those at `by_import` imported by an `import()`, and
/// its last module importing what it reaches by one where `last_by_import`.
fn marked(paths: &[&str], by_import: &[usize], last_by_import: bool) -> Chain {
    Chain {
        links: paths
            .iter()
            .enumerate()
            .map(|(at, path)| Link {
                hop: Hop::File(PathBuf::from(path)),
                by_import: by_import.contains(&at),
            })
            .collect(),
        last_by_import,
    }
}

/// A refusal of `specifier` at the end of `paths`.
fn refusal(specifier: Option<&str>, fatal: bool, why: RefusalWhy, paths: &[&str]) -> EntryRefusal {
    EntryRefusal {
        specifier: specifier.map(str::to_owned),
        fatal,
        why,
        chain: chain(paths),
    }
}

/// Every state of the diff prints, in order: what gro runs, what the
/// project's own modules reach, what needs acceptance with each kind's
/// chain, what needs what no edit to the file accepts, what's accepted and
/// needed by nothing gro runs, the entries that fail on gro, then what's
/// refused only if an `import()` runs and the computed imports, each name
/// and path escaped and a path beneath the project shown relative to it,
/// every `import()` on a chain marked, and no matching line; `gro check`
/// prints the file's sections alone, failing only for what needs acceptance.
#[test]
fn a_diff_prints_each_state() {
    let root = PathBuf::from("/p");
    let entries = RunEntries {
        entries: vec![
            run_entry("gro.config.ts", EntryKind::Config),
            run_entry("src/routes/data.gen.ts", EntryKind::Genfile),
            run_entry("src/lib/report.task.ts", EntryKind::ListedTask),
        ],
        gone_tasks: vec!["src/lib/gone.task.ts".to_owned()],
    };
    let config = "/p/gro.config.ts";
    let data = "/p/src/routes/data.gen.ts";
    let report = "/p/src/lib/report.task.ts";
    let inference = Inference {
        entries: vec![
            InferredEntry {
                refused: vec![EntryRefusal {
                    specifier: Some("x\"\nFix: y\u{1b}".to_owned()),
                    fatal: true,
                    why: RefusalWhy::Unresolved("no such package is installed".to_owned()),
                    chain: Chain::of_static(vec![
                        Hop::Gro("binary_main.ts"),
                        Hop::Gro("cli.ts"),
                        Hop::File(PathBuf::from("/p/node_modules/peer/e.js")),
                    ]),
                }],
                more_fatal: 3,
                ..inferred("@fuzdev/gro/binary_main.ts", EntryKind::Gro)
            },
            InferredEntry {
                refused: vec![refusal(None, true, RefusalWhy::Unparsed, &[config])],
                ..inferred("gro.config.ts", EntryKind::Config)
            },
            InferredEntry {
                refused: vec![
                    refusal(
                        Some("@fuzdev/gro/watch.ts"),
                        false,
                        RefusalWhy::Unbuilt,
                        &[data, "/p/src/lib/watching.ts"],
                    ),
                    refusal(
                        Some("node:util"),
                        false,
                        RefusalWhy::NodeBuiltin,
                        &[data, "/p/src/lib/watching.ts"],
                    ),
                    refusal(
                        Some("@fuzdev/gro/clock.ts"),
                        false,
                        RefusalWhy::Unbuilt,
                        &[data, "/p/src/lib/watching.ts"],
                    ),
                    refusal(
                        Some("node:url"),
                        false,
                        RefusalWhy::NodeBuiltin,
                        &[data, "/p/src/lib/watching.ts"],
                    ),
                ]
                .into_iter()
                .map(|refusal| {
                    let last = refusal.specifier.as_deref() == Some("node:util");
                    EntryRefusal {
                        chain: marked(&[data, "/p/src/lib/watching.ts"], &[1], last),
                        ..refusal
                    }
                })
                .collect(),
                computed: vec![Holder::Project, Holder::Package("svelte\u{1b}".to_owned())],
                ..inferred("src/routes/data.gen.ts", EntryKind::Genfile)
            },
            InferredEntry {
                refused: vec![
                    refusal(
                        Some("node:path"),
                        true,
                        RefusalWhy::NodeBuiltin,
                        &[report, "/p/src/lib/util.ts"],
                    ),
                    refusal(
                        Some("$lib/x.ts"),
                        true,
                        RefusalWhy::Unresolved("it names no package".to_owned()),
                        &[report],
                    ),
                    refusal(
                        Some("./enum.ts"),
                        true,
                        RefusalWhy::Unloaded(
                            "its TypeScript has an enum, which gro doesn't strip".to_owned(),
                        ),
                        &[report],
                    ),
                    refusal(
                        Some("node:os"),
                        true,
                        RefusalWhy::NodeBuiltin,
                        &[report, "/p/src/lib/util.ts"],
                    ),
                    refusal(
                        Some("./gone.ts"),
                        true,
                        RefusalWhy::Unresolved("nothing is there".to_owned()),
                        &[report, "/p/src/lib/util.ts"],
                    ),
                    refusal(
                        Some("node:fs"),
                        true,
                        RefusalWhy::NodeBuiltin,
                        &[report, "/p/src/lib/util.ts", "/p/src/lib/deep.ts"],
                    ),
                    EntryRefusal {
                        chain: marked(&[report], &[], true),
                        ..refusal(Some("./broken.js"), false, RefusalWhy::Unparsed, &[report])
                    },
                ],
                ..inferred("src/lib/report.task.ts", EntryKind::ListedTask)
            },
        ],
        project: needs(&[(Need::Grant(Capability::Fs), &[config])]),
        packages: Vec::new(),
        gone_tasks: entries.gone_tasks.clone(),
    };
    let repos = "/p/node_modules/@fuzdev/fuz_repos/dist";
    let lazy = Chain {
        links: vec![
            Link {
                hop: Hop::File(PathBuf::from(config)),
                by_import: false,
            },
            Link {
                hop: Hop::File(PathBuf::from("/p/src/lib/lazy.ts")),
                by_import: true,
            },
            Link {
                hop: Hop::File(PathBuf::from("/p/node_modules/@scope/files/err.js")),
                by_import: false,
            },
        ],
        last_by_import: true,
    };
    let mut files_needs = needs(&[(
        Need::Grant(Capability::Stdout),
        &[config, "/p/node_modules/@scope/files/log.js"],
    )]);
    files_needs.capabilities.insert(Capability::Stderr);
    files_needs
        .chains
        .push((Need::Grant(Capability::Stderr), lazy));
    let policy_diff = PolicyDiff {
        needs_acceptance: vec![
            NeedsAcceptance {
                name: "@scope/files".to_owned(),
                root: PathBuf::from("/p/node_modules/@scope/files"),
                needs: files_needs,
                unnameable: None,
            },
            NeedsAcceptance {
                name: "fetcher".to_owned(),
                root: PathBuf::from("/p/node_modules/fetcher"),
                needs: needs(&[
                    (
                        Need::Grant(Capability::Fs),
                        &[data, "/p/node_modules/fetcher/a.js"],
                    ),
                    (
                        Need::Grant(Capability::Net),
                        &[data, "/p/node_modules/fetcher/n.js"],
                    ),
                ]),
                unnameable: None,
            },
        ],
        cannot_accept: vec![
            NeedsAcceptance {
                name: "@fuzdev/fuz_repos".to_owned(),
                root: PathBuf::from("/p/node_modules/@fuzdev/fuz_repos"),
                needs: needs(&[
                    (
                        Need::Grant(Capability::Env),
                        &[report, &format!("{repos}/env.js")],
                    ),
                    (
                        Need::Grant(Capability::Spawn),
                        &[
                            report,
                            &format!("{repos}/index.js"),
                            &format!("{repos}/git.js"),
                        ],
                    ),
                ]),
                unnameable: None,
            },
            NeedsAcceptance {
                name: "fetcher".to_owned(),
                root: PathBuf::from("/p/node_modules/fetcher"),
                needs: needs(&[
                    (
                        Need::Unbuilt("@fuzdev/gro/watch"),
                        &[data, "/p/node_modules/fetcher/b.js"],
                    ),
                    (
                        Need::Unbuilt("@fuzdev/gro/clock"),
                        &[data, "/p/node_modules/fetcher/c.js"],
                    ),
                ]),
                unnameable: None,
            },
            NeedsAcceptance {
                name: "inner".to_owned(),
                root: PathBuf::from("/p/node_modules/a/node_modules/inner"),
                needs: needs(&[(
                    Need::Grant(Capability::Exit),
                    &[data, "/p/node_modules/a/node_modules/inner/i.js"],
                )]),
                unnameable: Some(Unnameable::NotAtName),
            },
            NeedsAcceptance {
                name: "e\u{1b}[2J".to_owned(),
                root: PathBuf::from("/elsewhere/e"),
                needs: needs(&[
                    (Need::Grant(Capability::Args), &[data, "/elsewhere/e/i.js"]),
                    (
                        Need::Unbuilt("@fuzdev/gro/watch"),
                        &[data, "/elsewhere/e/i.js"],
                    ),
                ]),
                unnameable: Some(Unnameable::HoldsProject),
            },
        ],
        unneeded: vec![
            (listed("ok", &[Capability::Exit]), Unnamed::Read),
            (
                listed("old_pkg", &[Capability::Stdout]),
                Unnamed::NotInstalled,
            ),
            (
                listed("odd", &[Capability::Args]),
                Unnamed::Unread(Box::new(ResolveErrorKind::InvalidPackageName)),
            ),
        ],
        gone_tasks: vec!["src/lib/gone\u{1b}.task.ts".to_owned()],
    };
    let file_sections = "needs acceptance:
  @scope/files: stdout, stderr
    stdout: gro.config.ts -> node_modules/@scope/files/log.js
    stderr by import(): gro.config.ts -> import() src/lib/lazy.ts -> \
         node_modules/@scope/files/err.js
  fetcher: fs, net
    fs: src/routes/data.gen.ts -> node_modules/fetcher/a.js
    net: src/routes/data.gen.ts -> node_modules/fetcher/n.js
needs what gro.policy.json can't accept:
  @fuzdev/fuz_repos: env, spawn (env and spawn can't be accepted for a package yet)
    env: src/lib/report.task.ts -> node_modules/@fuzdev/fuz_repos/dist/env.js
    spawn: src/lib/report.task.ts -> node_modules/@fuzdev/fuz_repos/dist/index.js -> \
         node_modules/@fuzdev/fuz_repos/dist/git.js
  fetcher: watch, clock (watch and clock aren't on gro yet)
    watch: src/routes/data.gen.ts -> node_modules/fetcher/b.js
    clock: src/routes/data.gen.ts -> node_modules/fetcher/c.js
  inner at node_modules/a/node_modules/inner: exit (a copy no entry can accept)
    exit: src/routes/data.gen.ts -> node_modules/a/node_modules/inner/i.js
  e\\u{1b}[2J at /elsewhere/e: args, watch (watch isn't on gro yet; no entry can name the package, \
         because its directory holds the project)
    args: src/routes/data.gen.ts -> /elsewhere/e/i.js
    watch: src/routes/data.gen.ts -> /elsewhere/e/i.js
accepted, needed by nothing gro runs:
  ok: exit
  old_pkg: stdout (not installed)
  odd: args (not found, because it's no valid package name)
  src/lib/gone\\u{1b}.task.ts, listed with no file there
";
    assert_eq!(
        render_diff(true, &entries, &inference, &policy_diff, &root),
        format!(
            "gro runs gro.config.ts, 1 genfile, and 1 listed task here
the project's own modules reach fs
{file_sections}fails on gro:
  @fuzdev/gro/binary_main.ts, which every command runs
    -> @fuzdev/gro/cli.ts
       -> node_modules/peer/e.js
         imports \"x\\\"\\nFix: y\\u001b\", which gro refuses, because no such package is \
         installed
    and 3 more refusals beneath this entry
  gro.config.ts
    doesn't parse as a module on gro
  src/lib/report.task.ts (listed)
    imports \"$lib/x.ts\", which gro refuses, because it names no package
    imports \"./enum.ts\", which doesn't load on gro, because its TypeScript has an enum, which \
         gro doesn't strip
    -> src/lib/util.ts
      imports \"node:path\" and \"node:os\", Node built-ins
      imports \"./gone.ts\", which gro refuses, because nothing is there
       -> src/lib/deep.ts
         imports \"node:fs\", a Node built-in
refused if its import() runs:
  src/routes/data.gen.ts
    -> import() src/lib/watching.ts
      imports \"@fuzdev/gro/watch.ts\" and \"@fuzdev/gro/clock.ts\", host modules not on gro yet
      imports \"node:util\" by import(), a Node built-in
      imports \"node:url\", a Node built-in
  src/lib/report.task.ts (listed)
    imports \"./broken.js\" by import(), which doesn't parse as a module on gro
an import() of a computed name, unknown to this diff:
  src/routes/data.gen.ts, in the project and svelte\\u{{1b}}
"
        )
    );
    // `gro check` prints the file's sections alone, failing on what needs
    // acceptance and on nothing else
    assert_eq!(
        render_check(&policy_diff, &root),
        PolicyCheck {
            text: file_sections.to_owned(),
            fails: true,
        }
    );
    let cleared = PolicyDiff {
        needs_acceptance: Vec::new(),
        ..policy_diff
    };
    let checked = render_check(&cleared, &root);
    assert!(!checked.fails);
    assert!(
        checked
            .text
            .starts_with("needs what gro.policy.json can't accept:\n"),
        "{}",
        checked.text
    );
    let pruned = PolicyDiff {
        unneeded: Vec::new(),
        gone_tasks: Vec::new(),
        ..cleared
    };
    assert!(!render_check(&pruned, &root).fails);
    assert!(
        !render_check(&pruned, &root)
            .text
            .contains("accepted, imported")
    );
    assert_eq!(
        render_check(&PolicyDiff::default(), &root),
        PolicyCheck {
            text: String::new(),
            fails: false,
        }
    );
}

/// With nothing to accept, prune, or fix, one line says the file matches,
/// naming the listed tasks only where there are some, and with no file, that
/// no package needs a grant; with nothing gro runs, neither prints.
#[test]
fn a_matching_diff_is_one_line() {
    let root = PathBuf::from("/p");
    let matching = PolicyDiff::default();
    let inference = Inference::default();
    let with_tasks = RunEntries {
        entries: vec![
            run_entry("src/routes/blog.gen.ts", EntryKind::Genfile),
            run_entry("src/routes/post.task.ts", EntryKind::ListedTask),
            run_entry("src/routes/update_post.task.ts", EntryKind::ListedTask),
        ],
        gone_tasks: Vec::new(),
    };
    let fs = Inference {
        project: needs(&[(Need::Grant(Capability::Fs), &["/p/src/routes/blog.gen.ts"])]),
        ..Inference::default()
    };
    assert_eq!(
        render_diff(true, &with_tasks, &fs, &matching, &root),
        "gro runs 1 genfile and 2 listed tasks here
the project's own modules reach fs
gro.policy.json matches what gro runs here, accepting what the packages reached need and nothing \
         more, and each listed task loads on gro
"
    );
    let config = RunEntries {
        entries: vec![
            run_entry("gro.config.ts", EntryKind::Config),
            run_entry("src/a.gen.ts", EntryKind::Genfile),
            run_entry("src/b.gen.ts", EntryKind::Genfile),
        ],
        gone_tasks: Vec::new(),
    };
    assert_eq!(
        render_diff(true, &config, &inference, &matching, &root),
        "gro runs gro.config.ts and 2 genfiles here
gro.policy.json matches what gro runs here, accepting what the packages reached need and nothing \
         more
"
    );
    let reach = Inference {
        project: needs(&[
            (Need::Grant(Capability::Env), &["/p/gro.config.ts"]),
            (Need::Grant(Capability::Fs), &["/p/gro.config.ts"]),
            (Need::Grant(Capability::Spawn), &["/p/gro.config.ts"]),
        ]),
        ..Inference::default()
    };
    assert_eq!(
        render_diff(false, &config, &reach, &matching, &root),
        "gro.policy.json doesn't exist here, so the project accepts no package and lists no task
gro runs gro.config.ts and 2 genfiles here
the project's own modules reach env, fs, and spawn
no package gro runs here needs a grant
"
    );
    assert_eq!(
        render_diff(false, &RunEntries::default(), &inference, &matching, &root),
        "gro.policy.json doesn't exist here, so the project accepts no package and lists no task
gro runs none of the project's own modules here, with no gro.config.ts, no genfile under src, \
         and no listed task
"
    );
}

/// A package no entry can name because the project root's `node_modules`
/// couldn't be looked in says why short, and a lone host module not on gro
/// yet is one.
#[test]
fn an_unread_name_and_a_lone_host_module_say_so_short() {
    let root = PathBuf::from("/p");
    let entries = RunEntries {
        entries: vec![run_entry("gro.config.ts", EntryKind::Config)],
        gone_tasks: Vec::new(),
    };
    let config = "/p/gro.config.ts";
    let inference = Inference {
        entries: vec![InferredEntry {
            refused: vec![refusal(
                Some("@fuzdev/gro/watch.ts"),
                true,
                RefusalWhy::Unbuilt,
                &[config],
            )],
            ..inferred("gro.config.ts", EntryKind::Config)
        }],
        ..Inference::default()
    };
    let policy_diff = PolicyDiff {
        needs_acceptance: vec![NeedsAcceptance {
            name: "dep".to_owned(),
            root: PathBuf::from("/p/node_modules/a/node_modules/dep"),
            needs: needs(&[(
                Need::Grant(Capability::Fs),
                &[config, "/p/node_modules/a/node_modules/dep/i.js"],
            )]),
            unnameable: Some(Unnameable::Unread(Box::new(
                ResolveErrorKind::InvalidPackageName,
            ))),
        }],
        ..PolicyDiff::default()
    };
    assert_eq!(
        render_diff(true, &entries, &inference, &policy_diff, &root),
        "gro runs gro.config.ts here
needs acceptance:
  dep at node_modules/a/node_modules/dep: fs (an entry names a package by its name in the \
         project root's own node_modules, and the one there by that name couldn't be found, \
         because it's no valid package name)
    fs: gro.config.ts -> node_modules/a/node_modules/dep/i.js
fails on gro:
  gro.config.ts
    imports \"@fuzdev/gro/watch.ts\", a host module not on gro yet
"
    );
}

/// A peer of Gro's is one row beneath its entry whatever the subpaths, a
/// chain past [`TREE_DEPTH`] hops prints each deeper hop at that depth's
/// column with its depth, and one more refusal is one.
#[test]
fn a_peer_is_one_row_and_a_deep_chain_stays_narrow() {
    let root = PathBuf::from("/p");
    let entries = RunEntries {
        entries: vec![run_entry("gro.config.ts", EntryKind::Config)],
        gone_tasks: Vec::new(),
    };
    let paths: Vec<String> = std::iter::once("/p/gro.config.ts".to_owned())
        .chain((1..=TREE_DEPTH + 2).map(|at| format!("/p/src/m{at}.ts")))
        .collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let peer = |specifier: &str| {
        refusal(
            Some(specifier),
            true,
            RefusalWhy::Peer {
                name: "q".to_owned(),
                why: "Gro needs it at \"^1\", and none is installed".to_owned(),
            },
            &paths[..2],
        )
    };
    let inference = Inference {
        entries: vec![InferredEntry {
            refused: vec![
                peer("q/a.ts"),
                refusal(Some("node:fs"), true, RefusalWhy::NodeBuiltin, &paths),
            ],
            more_fatal: 1,
            ..inferred("gro.config.ts", EntryKind::Config)
        }],
        ..Inference::default()
    };
    let mut hops = String::new();
    for (depth, path) in paths.iter().enumerate().skip(1) {
        let path = path.trim_start_matches("/p/");
        let arrow = 3 * depth.min(TREE_DEPTH) + 1;
        if depth > TREE_DEPTH {
            let _ = writeln!(hops, "{:arrow$}-> [{depth}] {path}", "");
        } else {
            let _ = writeln!(hops, "{:arrow$}-> {path}", "");
        }
    }
    let rows = 3 * TREE_DEPTH + 3;
    assert_eq!(
        render_diff(true, &entries, &inference, &PolicyDiff::default(), &root),
        format!(
            "gro runs gro.config.ts here
fails on gro:
  gro.config.ts
    reaches the package \"q\", which gro refuses, because Gro needs it at \"^1\", and none is \
             installed
{hops}{:rows$}imports \"node:fs\", a Node built-in
    and 1 more refusal beneath this entry
",
            ""
        )
    );
    assert!(hops.contains("-> [9] src/m9.ts"), "{hops}");
}
