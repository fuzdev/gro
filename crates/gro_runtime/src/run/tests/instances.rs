//! Tests for a package's instance of a builtin row: a namespace of its own
//! over the row's prototypes, declared as the run starts for a package the
//! policy file accepts `fs`, reached by its import and by no specifier a
//! program writes.

use std::path::{Path, PathBuf};

use super::super::{Ended, run_recorded};
use crate::confine::Confinement;
use crate::engine::{EngineOptions, init_engine};
use crate::file_id::FileId;
use crate::loader::graph::Recording;
use crate::loader::refused::{FsNeed, NeededGrant, Refusal, RefusedBy};
use crate::policy::{AcceptedGrants, AcceptedPackage, Installed, PackageFsGrant};
use crate::test_support::{TestDir, never_exits, run_authority};
use crate::{Authority, FsGrant, GrantedDir, Grants, RuntimeOptions, STACK_SIZE};

/// The package `dep`, whose `fs()` returns its namespace of `fs.ts`, as it
/// imported it statically and again by `import()`.
const DEP: [(&str, &str); 2] = [
    (
        "node_modules/dep/package.json",
        r#"{"name": "dep", "type": "module", "exports": "./a.js"}"#,
    ),
    (
        "node_modules/dep/a.js",
        "import * as fs from '@fuzdev/gro/fs.ts';
export const namespaces = async () => [fs, await import('@fuzdev/gro/fs.ts')];
",
    ),
];

