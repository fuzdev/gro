//! Tests for a package's instance of a builtin row: a namespace of its own
//! over the row's prototypes, declared as the run starts for a package the
//! policy file accepts `fs`, reached by its import and by no specifier a
//! program writes.

use std::path::Path;

use super::super::{Ended, run_recorded};
use crate::confine::Confinement;
use crate::engine::{EngineOptions, init_engine};
use crate::loader::graph::Recording;
use crate::policy::{AcceptedGrants, AcceptedPackage, Installed, PackageFsGrant};
use crate::test_support::{TestDir, never_exits, run_authority};
use crate::{Authority, Grants, RuntimeOptions, STACK_SIZE};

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
        ..RuntimeOptions::default()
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
        Some(PackageFsGrant::default()),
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
