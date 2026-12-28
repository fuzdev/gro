//! The members a test makes fetched responses with, and tells a body's handle
//! by. The tests are `runtime/tests/fetched.rs`, since each needs a started
//! runtime.

use super::{Fetched, FetchedBody};
use crate::host::body;
use crate::host::body::testing::{Fake, HELD};
use crate::host::native::native_members;

/// What `fetched` is passed, as JSON.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    status: u16,
    reason: String,
    headers: Vec<(String, String)>,
    /// The body's steps ([`Fake::new`]), or none.
    body: Option<String>,
    url: String,
    redirected: bool,
}

native_members! {
    /// `fetched(given, signal)`: the response of what [`Given`] says was fetched,
    /// ended early by `signal` when it's one.
    fn fetched(state; scope, given, signal) for "@fuzdev/gro/blake3.ts" {
        let given: Given = serde_json::from_str(&given.to_rust_string_lossy(scope)).unwrap();
        let headers: Vec<(&str, &[u8])> = given
            .headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_bytes()))
            .collect();
        let fetched = Fetched {
            status: given.status,
            status_text: given.reason.as_bytes(),
            headers: &headers,
            body: given.body.map(|steps| FetchedBody {
                source: Box::new(Fake::new(&steps)),
                held: HELD,
            }),
            signal: v8::Local::<v8::Object>::try_from(signal).ok(),
            url: given.url.parse().unwrap(),
            redirected: given.redirected,
        };
        super::make(state, scope, fetched).map(|made| made.response)
    }

    /// `is_handle(value)`: whether it's a body's handle.
    fn is_handle(state; scope, value) for "@fuzdev/gro/blake3.ts" {
        Some(v8::Boolean::new(scope, body::is_body(scope, value)).into())
    }
}
