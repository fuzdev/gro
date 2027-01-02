//! A started child's output streams, on a runtime from source holding the
//! run's table of pending settlements: what a reader's pending `next()`
//! reads once a chunk of the stream is lost. And the order its task reads
//! what stops it in.

use std::cell::RefCell;
use std::os::unix::process::CommandExt as _;
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};
use std::task::Poll;
use std::time::Duration;

use deno_core::{JsRuntime, PollEventLoopOptions, RuntimeOptions};
use gro_sys::child::{Pidfd, PidfdWatch};
use gro_sys::signal::GroupGuard;
use tokio::net::unix::pipe;

use super::super::run_of_scopes;
use super::super::start::finish_chunk_by;
use super::super::watch::{Children, Guard, Held, Stop};
use super::{Child, ChildTask, Chunk, Pulled, Source, StartedChild};
use crate::Authority;
use crate::host::HostData;
use crate::host::abort::Abort;
use crate::host::copied::UNALLOCATED_BUFFER;
use crate::host::later::{Settler, defer};
use crate::host::{chunk_result, throw_range_error};
use crate::runtime_state::state_of;
use crate::runtime_state::testing::put_new_run;

/// How long a drained event loop may take before a test calls it hung.
const HUNG: Duration = Duration::from_secs(10);

thread_local! {
    /// The chunks this thread's readers were to make a result of, in the order
    /// they settled: each test runs its event loop on its own thread.
    static READ: RefCell<Vec<Chunk>> = const { RefCell::new(Vec::new()) };
}

/// The readers' `finish`, a `next()`'s own but for how its result is made: the
/// first chunk read can't be, as one whose buffer can't be allocated.
fn finish<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    pulled: Pulled,
) -> Option<v8::Local<'s, v8::Value>> {
    finish_chunk_by(scope, pulled, |scope, chunk| {
        let is_first = READ.with_borrow_mut(|read| {
            read.push(chunk.clone());
            chunk.is_some() && read.iter().flatten().count() == 1
        });
        if is_first {
            throw_range_error(scope, UNALLOCATED_BUFFER);
            return None;
        }
        chunk_result(scope, chunk)
    })
}

/// A process that outlives its test unless it's killed, leading a group of its
/// own, held and watched as a launch does. Called inside an event loop's runtime.
fn sleeper() -> (std::process::Child, Held, PidfdWatch) {
    let process = Command::new("sleep")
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
    (process, held, exit)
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
    put_new_run(&mut runtime, Authority::default(), HostData::default());
    let (mut process, held, exit) = sleeper();
    let (_writer, reader) = pipe::pipe().unwrap();
    let child = Arc::new(Child::new(StartedChild {
        held,
        exit,
        stdin: None,
        outputs: [Some(reader), None],
        timeout: None,
        abort: None,
    }));
    test(&mut runtime, &event_loop, &child);
    // the last handle gone, its `Held` kills the child's group
    drop(child);
    process.wait().unwrap();
}

/// A reader's `next()` on stdout, pending, its settlement read by
/// [`finish`], its rejection left to no one.
fn next(runtime: &mut JsRuntime, child: &Arc<Child>) {
    let state = state_of(runtime.v8_isolate()).unwrap();
    deno_core::scope!(scope, runtime);
    defer(state.run.as_ref().unwrap(), scope, finish, |settler| {
        child.next(0, settler);
    })
    .unwrap()
    .promise()
    .mark_as_handled();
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

/// A run released lets go of a started child whose token can still be
/// reached, and cancels the finalizer that would have.
#[test]
fn a_released_run_lets_go_of_a_child_still_named() {
    with_child(|runtime, _, child| {
        let data = HostData {
            spawn: Some(Rc::new(run_of_scopes(Vec::new()))),
            ..HostData::default()
        };
        put_new_run(runtime, Authority::default(), data);
        let state = state_of(runtime.v8_isolate()).unwrap();
        let run = state.run.as_ref().unwrap();
        let started = &run.data.spawn.as_ref().unwrap().started;
        let holders = Arc::strong_count(child);
        deno_core::scope!(scope, runtime);
        let token = v8::Object::new(scope);
        started.insert(scope, 0, token, child);
        assert_eq!(Rc::strong_count(started), 2);
        assert_eq!(Arc::strong_count(child), holders + 1);
        run.release();
        assert_eq!(Rc::strong_count(started), 1);
        assert_eq!(Arc::strong_count(child), holders);
    });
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

/// An abort and a timeout both due before one poll stop the child as aborted: the
/// abort is read first.
#[test]
fn an_abort_is_read_before_a_timeout_due_in_the_same_poll() {
    let event_loop = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _entered = event_loop.enter();
    let (mut process, held, exit) = sleeper();
    let abort = Arc::new(Abort::default());
    let child = Arc::new(Child::new(StartedChild {
        held,
        exit,
        stdin: None,
        outputs: [None, None],
        timeout: Some(Duration::from_millis(1)),
        abort: Some(Arc::clone(&abort)),
    }));
    let mut task = ChildTask::new(Arc::clone(&child), Settler::of_nothing());
    event_loop.block_on(async {
        // the timeout passes before the task is polled at all
        tokio::time::sleep(Duration::from_millis(50)).await;
        abort.abort();
        std::future::poll_fn(|cx| Poll::Ready(Pin::new(&mut task).poll(cx).is_ready())).await
    });
    {
        let state = child.lock();
        assert!(state.timeout.is_none(), "the timeout wasn't due");
        assert_eq!(state.stop, Some(Stop::Aborted));
    }
    drop((task, child));
    process.wait().unwrap();
}
