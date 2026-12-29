//! How the next run on a thread reaches its grant of `net`, for a test that starts
//! whole runs.

use std::cell::RefCell;
use std::sync::Arc;

use deno_core::JsRuntime;

use super::super::super::dial::Dialer;
use super::super::super::helper::ReadyHelper;
use super::super::super::link::{Link, WAIT_LIMIT};
use super::{define, install};

thread_local! {
    static NEXT: RefCell<Option<Way>> = const { RefCell::new(None) };
}

/// How the next run on this thread reaches the hosts it's granted.
#[derive(Debug)]
pub enum Way {
    /// By its own process, as a run in no box does.
    InProcess,
    /// By its helper.
    Helper(ReadyHelper),
}

/// Has the next run on this thread start with a `net` that goes `way`.
pub fn give_next_run(way: Way) {
    NEXT.set(Some(way));
}

/// Gives `runtime`, started and with none of its program run, what
/// [`give_next_run`] was given, if anything. Called in the event loop's runtime.
///
/// # Panics
///
/// Panics if the run isn't granted `net` or can't go that way, or the helper's link
/// can't be watched.
#[expect(clippy::expect_used, reason = "only a test calls it")]
pub fn install_next(runtime: &mut JsRuntime) {
    if let Some(way) = NEXT.take() {
        way.install(runtime).expect("the net handle is made");
    }
}

impl Way {
    fn install(self, runtime: &mut JsRuntime) -> Option<()> {
        match self {
            Self::InProcess => define(runtime),
            Self::Helper(helper) => {
                let link = Link::new(helper, WAIT_LIMIT).ok()?;
                install(runtime, Arc::new(Dialer::Helper(link)))
            }
        }
    }
}
