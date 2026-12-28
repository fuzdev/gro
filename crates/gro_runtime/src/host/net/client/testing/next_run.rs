//! What the next run on a thread reaches, for a test that starts whole runs.

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use deno_core::JsRuntime;

use super::super::super::connect::{Connector, TIME_LIMITS};
use super::super::super::dial::Dialer;
use super::super::super::helper::ReadyHelper;
use super::super::super::hosts::Hosts;
use super::super::super::link::{Link, WAIT_LIMIT};
use super::super::super::tls::Tls;
use super::super::Reached;
use super::install;

thread_local! {
    static NEXT: RefCell<Option<Way>> = const { RefCell::new(None) };
}

/// What the next run on this thread reaches.
#[derive(Debug)]
pub enum Way {
    /// Every host, by connections of its own, as a run in no box does, trusting
    /// the certificate authorities in `bundle` alone.
    InProcess { bundle: PathBuf },
    /// What it's granted, by its helper.
    Helper {
        helper: ReadyHelper,
        /// Each as `Hosts::granted` takes it.
        granted: Vec<String>,
    },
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
/// Panics if a grant isn't one, or the helper's link can't be watched.
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "only a test calls it"
)]
pub fn install_next(runtime: &mut JsRuntime) {
    if let Some(way) = NEXT.take() {
        let reached = way.reached().unwrap();
        install(runtime, reached).expect("the net handle is made");
    }
}

impl Way {
    fn reached(self) -> io::Result<Reached> {
        Ok(match self {
            Self::InProcess { bundle } => {
                let hosts = Hosts::unconfined();
                Reached {
                    dialer: Arc::new(Dialer::InProcess(Connector::new(
                        hosts.clone(),
                        Tls::trusting(bundle),
                        TIME_LIMITS,
                    ))),
                    hosts,
                }
            }
            Self::Helper { helper, granted } => Reached {
                hosts: Hosts::granted(granted.iter().map(String::as_str))
                    .map_err(|_| io::ErrorKind::InvalidInput)?,
                dialer: Arc::new(Dialer::Helper(Link::new(helper, WAIT_LIMIT)?)),
            },
        })
    }
}
