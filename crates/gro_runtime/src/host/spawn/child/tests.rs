//! A started child's output streams, on a runtime from source holding the
//! run's table of pending settlements: what a reader's pending `next()`
//! reads once a chunk of the stream is lost.

use std::cell::RefCell;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};
use std::time::Duration;

use deno_core::{JsRuntime, PollEventLoopOptions, RuntimeOptions, v8};
use gro_sys::child::Pidfd;
use gro_sys::signal::GroupGuard;
use tokio::net::unix::pipe;

use super::super::watch::{Children, Guard, Held};
use super::{Child, Chunk, Pulled, Source, StartedChild};
use crate::host::later::{LaterState, defer};

/// How long a drained event loop may take before a test calls it hung.
const HUNG: Duration = Duration::from_secs(10);

thread_local! {
    /// What this thread's readers read, in the order they settled: each
    /// test runs its event loop on its own thread.
    static READ: RefCell<Vec<Chunk>> = const { RefCell::new(Vec::new()) };
}

/// The readers' `finish`, a model of `start`'s `finish_chunk`: none
/// once the stream is lost, and the first chunk read lost, as one that
/// couldn't be made into a value is.
#[expect(clippy::unnecessary_wraps, reason = "the shape `Finish` takes")]
fn finish<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    pulled: Pulled,
) -> Option<v8::Local<'s, v8::Value>> {
    let Pulled { chunk, source } = pulled;
    let chunk = chunk.filter(|_| !source.is_lost());
    let first = READ.with_borrow_mut(|read| {
        read.push(chunk.clone());
        read.iter().flatten().count() == 1 && chunk.is_some()
    });
    if first {
        source.lose();
    }
    Some(v8::undefined(scope).into())
}

/// Runs `test` with a started child whose stdout is a pipe the test
/// holds the other end of, on a runtime from source inside a fresh event
/// loop's runtime, then reaps the child.
fn with_child(test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime, &Arc<Child>)) {
    let event_loop = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _entered = event_loop.enter();
    let mut runtime = JsRuntime::new(RuntimeOptions::default());
    runtime.op_state().borrow_mut().put(LaterState::default());
    let mut process = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    let pid = process.id();
    let pidfd = Arc::new(Pidfd::open(pid).unwrap());
    let exit = pidfd.watch().unwrap();
    let guard = GroupGuard::reserve().unwrap().arm(pid).unwrap();
    let children = Arc::new(Children::default());
    let held = Held::track(pidfd, Some(pid), Guard::Group(guard), &children);
    let (_writer, reader) = pipe::pipe().unwrap();
    let child = Arc::new(Child::new(StartedChild {
        held,
        exit,
        stdin: None,
        outputs: [Some(reader), None],
        timeout: None,
    }));
    test(&mut runtime, &event_loop, &child);
    // the last handle gone, its `Held` kills the child's group
    drop(child);
    process.wait().unwrap();
}

/// A reader's `next()` on stdout, pending, its settlement read by
/// [`finish`].
fn next(runtime: &mut JsRuntime, child: &Arc<Child>) {
    let state = runtime.op_state();
    deno_core::scope!(scope, runtime);
    defer(&state.borrow(), scope, finish, |settler| {
        child.next(0, settler);
    })
    .unwrap();
}

/// A chunk read from stdout's pipe.
fn add(child: &Child, chunk: &[u8]) {
    child.lock().outputs[0].as_mut().unwrap().add(chunk);
}

/// Runs the event loop until nothing is pending, bounded.
fn drain(runtime: &mut JsRuntime, event_loop: &tokio::runtime::Runtime) {
    event_loop
        .block_on(async {
            tokio::time::timeout(
                HUNG,
                runtime.run_event_loop(PollEventLoopOptions::default()),
            )
            .await
        })
        .unwrap()
        .unwrap();
}

/// After a lost chunk, a chunk already handed to another pending `next()`
/// reads as done, whether it came to a reader waiting or from the buffer,
/// and so does every `next()` after, a later chunk dropped: no reader
/// reads past the gap.
#[test]
fn a_lost_chunk_ends_its_stream_with_no_gap() {
    for buffered in [false, true] {
        READ.with_borrow_mut(Vec::clear);
        with_child(|runtime, event_loop, child| {
            if buffered {
                add(child, b"a");
                add(child, b"b");
            }
            next(runtime, child);
            next(runtime, child);
            if !buffered {
                add(child, b"a");
                add(child, b"b");
            }
            drain(runtime, event_loop);
            add(child, b"c");
            {
                let state = child.lock();
                let output = state.outputs[0].as_ref().unwrap();
                assert!(
                    output.discarding && output.chunks.is_empty(),
                    "buffered: {buffered}"
                );
            }
            next(runtime, child);
            drain(runtime, event_loop);
        });
        let read = READ.with_borrow(Clone::clone);
        assert_eq!(
            read,
            [Some(b"a".to_vec()), None, None],
            "buffered: {buffered}"
        );
    }
}

/// A stream's lost flag reads the same from each of its sources once the
/// child is gone, and losing it then touches nothing else.
#[test]
fn a_stream_lost_after_its_child_is_gone_reads_lost() {
    let lost = Arc::new(AtomicBool::new(false));
    let source = |lost: &Arc<AtomicBool>| Source {
        child: Weak::new(),
        stream: 0,
        lost: Arc::clone(lost),
    };
    let (first, second) = (source(&lost), source(&lost));
    assert!(!second.is_lost());
    first.lose();
    assert!(second.is_lost());
}