/// Writes `files` and `links` (a path and its target, made a symlink) into
/// a fresh project named for `name`, then runs its `main.mjs` as `gro run`
/// does, recording off, granted what `grants` makes of the project's real
/// root, with `dep` at the project's `node_modules/dep` accepted `accepted`,
/// and returns how the run ended.
pub(super) fn run_dep(
    name: &str,
    files: &[(&str, &str)],
    links: &[(&str, &str)],
    accepted: Option<PackageFsGrant>,
    grants: impl FnOnce(&Path) -> Grants,
    temp_dir: Option<&Path>,
) -> Ended {
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let test_dir = TestDir::on_disk(&format!("instances_{name}"));
    let package_json = [("package.json", r#"{"name": "fixture", "type": "module"}"#)];
    for (file, content) in package_json.iter().chain(&DEP).chain(files) {
        let path = test_dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    for (link, target) in links {
        let path = test_dir.path().join(link);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, path).unwrap();
    }
    let dir = std::fs::canonicalize(test_dir.path()).unwrap();
    let options = RuntimeOptions {
        authority: Authority::Confined {
            project: grants(&dir),
            packages: vec![AcceptedPackage {
                name: "dep".to_owned(),
                installed: Installed::At(dir.join("node_modules/dep")),
                accepted: AcceptedGrants {
                    fs: accepted,
                    ..AcceptedGrants::default()
                },
            }],
        },
        exit_step: Some(never_exits),
        temp_dir: temp_dir.map(Path::to_path_buf),
        ..crate::test_support::source_options()
    };
    let entry = dir.join("main.mjs");
    std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || run_recorded(engine, &options, &entry, &dir, Recording::Off).0)
        .unwrap()
        .join()
        .unwrap()
}

/// The project's grants as the tests' runs give them, `fs` reading the
/// project's root.
pub(super) fn project_grants(_: &Path) -> Grants {
    let Authority::Confined { project, .. } = run_authority() else {
        unreachable!("the tests' authority is confined");
    };
    project
}

/// A package accepted `fs` imports a namespace of its own, the same one at
/// each import, beside the project's: its root and the root's functions its
/// own, its exports the same names, frozen, and each kind of handle's
/// prototype the one the project's handles have, so a handle's methods are
/// one set whoever made it. A package not accepted `fs` is refused it, as
/// before, and the project's namespace is the one it always had.
#[test]
fn a_package_accepted_fs_imports_a_namespace_of_its_own_over_shared_prototypes() {
    let main = "import * as own from '@fuzdev/gro/fs.ts';
import { namespaces } from 'dep';
const check = (what, ok) => { if (!ok) throw new Error(what); };
const [theirs, again] = await namespaces();
const proto = Object.getPrototypeOf;
check('the namespaces differ', own !== theirs && own.fs !== theirs.fs);
check('the package imports one namespace', theirs === again);
check('the project imports one namespace', own === await import('@fuzdev/gro/fs.ts'));
check('the roots\\' functions differ', own.fs.open_dir !== theirs.fs.open_dir
\t&& own.fs.real_path !== theirs.fs.real_path && own.fs.temp_dir !== theirs.fs.temp_dir);
check('the same exports', JSON.stringify(Object.keys(own)) === JSON.stringify(Object.keys(theirs)));
check('the same root keys', JSON.stringify(Reflect.ownKeys(own.fs)) === JSON.stringify(Reflect.ownKeys(theirs.fs)));
check('the root is frozen', Object.isFrozen(theirs.fs) && proto(theirs.fs) === null);
check('FsDir is shared', proto(own.fs.project) === proto(theirs.fs.project));
check('FsReadDir is shared', proto(proto(own.fs.project)) === proto(proto(theirs.fs.project)));
const opened = await theirs.fs.open_dir(own.fs.project.path);
check('an opened FsDir is shared', proto(opened) === proto(own.fs.project));
check('a read-only one too', proto(opened.readonly()) === proto(own.fs.project.readonly()));
const listing = own.fs.project.list();
const theirs_listing = theirs.fs.project.list();
check('a listing too', proto(listing) === proto(theirs_listing));
";
    let ended = run_dep(
        "own_namespace",
        &[("main.mjs", main)],
        &[],
        Some(accepting(&["."], &[], false)),
        project_grants,
        None,
    );
    assert!(ended.result.is_ok(), "{:?}", ended.result);
    let refused = "import { namespaces } from 'dep';
await namespaces();
";
    let ended = run_dep(
        "unaccepted",
        &[("main.mjs", refused)],
        &[],
        None,
        project_grants,
        None,
    );
    let error = ended.result.unwrap_err().to_string();
    assert!(
        error.contains("which package 'dep' isn't granted"),
        "{error}"
    );
}

/// No specifier a program writes reaches an instance: its facade's name, a
/// `builtin:` URL with `?holder=`, is refused from source, by a static
/// import and an `import()` alike, from the project and from the package
/// itself, whether or not the run declared the instance.
#[test]
fn an_instance_s_name_is_refused_from_source() {
    let forged = "builtin:@fuzdev/gro/fs.ts?holder=1";
    for accepted in [Some(PackageFsGrant::default()), None] {
        let dynamic = format!(
            "let thrown;
try {{ await import('{forged}'); }} catch (error) {{ thrown = String(error); }}
if (!thrown || !thrown.includes(\"the scheme 'builtin:' is not supported\")) throw new Error(`loaded: ${{thrown}}`);
"
        );
        let ended = run_dep(
            "forged_dynamic",
            &[("main.mjs", &dynamic)],
            &[],
            accepted.clone(),
            project_grants,
            None,
        );
        assert!(ended.result.is_ok(), "{:?}", ended.result);
        let from_dep = "import { forged } from 'dep/f.js';\nawait forged();\n";
        let dep_forged = format!(
            "export const forged = async () => {{ {} }};\n",
            dynamic.replace('\n', " ")
        );
        let files = [
            ("main.mjs", from_dep),
            (
                "node_modules/dep/package.json",
                r#"{"name": "dep", "type": "module", "exports": {".": "./a.js", "./f.js": "./f.js"}}"#,
            ),
            ("node_modules/dep/f.js", dep_forged.as_str()),
        ];
        let ended = run_dep(
            "forged_from_dep",
            &files,
            &[],
            accepted.clone(),
            project_grants,
            None,
        );
        assert!(ended.result.is_ok(), "{:?}", ended.result);
        let ended = run_dep(
            "forged_static",
            &[("main.mjs", &format!("import * as fs from '{forged}';\n"))],
            &[],
            accepted,
            project_grants,
            None,
        );
        let error = ended.result.unwrap_err().to_string();
        assert!(
            error.contains("the scheme 'builtin:' is not supported"),
            "{error}"
        );
    }
}

/// A package's accepted fs grant: `read`, `write`, and `temp`.
pub(super) fn accepting(read: &[&str], write: &[&str], temp: bool) -> PackageFsGrant {
    let dirs = |dirs: &[&str]| dirs.iter().map(|dir| (*dir).to_owned()).collect();
    PackageFsGrant {
        read: dirs(read),
        write: dirs(write),
        temp,
    }
}

/// The project's grants as [`project_grants`] gives them, `fs` writing
/// each of `write`, directories of the project at `dir`, and making
/// temporary directories when `temp` says.
fn writing(dir: &Path, write: &[&str], temp: bool) -> Grants {
    let mut grants = project_grants(dir);
    let mut fs = FsGrant {
        temp,
        ..FsGrant::default()
    };
    for path in write {
        let path: PathBuf = dir.join(path);
        let real = std::fs::canonicalize(&path).unwrap();
        let id = FileId::of(&std::fs::metadata(&real).unwrap());
        fs.write.insert(path, GrantedDir { real, id });
    }
    grants.fs = Some(fs);
    grants
}

/// The package `dep`'s `probe.js`, whose `probe(root)` runs each of
/// `calls`, a JS expression over its `fs` root, its project's root `root`,
/// and a hand-over `handed`, and gives what each did: a string it
/// returned, `ok` for anything else, or the kind of what it threw.
fn probe_module(calls: &[&str]) -> String {
    let calls: Vec<String> = calls
        .iter()
        .map(|call| format!("\tawait outcome(async () => {call}),"))
        .collect();
    format!(
        "import {{ fs }} from '@fuzdev/gro/fs.ts';
export {{ fs }};
const outcome = async (call) => {{
\ttry {{ const value = await call(); return typeof value === 'string' ? value : 'ok'; }}
\tcatch (error) {{ return error?.kind ?? String(error); }}
}};
export const probe = async (root, handed) => [
{}
];
",
        calls.join("\n")
    )
}

/// `dep`'s `package.json` exporting `probe.js` too.
const DEP_PROBE_PACKAGE: &str =
    r#"{"name": "dep", "type": "module", "exports": {".": "./a.js", "./probe.js": "./probe.js"}}"#;

/// The kinds of what `got` holds, as a run's main module throws them,
/// `expected` as it's compared: `main.mjs` runs `dep`'s probe and throws
/// unless each outcome is what's expected, the root written `ROOT`.
fn probe_main(expected: &[&str]) -> String {
    format!(
        "import {{ fs }} from '@fuzdev/gro/fs.ts';
import {{ probe }} from 'dep/probe.js';
const root = fs.project.path;
const got = await probe(root, fs.project);
const expected = {}.map((outcome) => outcome.replace('ROOT', root));
if (JSON.stringify(got) !== JSON.stringify(expected)) throw new Error(`got ${{JSON.stringify(got)}}`);
",
        serde_json::to_string(expected).unwrap()
    )
}

/// The project's tree the probes run in: `pub` and `secret`, each with a
/// file, and `w`, empty.
const TREE: [(&str, &str); 3] = [("pub/p.txt", "P"), ("secret/s.txt", "S"), ("w/.keep", "")];

/// Runs `calls` from `dep`'s probe, `dep` accepted `accepted`, the project
/// granted what `grants` makes, holding the outcomes to `expected`, and
/// returns how the run ended.
fn run_probe(
    name: &str,
    calls: &[&str],
    expected: &[&str],
    links: &[(&str, &str)],
    accepted: PackageFsGrant,
    grants: impl FnOnce(&Path) -> Grants,
    temp_dir: Option<&Path>,
) -> Ended {
    let probe = probe_module(calls);
    let main = probe_main(expected);
    let mut files: Vec<(&str, &str)> = TREE.to_vec();
    files.extend([
        ("main.mjs", main.as_str()),
        ("node_modules/dep/package.json", DEP_PROBE_PACKAGE),
        ("node_modules/dep/probe.js", probe.as_str()),
    ]);
    let ended = run_dep(name, &files, links, Some(accepted), grants, temp_dir);
    assert!(ended.result.is_ok(), "{name}: {:?}", ended.result);
    ended
}

/// The refusals `ended` lists, each its need, package, and message.
fn listed(ended: &Ended) -> Vec<(Option<FsNeed>, Option<&str>, String)> {
    ended
        .refused
        .listed
        .iter()
        .map(
            |Refusal {
                 by,
                 message,
                 package,
             }| {
                let RefusedBy::Fs(need) = by else {
                    panic!("an fs refusal: {by:?} {message}");
                };
                (*need, package.as_deref(), message.clone())
            },
        )
        .collect()
}

/// A package's `fs` reaches only the directories it's accepted, where the
/// run reaches them, at what both allow: `fs.open_dir` and `fs.real_path`
/// within them, nothing outside, also through `fs.project`, whose scope is
/// nothing unless the package is accepted `.` and whose `dir()` reaches no
/// directory outside them and only narrows inside one; a write where only a
/// read's accepted, and a temporary directory it isn't accepted, refused.
/// Each refusal names the package, with what the policy file would accept
/// it and, where the run lacks it too, the run's grant.
#[test]
fn a_package_s_fs_reaches_its_view_alone() {
    let calls = [
        "(await fs.open_dir(root + '/pub')).read_text('p.txt')",
        "fs.open_dir(root + '/secret')",
        "fs.open_dir(root)",
        "fs.real_path(root + '/pub/p.txt')",
        "fs.real_path(root + '/secret/s.txt')",
        "fs.project.read_text('pub/p.txt')",
        "fs.project.dir('secret')",
        "fs.project.dir('pub').read_text('p.txt')",
        "(await fs.open_dir(root + '/pub')).dir('.').read_text('p.txt')",
        "(await fs.open_dir(root + '/pub')).write('x.txt', 'x')",
        "fs.temp_dir()",
    ];
    let expected = [
        "P",
        "not_granted",
        "not_granted",
        "ROOT/pub/p.txt",
        "not_granted",
        "not_granted",
        "not_granted",
        "not_granted",
        "P",
        "not_granted",
        "not_granted",
    ];
    let ended = run_probe(
        "view",
        &calls,
        &expected,
        &[],
        accepting(&["pub"], &[], false),
        project_grants,
        None,
    );
    let dep = Some("dep");
    let listed = listed(&ended);
    let needs: Vec<_> = listed
        .iter()
        .map(|(need, package, _)| (*need, *package))
        .collect();
    assert_eq!(
        needs,
        [
            // `secret`, the root, and `secret/s.txt`; `fs.project.dir('secret')`
            // and `dir('pub')`'s read refused as listed already
            (Some(FsNeed::Read), dep),
            (Some(FsNeed::Read), dep),
            (Some(FsNeed::Read), dep),
            (Some(FsNeed::OpenDir), dep),
            (Some(FsNeed::Write), dep),
            (Some(FsNeed::Temp), dep),
        ],
        "{listed:#?}"
    );
    let package = |need| NeededGrant::PackageFs {
        name: "dep".to_owned(),
        need,
    };
    assert_eq!(
        ended.refused.needed,
        [
            package(FsNeed::Read),
            package(FsNeed::OpenDir),
            package(FsNeed::Write),
            NeededGrant::Fs(FsNeed::Write),
            package(FsNeed::Temp),
            NeededGrant::Fs(FsNeed::Temp),
        ]
    );
}

/// A handle acts as the holder whose namespace made it, wherever it goes:
/// the package's root, called by the project's code, reaches only what the
/// package is accepted, and the project's `fs.project`, handed to the
/// package, reads what the project does. A package accepted `.` holds
/// `fs.project` at what both allow, and its writes only where accepted.
#[test]
fn a_handle_acts_as_its_holder_wherever_it_goes() {
    let calls = [
        "handed.read_text('secret/s.txt')",
        "fs.project.read_text('secret/s.txt')",
    ];
    let probe = probe_module(&calls);
    let main = format!(
        "{}const {{ fs: theirs }} = await import('dep/probe.js');
let kind;
try {{ await theirs.open_dir(root + '/secret'); }} catch (error) {{ kind = error.kind; }}
if (kind !== 'not_granted') throw new Error(`the package's root reached secret: ${{kind}}`);
",
        probe_main(&["S", "not_granted"])
    );
    let mut files: Vec<(&str, &str)> = TREE.to_vec();
    files.extend([
        ("main.mjs", main.as_str()),
        ("node_modules/dep/package.json", DEP_PROBE_PACKAGE),
        ("node_modules/dep/probe.js", probe.as_str()),
    ]);
    let ended = run_dep(
        "handed",
        &files,
        &[],
        Some(accepting(&["pub"], &[], false)),
        project_grants,
        None,
    );
    assert!(ended.result.is_ok(), "{:?}", ended.result);
    let refusals = listed(&ended);
    assert_eq!(refusals.len(), 2, "{refusals:#?}");
    for ((need, package, message), path) in refusals.iter().zip(["/secret/s.txt", "/secret"]) {
        assert_eq!((*need, *package), (Some(FsNeed::Read), Some("dep")));
        assert!(message.ends_with(path), "{message}");
    }
    let calls = [
        "fs.project.read_text('secret/s.txt')",
        "fs.project.write('w/x.txt', 'x')",
        "(await fs.open_dir(root + '/w')).write('x.txt', 'x')",
        "(await fs.open_dir(root + '/w')).dir('.').write('y.txt', 'y')",
        "(await fs.open_dir(root + '/w')).readonly().read_text('x.txt')",
    ];
    let expected = ["S", "not_granted", "ok", "ok", "x"];
    let ended = run_probe(
        "accepted_root",
        &calls,
        &expected,
        &[],
        accepting(&["."], &["w"], false),
        |dir| writing(dir, &["w"], false),
        None,
    );
    assert_eq!(
        listed(&ended)
            .iter()
            .map(|(need, package, _)| (*need, *package))
            .collect::<Vec<_>>(),
        [(Some(FsNeed::OpenDir), Some("dep"))]
    );
}

/// A package that can write a directory it's accepted plants a symlink
/// there leading out, `l -> ../secret/x`: every way it then reaches through
/// the link, `fs.open_dir`, `fs.real_path`, `fs.project.dir()`, a handle's
/// `dir()`, and a read beneath it, fails the same whether `secret/x` is
/// there or not, `not_granted` or `outside_root`, never `not_found`, since
/// each walk takes the accepted directory as its base and so looks up
/// nothing outside it: no existence oracle.
#[test]
fn a_planted_link_tells_a_package_nothing_of_what_it_names() {
    let calls = [
        "fs.open_dir(root + '/w/l')",
        "fs.real_path(root + '/w/l')",
        "fs.real_path(root + '/w/l/f.txt')",
        "fs.open_dir(root + '/w/l/..')",
        "fs.project.dir('w/l')",
        "(await fs.open_dir(root + '/w')).dir('l')",
        "(await fs.open_dir(root + '/w')).read_text('l/f.txt')",
        "(await fs.open_dir(root + '/w')).exists('l/f.txt').then(String)",
    ];
    let expected = [
        "not_granted",
        "not_granted",
        "not_granted",
        "not_granted",
        "not_granted",
        "outside_root",
        "outside_root",
        "outside_root",
    ];
    // `w` a root of its own, the run's flag's, and `w` a directory beneath
    // the project's root, which the run writes whole: the package's walk
    // takes the accepted directory as its base either way
    for root in ["w", "."] {
        let mut needs = Vec::new();
        for present in [true, false] {
            let name = format!(
                "oracle_{}_{}",
                if root == "." { "beneath" } else { "own" },
                if present { "present" } else { "absent" }
            );
            let planted: Vec<(&str, &str)> = if present {
                vec![("secret/x/f.txt", "X")]
            } else {
                Vec::new()
            };
            let probe = probe_module(&calls);
            let main = probe_main(&expected);
            let mut files: Vec<(&str, &str)> = TREE.to_vec();
            files.extend(planted);
            files.extend([
                ("main.mjs", main.as_str()),
                ("node_modules/dep/package.json", DEP_PROBE_PACKAGE),
                ("node_modules/dep/probe.js", probe.as_str()),
            ]);
            let ended = run_dep(
                &name,
                &files,
                &[("w/l", "../secret/x")],
                Some(accepting(&["w"], &["w"], false)),
                |dir| writing(dir, &[root], false),
                None,
            );
            assert!(ended.result.is_ok(), "{name}: {:?}", ended.result);
            needs.push(
                listed(&ended)
                    .into_iter()
                    .map(|(need, package, message)| {
                        let path = message.rsplit_once("/w/").map(|(_, path)| path.to_owned());
                        (need, package.map(ToOwned::to_owned), path)
                    })
                    .collect::<Vec<_>>(),
            );
        }
        assert_eq!(needs[0], needs[1], "the refusals differ by what's there");
        assert!(
            needs[0]
                .iter()
                .all(|(need, package, _)| *need == Some(FsNeed::LinkTarget)
                    && package.as_deref() == Some("dep")),
            "{:#?}",
            needs[0]
        );
    }
}

/// A rename's gain is checked in the view of the handle's holder alone: the
/// project renames into a directory a package is accepted a read of, from
/// one it isn't, as its own view allows, though the package's would refuse
/// it.
#[test]
fn a_package_s_view_refuses_none_of_the_project_s_renames() {
    let main = "import { fs } from '@fuzdev/gro/fs.ts';
import { probe } from 'dep/probe.js';
await probe(fs.project.path, fs.project);
await fs.project.rename('secret/s.txt', 'static/s.txt');
if (await fs.project.read_text('static/s.txt') !== 'S') throw new Error('not moved');
";
    let probe = probe_module(&["fs.open_dir(root + '/static')"]);
    let mut files: Vec<(&str, &str)> = TREE.to_vec();
    files.extend([
        ("static/.keep", ""),
        ("main.mjs", main),
        ("node_modules/dep/package.json", DEP_PROBE_PACKAGE),
        ("node_modules/dep/probe.js", probe.as_str()),
    ]);
    let ended = run_dep(
        "project_rename",
        &files,
        &[],
        Some(accepting(&["static"], &[], false)),
        |dir| {
            let mut grants = writing(dir, &["."], false);
            let static_dir = dir.join("static");
            let real = std::fs::canonicalize(&static_dir).unwrap();
            let id = FileId::of(&std::fs::metadata(&real).unwrap());
            if let Some(fs) = grants.fs.as_mut() {
                fs.read.insert(static_dir, GrantedDir { real, id });
            }
            grants
        },
        None,
    );
    assert!(ended.result.is_ok(), "{:?}", ended.result);
    assert!(ended.refused.is_empty(), "{:?}", ended.refused);
}

/// A package's accepted directory is matched by its real path alone: one a
/// symlink in the project stands at reaches nothing for the package, though
/// the run grants the link's target by the link's path and the project
/// reaches it so.
#[test]
fn a_package_s_directory_through_a_symlink_reaches_nothing() {
    let calls = ["fs.open_dir(root + '/alias')", "fs.open_dir(root + '/w')"];
    let expected = ["not_granted", "ok"];
    let main_extra = "const own = await fs.open_dir(root + '/alias');
if (await own.read_text('.keep') !== '') throw new Error('the project reached no alias');
";
    let probe = probe_module(&calls);
    let main = format!("{}{main_extra}", probe_main(&expected));
    let mut files: Vec<(&str, &str)> = TREE.to_vec();
    files.extend([
        ("main.mjs", main.as_str()),
        ("node_modules/dep/package.json", DEP_PROBE_PACKAGE),
        ("node_modules/dep/probe.js", probe.as_str()),
    ]);
    let ended = run_dep(
        "alias",
        &files,
        &[("alias", "w")],
        Some(accepting(&["alias", "w"], &["alias"], false)),
        |dir| writing(dir, &["alias"], false),
        None,
    );
    assert!(ended.result.is_ok(), "{:?}", ended.result);
    assert_eq!(
        listed(&ended)
            .iter()
            .map(|(need, package, _)| (*need, *package))
            .collect::<Vec<_>>(),
        [(Some(FsNeed::LinkTarget), Some("dep"))]
    );
}

/// A package makes a temporary directory where its entry accepts `temp`
/// and the run grants it, both: its handle reads and writes, the directory
/// joins the package's view and the project's, and either missing refuses
/// it, naming the half that's missing, or both.
#[test]
fn a_package_s_temporary_directory_needs_its_entry_and_the_run() {
    let temp = TestDir::on_disk("instances_temp_root");
    let calls = [
        "(async () => { const t = await fs.temp_dir(); await t.write('a.txt', 'A'); globalThis.made = t.path; return t.read_text('a.txt'); })()",
        "(await fs.open_dir(globalThis.made)).read_text('a.txt')",
    ];
    let probe = probe_module(&calls);
    let main = format!(
        "{}if (await (await fs.open_dir(globalThis.made)).read_text('a.txt') !== 'A') throw new Error('the project reached no temporary directory');
",
        probe_main(&["A", "A"])
    );
    let mut files: Vec<(&str, &str)> = TREE.to_vec();
    files.extend([
        ("main.mjs", main.as_str()),
        ("node_modules/dep/package.json", DEP_PROBE_PACKAGE),
        ("node_modules/dep/probe.js", probe.as_str()),
    ]);
    let ended = run_dep(
        "temp_both",
        &files,
        &[],
        Some(accepting(&[], &[], true)),
        |dir| writing(dir, &[], true),
        Some(temp.path()),
    );
    assert!(ended.result.is_ok(), "{:?}", ended.result);
    assert!(ended.refused.is_empty(), "{:?}", ended.refused);
    for (name, entry, run, needed) in [
        (
            "temp_no_entry",
            false,
            true,
            vec![NeededGrant::PackageFs {
                name: "dep".to_owned(),
                need: FsNeed::Temp,
            }],
        ),
        (
            "temp_no_run",
            true,
            false,
            vec![NeededGrant::Fs(FsNeed::Temp)],
        ),
        (
            "temp_neither",
            false,
            false,
            vec![
                NeededGrant::PackageFs {
                    name: "dep".to_owned(),
                    need: FsNeed::Temp,
                },
                NeededGrant::Fs(FsNeed::Temp),
            ],
        ),
    ] {
        let ended = run_probe(
            name,
            &["fs.temp_dir()"],
            &["not_granted"],
            &[],
            accepting(&[], &[], entry),
            |dir| writing(dir, &[], run),
            Some(temp.path()),
        );
        assert_eq!(ended.refused.needed, needed, "{name}");
    }
}

/// A write the package's entry accepts where the run grants none is refused
/// naming the run's half alone, and one neither accepts naming both: the
/// file never widens the run.
#[test]
fn a_write_the_run_doesn_t_grant_names_the_run_s_half() {
    let calls = [
        "(await fs.open_dir(root + '/w')).write('x.txt', 'x')",
        "(await fs.open_dir(root + '/pub')).write('x.txt', 'x')",
    ];
    let ended = run_probe(
        "run_half",
        &calls,
        &["not_granted", "not_granted"],
        &[],
        accepting(&["w", "pub"], &["w"], false),
        project_grants,
        None,
    );
    assert_eq!(
        ended.refused.needed,
        [
            NeededGrant::Fs(FsNeed::Write),
            NeededGrant::PackageFs {
                name: "dep".to_owned(),
                need: FsNeed::Write,
            },
        ]
    );
}

/// A path outside the project's root is refused a package naming neither
/// half: no entry names it and no flag lets it through for the package;
/// the root itself, which an entry of `.` names, names the entry's.
#[test]
fn a_path_outside_the_project_names_no_half() {
    let calls = ["fs.open_dir('/')", "fs.real_path(root + 'x/p.txt')"];
    let ended = run_probe(
        "outside_project",
        &calls,
        &["not_granted", "not_granted"],
        &[],
        accepting(&["pub"], &[], false),
        project_grants,
        None,
    );
    assert!(
        ended.refused.needed.is_empty(),
        "{:?}",
        ended.refused.needed
    );
    let ended = run_probe(
        "outside_project_root",
        &["fs.open_dir(root)"],
        &["not_granted"],
        &[],
        accepting(&["pub"], &[], false),
        project_grants,
        None,
    );
    assert_eq!(
        ended.refused.needed,
        [NeededGrant::PackageFs {
            name: "dep".to_owned(),
            need: FsNeed::Read,
        }]
    );
}

/// Two packages accepted `fs` each hold their own instance and view, by
/// their place in the policy file, never the other's: each reads what it's
/// accepted and is refused what the other is, its temporary directory is
/// in its own view and the project's alone, and each refusal names the
/// package refused.
#[test]
fn two_packages_hold_their_own_instances_and_views() {
    let probe = |name: &str| {
        format!(
            "import {{ fs }} from '@fuzdev/gro/fs.ts';
const outcome = async (call) => {{
\ttry {{ const value = await call(); return typeof value === 'string' ? value : 'ok'; }}
\tcatch (error) {{ return error?.kind ?? String(error); }}
}};
export const probe = async (root, made) => [
\tawait outcome(async () => (await fs.open_dir(root + '/pub')).read_text('p.txt')),
\tawait outcome(async () => (await fs.open_dir(root + '/secret')).read_text('s.txt')),
\tawait outcome(async () => {{ const t = await fs.temp_dir(); await t.write('a.txt', 'A'); globalThis.{name} = t.path; return 'made'; }}),
\tawait outcome(async () => made ? (await fs.open_dir(made)).read_text('a.txt') : 'none'),
];
"
        )
    };
    let (dep, two) = (probe("dep_temp"), probe("two_temp"));
    let main = "import { fs } from '@fuzdev/gro/fs.ts';
import { probe as dep } from 'dep/probe.js';
import { probe as two } from 'two/probe.js';
const root = fs.project.path;
const got = [await two(root, null), await dep(root, globalThis.two_temp)];
const expected = [['not_granted', 'S', 'made', 'none'], ['P', 'not_granted', 'not_granted', 'not_granted']];
if (JSON.stringify(got) !== JSON.stringify(expected)) throw new Error(`got ${JSON.stringify(got)}`);
if (await (await fs.open_dir(globalThis.two_temp)).read_text('a.txt') !== 'A') throw new Error('the project reached no temporary directory');
";
    let temp = TestDir::on_disk("instances_two_temp_root");
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let test_dir = TestDir::on_disk("instances_two_packages");
    let package = |name: &str| {
        format!(
            r#"{{"name": "{name}", "type": "module", "exports": {{"./probe.js": "./probe.js"}}}}"#
        )
    };
    let (dep_package, two_package) = (package("dep"), package("two"));
    let files: Vec<(&str, &str)> = [
        ("package.json", r#"{"name": "fixture", "type": "module"}"#),
        ("main.mjs", main),
        ("node_modules/dep/package.json", dep_package.as_str()),
        ("node_modules/dep/probe.js", dep.as_str()),
        ("node_modules/two/package.json", two_package.as_str()),
        ("node_modules/two/probe.js", two.as_str()),
    ]
    .into_iter()
    .chain(TREE)
    .collect();
    for (file, content) in files {
        let path = test_dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let dir = std::fs::canonicalize(test_dir.path()).unwrap();
    let accepted = |name: &str, fs: PackageFsGrant| AcceptedPackage {
        name: name.to_owned(),
        installed: Installed::At(dir.join("node_modules").join(name)),
        accepted: AcceptedGrants {
            fs: Some(fs),
            ..AcceptedGrants::default()
        },
    };
    let options = RuntimeOptions {
        authority: Authority::Confined {
            project: writing(&dir, &[], true),
            // `two` first, so `dep`, whose refusals the run lists, isn't the
            // first package
            packages: vec![
                accepted("two", accepting(&["secret"], &[], true)),
                accepted("dep", accepting(&["pub"], &[], false)),
            ],
        },
        exit_step: Some(never_exits),
        temp_dir: Some(temp.path().to_path_buf()),
        ..crate::test_support::source_options()
    };
    let entry = dir.join("main.mjs");
    let ended = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || run_recorded(engine, &options, &entry, &dir, Recording::Off).0)
        .unwrap()
        .join()
        .unwrap();
    assert!(ended.result.is_ok(), "{:?}", ended.result);
    let listed = listed(&ended);
    assert_eq!(
        listed
            .iter()
            .map(|(need, package, _)| (*need, *package))
            .collect::<Vec<_>>(),
        [
            (Some(FsNeed::Read), Some("two")),
            (Some(FsNeed::Read), Some("dep")),
            (Some(FsNeed::Temp), Some("dep")),
            (Some(FsNeed::Read), Some("dep")),
        ],
        "{listed:#?}"
    );
    assert!(
        ended.refused.needed.contains(&NeededGrant::PackageFs {
            name: "dep".to_owned(),
            need: FsNeed::Temp,
        }),
        "{:?}",
        ended.refused.needed
    );
}
