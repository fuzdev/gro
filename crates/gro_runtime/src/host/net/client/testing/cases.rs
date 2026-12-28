//! The cases of `net.fetch` both runtimes run (`tests/net_fetch_cases.js`), and
//! what each is to give on this one.

use std::io;

use serde_json::{Map, Value};

use super::site::Site;
use super::tls_server::Serving;

/// The cases, an expression of an object of functions by name.
pub const SOURCE: &str = include_str!("../../../../../tests/net_fetch_cases.js");

const EXPECTED: &str = include_str!("../../../../../tests/net_fetch_expected.json");
const DIFFERENCES: &str = include_str!("../../../../../tests/net_fetch_differences.json");

/// What each case gives, by name: what the Node module gave, changed where this
/// runtime differs on purpose.
///
/// # Panics
///
/// Panics if a difference names no place, or is none.
#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "only a test calls it, on files of its own"
)]
pub fn expected() -> Map<String, Value> {
    let mut expected: Map<String, Value> = serde_json::from_str(EXPECTED).unwrap();
    let differences: Map<String, Value> = serde_json::from_str(DIFFERENCES).unwrap();
    for (case, differences) in &differences {
        for difference in differences.as_array().unwrap() {
            let at = difference["at"].as_str().unwrap();
            let place = expected[case].pointer_mut(at);
            let place = place.unwrap_or_else(|| panic!("{case} has no {at}"));
            assert_ne!(*place, difference["got"], "{case}{at} doesn't differ");
            *place = difference["got"].clone();
        }
    }
    expected
}

/// The servers a case is given, `a` and `b` of the scheme it's run by, and `c`
/// of the other.
#[derive(Debug)]
pub struct Sites {
    a: Site,
    b: Site,
    c: Site,
}

impl Sites {
    /// Starts them, `a` and `b` by `https:` where `is_tls`.
    ///
    /// # Errors
    ///
    /// Returns why one couldn't listen.
    pub fn start(is_tls: bool) -> io::Result<Self> {
        let start = |is_tls| {
            if is_tls {
                Site::start_tls(Serving::default())
            } else {
                Site::start()
            }
        };
        Ok(Self {
            a: start(is_tls)?,
            b: start(is_tls)?,
            c: start(!is_tls)?,
        })
    }

    /// What a case is called with, less its `net`: `a`, `b`, and `c`, as members.
    pub fn members(&self) -> String {
        let Self { a, b, c } = self;
        format!("a: '{}', b: '{}', c: '{}'", a.origin, b.origin, c.origin)
    }

    /// Each one's `host:port`.
    #[cfg(feature = "testing")]
    pub fn hosts(&self) -> [&str; 3] {
        [&self.a, &self.b, &self.c].map(|site| &*site.host)
    }

    /// `text` with each one's host and port, percent-encoded or not, as its name,
    /// and where the case was run by `https:`, every such URL as one by `http:`.
    pub fn named(&self, text: &str) -> String {
        let is_tls = self.a.origin.starts_with("https");
        let mut text = text.to_owned();
        for (colon, slash) in [(":", "/"), ("%3A", "%2F"), ("%253A", "%252F")] {
            for (site, name) in [(&self.a, "A"), (&self.b, "B"), (&self.c, "C")] {
                text = text.replace(&site.host.replace(':', colon), name);
            }
            if is_tls {
                let after = format!("{colon}{slash}{slash}");
                text = text.replace(&format!("https{after}"), &format!("http{after}"));
            }
        }
        text
    }
}
