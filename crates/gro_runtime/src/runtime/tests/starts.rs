//! Tests of where a start reads `deno_web`'s scripts from: a start without a
//! snapshot reads them from the directory it's given and is refused with
//! none, and a start from a snapshot reads none of them from disk.

use super::*;
use crate::snapshot::WebScripts;

/// A start with neither a snapshot nor the web scripts' directory is
/// refused before it builds a runtime, saying why.
#[test]
fn a_start_with_neither_a_snapshot_nor_web_scripts_is_refused() {
    let refused = on_loader("no_web_scripts", |loader| {
        new_runtime(
            None,
            None,
            loader,
            Mode::Run,
            None,
            ConsoleOptions::default(),
            None,
        )
        .err()
    });
    assert_eq!(refused.as_deref(), Some(NO_WEB_SCRIPTS));
}

/// What a run started as `start`, given a web scripts' directory that
/// doesn't exist, makes of a URL: its `href`, or the start's error and the
/// directory.
pub(super) fn web_script_reads(start: Start) -> Value {
    let snapshot = (start == Start::Snapshot).then(child_snapshot);
    let name = format!("web_script_reads_{start:?}");
    let dir = TestDir::in_system_temp(&format!("{name}_dir"));
    let missing = dir.path().join("missing").to_str().unwrap().to_owned();
    let web_scripts = WebScripts::in_dir(&missing);
    on_loader(&name, move |loader| {
        let started = start_runtime(
            snapshot,
            Some(web_scripts),
            ConsoleOptions::default(),
            HostState::default(),
            loader,
        );
        match started {
            Ok(mut runtime) => json!({
                "href": script_json(
                    &mut runtime,
                    "JSON.stringify(new URL('b', 'https://example.com/a/').href)",
                ),
            }),
            Err(StartError::Runtime(error)) => json!({"error": error, "dir": missing}),
            Err(error) => panic!("{start:?}: {error}"),
        }
    })
}

/// A start from a snapshot reads none of the web scripts from disk, so one
/// given a directory that doesn't exist starts and runs them, where a start
/// without a snapshot fails opening the first of them, finding no file
/// (`ENOENT`), naming the directory and the file.
#[test]
fn only_a_start_without_a_snapshot_reads_the_web_scripts() {
    let from_source = probed("web_script_reads", Start::Source);
    let error = from_source["error"]
        .as_str()
        .unwrap_or_else(|| panic!("a start without a snapshot read no web script: {from_source}"));
    let dir = from_source["dir"].as_str().unwrap();
    assert_eq!(
        error,
        format!(
            "a start without a snapshot reads deno_web's scripts from {dir}, and its 00_infra.js \
             doesn't open: No such file or directory (os error 2)"
        )
    );
    assert_eq!(
        probed("web_script_reads", Start::Snapshot),
        json!({"href": "https://example.com/a/b"})
    );
}
