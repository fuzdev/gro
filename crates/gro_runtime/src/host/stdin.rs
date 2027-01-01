//! The stdin host module: the process's standard input, read once, a chunk at
//! a time as a program asks.
//!
//! Each `next()` is one `read` of up to [`CHUNK_BYTES`], begun only when it's
//! asked for, and nothing is read ahead, so what a program leaves unread is
//! there for a child that inherits stdin. The calls are taken in order, as the
//! Node module's async generator takes them: a `next()` or a `return()` made
//! while one is pending waits for it, so a `return()` cuts no read short.
//!
//! **The read is on a thread of its own**, which the first `next()` starts, so a
//! read that waits holds neither the event loop nor the process. What ends the
//! run ends the thread wherever it is, an `exit`, an uncaught error, or a
//! signal, and nothing joins it. Tokio's pool for blocking work is no place for
//! it: the event loop's runtime waits for that pool's threads as it's dropped,
//! which a pipe nobody writes would hold forever. Nor is its reactor: it can't
//! watch a file, and a read another process wins after the reactor called it
//! ready would stop the event loop, since a descriptor others share can't be
//! made non-blocking for the run alone. On a thread, the kernel's job control is
//! a plain program's too, where a run in the background that reads the terminal
//! is stopped.
//!
//! A descriptor something else made non-blocking answers `EAGAIN`, and the
//! thread waits in `poll` and reads again; a read a signal interrupted is read
//! again at once.
//!
//! A pending call is a `later` settlement (`later.rs`), which the event loop
//! waits for, as Node's does for a `next()` nobody awaits. The thread holds no V8
//! value. Once the input has ended, a read failed, or a `return()` was taken,
//! every later call is done, and reads nothing.
//!
//! The handle is a frozen object of its own kind, [`STDIN`], holding
//! `is_terminal`, read once when the run first imports the module, as the output
//! streams' is.

use std::cell::{Cell, RefCell};
use std::io::{self, IsTerminal as _};
use std::os::fd::{AsFd as _, BorrowedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use super::error_class::DeclaredFamily;
use super::handle::{self, STDIN, STDIN_ITERATOR};
use super::later::{self, Deferred, Settler};
use super::stdio::throw_io_error;
use super::{chunk_result, native, throw_error, throw_type_error};
use crate::runtime_state::{RunState, state_of};

/// The most bytes one `next()` reads: what a pipe holds unless it's resized, and
/// what Node's read takes.
const CHUNK_BYTES: usize = 64 * 1024;

/// The reading thread's stack, which holds no chunk.
const READER_STACK: usize = 64 * 1024;

/// What a method throws called on anything but its handle.
const NOT_A_HANDLE: &str = "stdin's methods are called on its handle, not another object";

/// What a second iteration throws, the Node module's message.
const ONE_READER: &str = "stdin has one reader, once";

/// What an iteration throws in a run that made no namespace of the module's,
/// which no handle the host made meets.
const NO_PROTOTYPE: &str = "stdin's iterator has no prototype in this run";

/// What the error of a failed read is about, as `StdioError`'s target names it.
const TARGET: &str = "stdin";

/// The run's stdin, touched only on the isolate's thread.
#[derive(Debug, Default)]
pub struct StdinState {
    /// Whether its one reader was taken.
    claimed: Cell<bool>,
    /// Whether nothing more is read, which the thread sets and reads too.
    ended: Arc<AtomicBool>,
    /// Whether a chunk couldn't be made into its reader's value, so every chunk
    /// after it reads as done, one the thread has read already included.
    lost: Cell<bool>,
    /// What the thread is asked through, once it's started.
    reader: RefCell<Option<Sender<Asked>>>,
}

/// A call the thread answers.
enum Asked {
    /// `next()`.
    Next(Settler<Answer>),
    /// `return()`.
    Return(Settler<Answer>),
}

/// What a call settles with.
enum Answer {
    /// A chunk.
    Chunk(Vec<u8>),
    /// The end.
    Done,
    /// A read that failed, with the family its member declared.
    Failed(io::Error, DeclaredFamily),
}

impl StdinState {
    /// Hands `asked` to the thread, started now if it wasn't.
    ///
    /// # Errors
    ///
    /// Returns `asked` with why the thread didn't start.
    fn ask(&self, asked: Asked, errors: DeclaredFamily) -> Result<(), (Asked, io::Error)> {
        let mut reader = self.reader.borrow_mut();
        let sender = if let Some(sender) = &*reader {
            sender
        } else {
            let (sender, calls) = channel();
            let ended = Arc::clone(&self.ended);
            let started = std::thread::Builder::new()
                .name("stdin".to_owned())
                .stack_size(READER_STACK)
                .spawn(move || answer_calls(io::stdin().as_fd(), &calls, &ended, errors));
            if let Err(error) = started {
                return Err((asked, error));
            }
            reader.insert(sender)
        };
        // the thread takes calls for as long as this end is held
        let _ = sender.send(asked);
        Ok(())
    }
}

/// The thread's work: each of `calls` in turn, `next()` by a read of `fd` unless
/// `ended`.
fn answer_calls(
    fd: BorrowedFd<'_>,
    calls: &Receiver<Asked>,
    ended: &AtomicBool,
    errors: DeclaredFamily,
) {
    let mut buffer = Vec::new();
    for asked in calls {
        match asked {
            Asked::Next(settler) => {
                if ended.load(Ordering::Relaxed) {
                    settler.settle(Answer::Done);
                    continue;
                }
                buffer.resize(CHUNK_BYTES, 0);
                let answer = match read_chunk(fd, &mut buffer) {
                    Ok([]) => Answer::Done,
                    Ok(chunk) => Answer::Chunk(chunk.to_vec()),
                    Err(error) => Answer::Failed(error, errors),
                };
                if !matches!(answer, Answer::Chunk(_)) {
                    ended.store(true, Ordering::Relaxed);
                }
                settler.settle(answer);
            }
            Asked::Return(settler) => {
                ended.store(true, Ordering::Relaxed);
                settler.settle(Answer::Done);
            }
        }
    }
}

/// What one read of `fd` gives, in `buffer`, empty at the end, waited for.
fn read_chunk<'b>(fd: BorrowedFd<'_>, buffer: &'b mut [u8]) -> io::Result<&'b [u8]> {
    loop {
        match gro_sys::read_unbuffered(fd, buffer) {
            Ok(length) => return Ok(buffer.get(..length).unwrap_or_default()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                match gro_sys::wait_readable(fd) {
                    Err(error) if error.kind() != io::ErrorKind::Interrupted => return Err(error),
                    _ => {}
                }
            }
            Err(error) => return Err(error),
        }
    }
}

/// The handle of stdin, of `prototype`, whether it's a terminal asked of the OS
/// now.
pub fn input<'s>(
    scope: &v8::PinScope<'s, '_>,
    prototype: v8::Local<'s, v8::Object>,
) -> Option<v8::Local<'s, v8::Value>> {
    let is_terminal = v8::Boolean::new(scope, io::stdin().is_terminal());
    let held = v8::undefined(scope).into();
    handle::make(scope, &STDIN, prototype, held, &[is_terminal.into()]).map(Into::into)
}

