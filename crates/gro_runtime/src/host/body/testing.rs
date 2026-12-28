//! The source a test of a body reads from, and what's left of it.

use std::cell::Cell;
use std::collections::VecDeque;
use std::pin::Pin;
use std::time::Duration;

use deno_core::JsRuntime;

use super::{BodySource, FaultCause, Pulled, SourceFault};
use crate::runtime_state::testing::read_run;

/// The bytes each test body's source is made as keeping.
pub const HELD: usize = 1000;

thread_local! {
    /// How many times this thread's sources were pulled. Each test runs its
    /// event loop on its own thread, so no other test's count here.
    pub static PULLED: Cell<usize> = const { Cell::new(0) };

    /// How many of this thread's sources were dropped.
    pub static DROPPED_SOURCES: Cell<usize> = const { Cell::new(0) };
}

/// A source that takes a step a pull, then is at its end.
pub struct Fake(VecDeque<Step>);

/// What a pull of a [`Fake`] does.
enum Step {
    /// Gives a chunk.
    Chunk(Vec<u8>),
    /// Gives a chunk after a wait.
    Slow(Vec<u8>),
    /// Fails with a message.
    Fail(String),
    /// Panics.
    Panic,
    /// Never ends.
    Never,
}

impl Fake {
    /// The source `steps` spells, each a word: `+text`, `~text` after a
    /// wait, `!message`, `panic`, or `never`.
    pub fn new(steps: &str) -> Self {
        let step = |word: &str| match word.split_at(1) {
            ("+", text) => Step::Chunk(text.into()),
            ("~", text) => Step::Slow(text.into()),
            ("!", message) => Step::Fail(message.to_owned()),
            _ if word == "panic" => Step::Panic,
            _ if word == "never" => Step::Never,
            _ => panic!("no such step: {word}"),
        };
        Self(steps.split_whitespace().map(step).collect())
    }
}

impl BodySource for Fake {
    fn pull(&mut self) -> Pin<Box<dyn Future<Output = Pulled> + Send + '_>> {
        Box::pin(async {
            PULLED.set(PULLED.get() + 1);
            match self.0.pop_front() {
                None => Ok(None),
                Some(Step::Chunk(chunk)) => Ok(Some(chunk)),
                Some(Step::Slow(chunk)) => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    Ok(Some(chunk))
                }
                Some(Step::Fail(message)) => Err(SourceFault {
                    message,
                    cause: FaultCause::None,
                }),
                Some(Step::Panic) => panic!("the source panicked, as the test means it to"),
                Some(Step::Never) => std::future::pending().await,
            }
        })
    }

    fn held(&self) -> usize {
        HELD
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        DROPPED_SOURCES.set(DROPPED_SOURCES.get() + 1);
    }
}

/// How many sources were pulled and dropped so far.
pub fn counts() -> (usize, usize) {
    (PULLED.get(), DROPPED_SOURCES.get())
}

/// How many bodies the run's table holds.
pub fn bodies(runtime: &mut JsRuntime) -> usize {
    read_run(runtime, |run| {
        run.bodies.table().map_or(0, |table| table.len())
    })
}
