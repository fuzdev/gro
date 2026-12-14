//! A stop the isolate was asked for while an `import()` waits to load: the
//! module operation that acts on it asks for it again, so it stays a stop.

use std::path::Path;
use std::rc::Rc;

use deno_core::{PollEventLoopOptions, v8};

use crate::confine::Confinement;
use crate::engine::{EngineOptions, init_engine};
use crate::loader::Loader;
use crate::loader::graph::Recording;
use crate::resolver::{DiskTree, resolve_entry};
use crate::runtime::{HostState, start_runtime};
use crate::test_support::{TestDir, web_scripts};
use crate::{ConsoleOptions, STACK_SIZE};

/// An entry whose `import()` records how it settled.
const EVALUATION: &str = "globalThis.settled = 'pending';
import('./child.mjs').then(
\t() => {
\t\tglobalThis.settled = 'resolved';
\t},
\t(error) => {
\t\tglobalThis.settled = `rejected with ${error}`;
\t},
);
";

/// How the `import()` of `main` settled, run in a directory named for
/// `name` beside the module it imports, which imports nothing, when a
/// termination is asked for after `main` evaluates, before the event
/// loop's first turn, as `gro eval`'s timeout and heap cap ask for one
/// with no error stored.
fn settled_after_a_stop(name: &str, main: &str) -> String {
    init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let dir = TestDir::on_disk(name);
    std::fs::write(dir.path().join("main.mjs"), main).unwrap();
    std::fs::write(
        dir.path().join("child.mjs"),
        "export const child = 'child';\n",
    )
    .unwrap();
    let cwd = dir.path().to_owned();
    std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || {
            let (entry, roots, _) = resolve_entry(&DiskTree, Path::new("main.mjs"), &cwd).unwrap();
            let loader = Rc::new(Loader::new(&entry, roots, Recording::Off));
            let event_loop = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            event_loop.block_on(async {
                let mut runtime = start_runtime(
                    None,
                    Some(web_scripts()),
                    ConsoleOptions::default(),
                    HostState::default(),
                    loader,
                )
                .unwrap();
                let id = runtime.load_main_es_module(&entry.url).await.unwrap();
                let evaluation = runtime.mod_evaluate(id);
                runtime.v8_isolate().terminate_execution();
                // how the loop ends, an error or none, is the stop's, not
                // what the test holds
                let _ended = runtime
                    .run_event_loop(PollEventLoopOptions::default())
                    .await;
                drop(evaluation);
                runtime.v8_isolate().cancel_terminate_execution();
                let settled = runtime
                    .execute_script("<test>", "globalThis.settled")
                    .unwrap();
                deno_core::scope!(scope, runtime);
                v8::Local::new(scope, settled).to_rust_string_lossy(scope)
            })
        })
        .unwrap()
        .join()
        .unwrap()
}

/// A stop V8 acts on in the instantiation of the module an `import()`
/// loads, under a `TryCatch` at call depth zero whose drop would clear it,
/// stays a stop: the import's rejection, `null`, would reach its handler,
/// and the handler's call stops instead.
#[test]
fn a_stop_acted_on_by_an_import_s_instantiation_stays_a_stop() {
    assert_eq!(
        settled_after_a_stop("a_stop_acted_on_by_an_import_s_instantiation", EVALUATION),
        "pending"
    );
}
