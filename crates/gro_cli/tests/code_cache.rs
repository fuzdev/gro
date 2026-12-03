//! The code cache of Gro's embedded library, end to end: in a snapshot
//! build, every embedded module a run loads, through a command of Gro's or
//! `gro run`, is handed the cache the build made of it, and V8 accepts
//! each, so none is compiled from its source; in a plain build, which
//! embeds no cache, none is handed one. `gro_runtime`'s `testing` feature,
//! on in the `fgro` these tests run, reports each to stderr when the
//! variable `code_cache::testing::REPORT_ENV` is set.
//!
//! The snapshot build's cases run from `cargo xtask build --verify`. Their
//! project links the checkout's `node_modules` whole, where Gro's embedded
//! library finds its peers, so they need it installed, as `verb.rs`'s do.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;

use gro_runtime::code_cache::testing::{REPORT_ENV, REPORT_PREFIX};
use support::{Scratch, fgro_command, spawn};

/// The variables the verb reads, cleared so the harness's own don't leak in.
const VERB_VARS: [&str; 3] = ["GRO_FALLBACK", "NODE_ENV", "FAKE_NODE_RECORD"];

/// A program that imports a module of Gro's library, which imports others
/// and a peer.
const IMPORTS_GRO: &str = "import * as paths from '@fuzdev/gro/paths.ts';\n\
                           console.log(typeof paths.create_paths);\n";

/// What a run reported of the code cache: the embedded modules handed a
/// cache, those handed none, and those whose cache V8 rejected, and any
/// report line of another form.
#[derive(Debug, Default)]
struct Reported {
    handed: Vec<String>,
    none: Vec<String>,
    rejected: Vec<String>,
    unknown: Vec<String>,
}

/// The report lines in `stderr`.
fn reported(stderr: &str) -> Reported {
    let mut reported = Reported::default();
    for line in stderr.lines() {
        let Some(rest) = line.strip_prefix(REPORT_PREFIX) else {
            continue;
        };
        let (list, entry) = match rest.trim_start().split_once(' ') {
            Some(("handed", specifier)) => (&mut reported.handed, specifier),
            Some(("none", specifier)) => (&mut reported.none, specifier),
            Some(("rejected", specifier)) => (&mut reported.rejected, specifier),
            _ => (&mut reported.unknown, line),
        };
        list.push(entry.to_owned());
    }
    reported
}

/// A project with `main.ts` importing Gro's library, linking the
/// checkout's `node_modules` whole.
fn project(name: &str) -> Scratch {
    let project = Scratch::new(
        name,
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("main.ts", IMPORTS_GRO),
        ],
    );
    let node_modules: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules")
        .canonicalize()
        .unwrap();
    std::os::unix::fs::symlink(node_modules, project.0.join("node_modules")).unwrap();
    project
}

/// `fgro` with `args` in `dir`, the report on and the verb's variables
/// cleared, run to its end: its exit code and stderr, with stdout.
fn run_reporting(dir: &Path, args: &[&str]) -> (Option<i32>, String, Reported) {
    let mut command: Command = fgro_command(args);
    command.current_dir(dir).env(REPORT_ENV, "1");
    for name in VERB_VARS {
        command.env_remove(name);
    }
    let output = spawn(command, b"");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let reported = reported(&stderr);
    (output.status.code(), format!("{stdout}{stderr}"), reported)
}

/// The listing and `-v`, answered without JS, load no embedded module;
/// `--v`, a command of Gro's that runs on JS, `format --check`, and `gro run`
/// of a program importing Gro's library load some, and none of them goes
/// without its cache or has it rejected.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a snapshot build embeds the code cache"
)]
fn every_embedded_module_loaded_is_handed_its_cache_and_v8_accepts_it() {
    let project = project("code_cache_accepted");
    for (args, loads) in [
        (&[][..], false),
        (&["-v"], false),
        (&["--v"], true),
        (&["format", "--check"], true),
        (&["run", "main.ts"], true),
    ] {
        let (code, output, reported) = run_reporting(&project.0, args);
        assert_eq!(code, Some(0), "{args:?}: {output}");
        assert_eq!(loads, !reported.handed.is_empty(), "{args:?}: {output}");
        assert!(
            reported
                .handed
                .iter()
                .all(|url| url.starts_with("gro:lib/")),
            "{args:?}: {reported:?}"
        );
        assert_eq!(reported.none, Vec::<String>::new(), "{args:?}: {output}");
        assert_eq!(
            reported.rejected,
            Vec::<String>::new(),
            "{args:?}: {output}"
        );
        assert_eq!(reported.unknown, Vec::<String>::new(), "{args:?}: {output}");
    }
}

/// A plain build embeds no cache, so `gro run` hands none to the modules
/// it makes from the build tree, and nothing is rejected.
#[test]
#[cfg_attr(feature = "snapshot", ignore = "a plain build embeds no code cache")]
fn a_plain_build_hands_no_cache() {
    let project = project("code_cache_plain");
    let (code, output, reported) = run_reporting(&project.0, &["run", "main.ts"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(
        reported.none.iter().any(|url| url == "gro:lib/paths.ts"),
        "{output}"
    );
    assert_eq!(reported.handed, Vec::<String>::new(), "{output}");
    assert_eq!(reported.rejected, Vec::<String>::new(), "{output}");
    assert_eq!(reported.unknown, Vec::<String>::new(), "{output}");
}
