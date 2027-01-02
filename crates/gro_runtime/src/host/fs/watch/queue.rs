//! A watch's buffer, between the task that reads the kernel's events and the
//! program's calls: what's told is kept until a `next()` takes it, and a call
//! that finds nothing waits here.

use std::collections::VecDeque;
use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};

use gro_sys::inotify::Change;

use super::super::{DeclaredFamily, FsErrorKind, join, kind_of};
use super::tree::Ended;
use crate::host::later::Settler;

/// What a program is told of, each path beneath the watched directory's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    /// An entry changed.
    Change {
        change: Change,
        path: String,
        is_directory: bool,
    },
    /// Changes beneath `path` may have been missed.
    Rescan {
        path: String,
        /// Why it isn't watched, when it isn't, so later ones may be missed too.
        unwatched: Option<Unwatched>,
    },
}

/// Why a directory isn't watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwatched {
    /// The directory, as an event's path is until it's told, then absolute.
    pub path: String,
    pub kind: FsErrorKind,
    pub cause: String,
}

impl WatchEvent {
    /// Changes beneath `path` were missed, and it's watched.
    pub const fn missed(path: String) -> Self {
        Self::Rescan {
            path,
            unwatched: None,
        }
    }

    /// The directory at `path` isn't watched, for `error`.
    pub fn unwatched(path: String, error: &io::Error) -> Self {
        Self::Rescan {
            unwatched: Some(Unwatched {
                path: path.clone(),
                kind: kind_of(error),
                cause: error.to_string(),
            }),
            path,
        }
    }

    /// Why a directory isn't watched, taken from a `rescan` that says so.
    fn into_unwatched(self) -> Option<Unwatched> {
        match self {
            Self::Rescan { unwatched, .. } => unwatched,
            Self::Change { .. } => None,
        }
    }
}

/// What a call settles with.
pub enum Answer {
    /// An event, its error of this family when it has one.
    Event(WatchEvent, DeclaredFamily),
    Done,
    /// The watch of the directory at this path ended for this.
    Failed(String, Ended, DeclaredFamily),
}

/// The buffer. The isolate's thread is the only one that touches it, but for the
/// one that closes the kernel's queue, which tells [`Queue::stopped`].
#[derive(Debug)]
pub struct Queue {
    max_pending: usize,
    /// The watched directory's path.
    path: String,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    events: VecDeque<WatchEvent>,
    /// The `next()`s waiting, each with its member's error family. There's one
    /// only while `events` is empty.
    waiters: VecDeque<(Settler<Answer>, DeclaredFamily)>,
    /// Whether the event held is the `rescan` of an overflow.
    overflowed: bool,
    ended: bool,
    /// The failure it ended with, until it's thrown.
    failure: Option<Ended>,
    /// The calls waiting for the watch's task to be gone.
    closers: Vec<Settler<Answer>>,
    /// Whether the task is gone, and the kernel's queue with it.
    stopped: bool,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner").finish_non_exhaustive()
    }
}

impl Queue {
    /// An empty one, holding up to `max_pending` events of the directory at `path`.
    pub fn new(max_pending: usize, path: String) -> Self {
        Self {
            max_pending,
            path,
            inner: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the program of `event`, in its turn.
    pub fn push(&self, event: WatchEvent) {
        let mut inner = self.lock();
        if inner.ended {
            return;
        }
        if let Some((waiter, errors)) = inner.waiters.pop_front() {
            waiter.settle(self.tell(event, errors));
            return;
        }
        let is_overflowed = inner.overflowed;
        match (inner.events.back_mut(), &event) {
            // reading a directory again once sees what each `rescan` of it would,
            // and the first reason it isn't watched is kept
            (
                Some(WatchEvent::Rescan {
                    path: held,
                    unwatched,
                }),
                WatchEvent::Rescan { path, .. },
            ) if is_overflowed || held == path => {
                if unwatched.is_none() {
                    *unwatched = event.into_unwatched();
                }
                return;
            }
            // one file's writes are one `update` for a reader that hasn't caught up
            (Some(held), event) if is_overflowed || held == event => return,
            _ => {}
        }
        if inner.events.len() >= self.max_pending {
            let unwatched = inner
                .events
                .drain(..)
                .chain([event])
                .find_map(WatchEvent::into_unwatched);
            inner.events.push_back(WatchEvent::Rescan {
                path: String::new(),
                unwatched,
            });
            inner.overflowed = true;
            return;
        }
        inner.events.push_back(event);
    }

    /// Settles `settler` with the next event, once there is one, or the end, a
    /// failure thrown as `errors`.
    pub fn next(&self, settler: Settler<Answer>, errors: DeclaredFamily) {
        let mut inner = self.lock();
        if let Some(event) = inner.events.pop_front() {
            inner.overflowed = false;
            settler.settle(self.tell(event, errors));
        } else if inner.ended {
            settler.settle(self.end_of(&mut inner, errors));
        } else {
            inner.waiters.push_back((settler, errors));
        }
    }

    /// The answer that tells of `event`, an unwatched directory by its whole path,
    /// as the handle's other errors name one.
    fn tell(&self, mut event: WatchEvent, errors: DeclaredFamily) -> Answer {
        if let WatchEvent::Rescan {
            unwatched: Some(Unwatched { path, .. }),
            ..
        } = &mut event
        {
            *path = if path.is_empty() {
                self.path.clone()
            } else {
                join(&self.path, path)
            };
        }
        Answer::Event(event, errors)
    }

    /// The answer past the last event: its failure, once, then done.
    fn end_of(&self, inner: &mut Inner, errors: DeclaredFamily) -> Answer {
        inner.failure.take().map_or(Answer::Done, |ended| {
            Answer::Failed(self.path.clone(), ended, errors)
        })
    }

    /// Ends it: with a `failure`, thrown once what's held is read, and with none,
    /// what's held dropped, a failure not yet thrown with it.
    pub fn end(&self, failure: Option<Ended>) {
        let mut inner = self.lock();
        if failure.is_none() {
            inner.events.clear();
            inner.failure = None;
        }
        if inner.ended {
            return;
        }
        inner.ended = true;
        inner.failure = failure;
        while let Some((waiter, errors)) = inner.waiters.pop_front() {
            let answer = self.end_of(&mut inner, errors);
            waiter.settle(answer);
        }
    }

    /// Settles `settler` with [`Answer::Done`] once the watch's task is gone.
    pub fn when_stopped(&self, settler: Settler<Answer>) {
        let mut inner = self.lock();
        if inner.stopped {
            settler.settle(Answer::Done);
        } else {
            inner.closers.push(settler);
        }
    }

    /// The watch's task is gone.
    pub fn stopped(&self) {
        let mut inner = self.lock();
        inner.stopped = true;
        for closer in inner.closers.drain(..) {
            closer.settle(Answer::Done);
        }
    }
}

#[cfg(test)]
mod tests;
