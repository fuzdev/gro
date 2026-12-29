//! How long a server may say nothing.
//!
//! A [`Clock`] runs only while the server is what's waited for. It counts a wait
//! by a few steps, one after another, each from when the one before it was seen to
//! end, so each time the process is stopped (`^Z`), which can stop the server too,
//! is no more than a step of a wait, however long. It has one timer, made at the
//! first wait and moved only where it goes off, so what comes in time costs no timer
//! of its own.

#[cfg(test)]
mod tests;

use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::time::{Instant, Sleep, sleep_until};

/// How long a server may say nothing, each once the connection is there.
#[derive(Debug, Clone, Copy)]
pub struct WaitLimits {
    /// Until the end of the response's headers: from the request's start, each
    /// write of it the connection takes, its end, and each interim response. A
    /// wait for the request's own source isn't counted.
    pub headers: Duration,
    /// Between two pieces of the response's body, its framing none of it, while
    /// there's room for more: from when it's next wanted, and from each write of
    /// what is left of the request that the connection takes.
    pub body: Duration,
}

/// The limits a run has, which are Node's.
pub const WAIT_LIMITS: WaitLimits = WaitLimits {
    headers: Duration::from_secs(300),
    body: Duration::from_secs(300),
};

/// How many steps a wait's limit is.
const STEPS: u32 = 10;

/// The time of one wait after another.
#[derive(Default)]
pub struct Clock {
    /// When this wait's step began, `None` until it's found to be a wait.
    since: Option<Instant>,
    /// How many of its steps are over.
    over: u32,
    /// Goes off at the end of this step or of an earlier one.
    timer: Option<Pin<Box<Sleep>>>,
}

impl Clock {
    /// Has the next [`poll`](Self::poll) begin a wait.
    pub const fn restart(&mut self) {
        self.since = None;
        self.over = 0;
    }

    /// Waits until this wait has taken `limit`.
    pub fn poll(&mut self, limit: Duration, cx: &mut Context<'_>) -> Poll<()> {
        let step = limit / STEPS;
        let mut end = *self.since.get_or_insert_with(Instant::now) + step;
        let timer = self.timer.get_or_insert_with(|| Box::pin(sleep_until(end)));
        if timer.deadline() > end {
            timer.as_mut().reset(end);
        }
        loop {
            ready!(timer.as_mut().poll(cx));
            if timer.deadline() >= end {
                self.over += 1;
                if self.over >= STEPS {
                    return Poll::Ready(());
                }
                end = *self.since.insert(Instant::now()) + step;
            }
            timer.as_mut().reset(end);
        }
    }
}