/// `stdin[Symbol.asyncIterator]()` called on `receiver`: its one reader's
/// iterator, or a `TypeError` for a second call.
pub fn iterate<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, v8::Value>> {
    if handle::read(scope, &STDIN, receiver).is_none() {
        throw_type_error(scope, NOT_A_HANDLE);
        return None;
    }
    if state.stdin.claimed.replace(true) {
        throw_type_error(scope, ONE_READER);
        return None;
    }
    let Some(prototype) = native::prototype(state, scope, &STDIN_ITERATOR) else {
        throw_error(scope, NO_PROTOTYPE);
        return None;
    };
    let held = v8::undefined(scope).into();
    handle::make(scope, &STDIN_ITERATOR, prototype, held, &[]).map(Into::into)
}

/// The iterator's `next()` called on `receiver`: `{ done: false, value }` with
/// the next chunk, `{ done: true, value: undefined }` at the end, or a
/// `StdioError` `io_error` from `errors` for a read that failed.
pub fn next<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<Deferred<'s>> {
    if handle::read(scope, &STDIN_ITERATOR, receiver).is_none() {
        throw_type_error(scope, NOT_A_HANDLE);
        return None;
    }
    later::defer(state, scope, finish, |settler| {
        if state.stdin.reader.borrow().is_none() && state.stdin.ended.load(Ordering::Relaxed) {
            settler.settle(Answer::Done);
            return;
        }
        let unstarted = state.stdin.ask(Asked::Next(settler), errors);
        if let Err((Asked::Next(settler) | Asked::Return(settler), error)) = unstarted {
            state.stdin.ended.store(true, Ordering::Relaxed);
            settler.settle(Answer::Failed(error, errors));
        }
    })
}

/// The iterator's `return()` called on `receiver`: nothing more read, and
/// `{ done: true, value: undefined }` once the calls before it have settled.
pub fn iterator_return<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
) -> Option<Deferred<'s>> {
    if handle::read(scope, &STDIN_ITERATOR, receiver).is_none() {
        throw_type_error(scope, NOT_A_HANDLE);
        return None;
    }
    later::defer(state, scope, finish, |settler| {
        if let Some(reader) = &*state.stdin.reader.borrow() {
            let _ = reader.send(Asked::Return(settler));
        } else {
            state.stdin.ended.store(true, Ordering::Relaxed);
            settler.settle(Answer::Done);
        }
    })
}

/// A call's value: its iterator result, or its failure thrown. A chunk whose
/// buffer can't be allocated is a `RangeError`, and ends the input for its
/// reader, so no later chunk reads as if that one never came.
fn finish<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    answer: Answer,
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    let chunk = match answer {
        Answer::Chunk(chunk) => (!state.stdin.lost.get()).then_some(chunk),
        Answer::Done => None,
        Answer::Failed(error, errors) => {
            throw_io_error(state, scope, TARGET, &error, errors);
            return None;
        }
    };
    let result = chunk_result(scope, chunk);
    if result.is_none() {
        state.stdin.lost.set(true);
        state.stdin.ended.store(true, Ordering::Relaxed);
    }
    result
}
