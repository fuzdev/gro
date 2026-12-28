//! The cases of `net.fetch` both runtimes run (`tests/net_fetch_cases.js`), and
//! what each is to give on this one.

use serde_json::{Map, Value};

use super::site::Site;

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

/// `text` with each of `sites`' host and port, percent-encoded or not, as the
/// name beside it.
pub fn named(text: &str, sites: [(&Site, &str); 2]) -> String {
    let mut text = text.to_owned();
    for (site, name) in sites {
        for colon in [":", "%3A", "%253A"] {
            text = text.replace(&site.host.replace(':', colon), name);
        }
    }
    text
}
