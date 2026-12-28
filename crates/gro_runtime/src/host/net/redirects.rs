//! What a redirect asks for next, decided with no I/O.
//!
//! [`Hop`] is one request of a fetch: the first, then the one each redirect
//! makes of the last. A hop is made only once its URL is http or https, its
//! host is held, and its port isn't one Fetch blocks, so whoever sends one
//! sends to nothing ungranted, and a `Location` is never followed before it's
//! checked. The address its host resolves to is checked apart, as it's
//! connected to ([`addresses`](super::addresses)).
//!
//! Headers are known by name alone. A hop's names are always among the last
//! one's, so a credential dropped as the origin changed stays dropped, even
//! when a later hop comes back to the first origin.
//!
//! The rules are the Node module's (`src/lib/net.ts`), in its order, so the
//! refusal a caller sees is the one it would, and the Fetch standard's
//! HTTP-redirect fetch where that module leaves them to it. They have none
//! for a `mode` of `same-origin`, which gro's `Request` refuses. A `Location`
//! with no fragment takes the last URL's, as Fetch has it.

use std::fmt;

use url::Url;

use super::addresses::AddressRefusal;
use super::hosts::{Endpoint, Hosts};
use super::refusal::{NamedBy, NetRefusal};

/// How many redirects one fetch follows.
pub const MAX_REDIRECTS: u32 = 20;

/// What `https:` redirecting to `http:` does.
const DOWNGRADE: Downgrade = Downgrade::Follow;

/// Removed as a hop changes origin.
const CROSS_ORIGIN_HEADERS: &[&str] = &["authorization", "cookie", "proxy-authorization"];

/// Removed as a hop loses its body.
const BODY_HEADERS: &[&str] = &[
    "content-encoding",
    "content-language",
    "content-location",
    "content-type",
];

/// What a hop asks for: all of a request but its headers' values and its
/// body's bytes.
#[derive(Clone)]
pub struct RequestHead {
    /// The method, as `Request` normalizes it: `POST`, never `post`.
    pub method: String,
    pub url: Url,
    pub header_names: Vec<String>,
    pub body: Body,
    pub redirect: RedirectMode,
}

impl fmt::Debug for RequestHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            method,
            url,
            header_names,
            body,
            redirect,
        } = self;
        f.debug_struct("RequestHead")
            .field("method", method)
            // the scheme, the host, and the port, and nothing else of it
            .field("url", &url.origin().ascii_serialization())
            .field("header_names", header_names)
            .field("body", body)
            .field("redirect", redirect)
            .finish()
    }
}

/// What a request has for a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body {
    None,
    /// One that can be sent again: text, bytes, a blob, a form.
    Replayable,
    /// A stream, whose bytes are gone once they're sent.
    Stream,
}

/// A `Request`'s `redirect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectMode {
    /// Each redirect is followed.
    Follow,
    /// A redirect is the response, for the caller to read.
    Manual,
    /// A redirect fails the fetch.
    Error,
}

/// One request of a fetch, to a host that's held.
#[derive(Debug, Clone)]
pub struct Hop {
    head: RequestHead,
    endpoint: Endpoint,
    /// What every hop of the fetch is held to.
    hosts: Hosts,
    /// How many redirects led here.
    followed: u32,
}

impl Hop {
    /// The first request of a fetch, once `hosts` holds its URL's host.
    pub fn first(hosts: Hosts, head: RequestHead) -> Result<Self, FirstRefusal> {
        let endpoint = hosts
            .check(&head.url, NamedBy::Program)
            .map_err(FirstRefusal::NotGranted)?;
        if endpoint.has_bad_port() {
            return Err(FirstRefusal::BadPort);
        }
        Ok(Self {
            head,
            endpoint,
            hosts,
            followed: 0,
        })
    }

    /// What to send.
    pub const fn head(&self) -> &RequestHead {
        &self.head
    }

    /// Where to send it.
    pub const fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The fetch's refusal when `refused` is what this hop's host came to.
    pub fn refuse_address(&self, refused: AddressRefusal) -> NetRefusal {
        NetRefusal::Address {
            endpoint: self.endpoint.clone(),
            refused,
            named_by: if self.is_redirected() {
                NamedBy::Redirect
            } else {
                NamedBy::Program
            },
        }
    }

    /// Whether the fetch is held to the loopback a run's programs listen on.
    pub const fn is_on_loopback(&self) -> bool {
        self.hosts.is_loopback()
    }

    /// Whether a redirect led here, a response's `redirected`.
    pub const fn is_redirected(&self) -> bool {
        self.followed > 0
    }

    /// The hop a response to this one asks for, or `None` when the response
    /// is the fetch's own: it isn't a redirect, it names no `Location`, or
    /// its caller reads redirects itself.
    ///
    /// `location` is the header's bytes as `Headers` gives them, several
    /// values joined with `, `, and is read as UTF-8, a sequence that isn't as
    /// U+FFFD.
    pub fn follow(
        &self,
        status: u16,
        location: Option<&[u8]>,
    ) -> Result<Option<Self>, RedirectRefusal> {
        if !matches!(status, 301 | 302 | 303 | 307 | 308) {
            return Ok(None);
        }
        match self.head.redirect {
            RedirectMode::Follow => {}
            RedirectMode::Manual => return Ok(None),
            RedirectMode::Error => return Err(RedirectRefusal::Unexpected),
        }
        let Some(location) = location else {
            return Ok(None);
        };
        let from = &self.head.url;
        let mut url = from
            .join(&String::from_utf8_lossy(location))
            .map_err(|_| RedirectRefusal::InvalidLocation)?;
        let endpoint = self
            .hosts
            .check(&url, NamedBy::Redirect)
            .map_err(RedirectRefusal::NotGranted)?;
        if self.followed == MAX_REDIRECTS {
            return Err(RedirectRefusal::TooMany);
        }
        if !url.username().is_empty() || url.password().is_some_and(|password| !password.is_empty())
        {
            return Err(RedirectRefusal::Credentials);
        }
        check_downgrade(DOWNGRADE, from, &url)?;
        let mut head = self.head.clone();
        if head.body == Body::Stream && status != 303 {
            return Err(RedirectRefusal::StreamBody { status });
        }
        if endpoint.has_bad_port() {
            return Err(RedirectRefusal::BadPort);
        }
        let becomes_get = match status {
            301 | 302 => head.method == "POST",
            303 => !matches!(&*head.method, "GET" | "HEAD"),
            _ => false,
        };
        if becomes_get {
            "GET".clone_into(&mut head.method);
            head.body = Body::None;
            remove_headers(&mut head.header_names, BODY_HEADERS);
        }
        if url.origin() != from.origin() {
            remove_headers(&mut head.header_names, CROSS_ORIGIN_HEADERS);
        }
        if url.fragment().is_none() {
            url.set_fragment(from.fragment());
        }
        head.url = url;
        Ok(Some(Self {
            head,
            endpoint,
            hosts: self.hosts.clone(),
            followed: self.followed + 1,
        }))
    }
}

/// What a redirect from `https:` to `http:` does. The origin changes with
/// the scheme, so the credentials in the headers are dropped either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Downgrade {
    /// It's followed, since a host is held whatever the scheme.
    Follow,
    Refuse,
}

/// Refuses a redirect from `from` to `to` that `rule` does.
fn check_downgrade(rule: Downgrade, from: &Url, to: &Url) -> Result<(), RedirectRefusal> {
    if rule == Downgrade::Refuse && from.scheme() == "https" && to.scheme() == "http" {
        return Err(RedirectRefusal::Downgrade);
    }
    Ok(())
}

/// Removes each of `removed`, which are lowercase, from `names`, whatever its
/// case.
fn remove_headers(names: &mut Vec<String>, removed: &[&str]) {
    names.retain(|name| {
        !removed
            .iter()
            .any(|removed| name.eq_ignore_ascii_case(removed))
    });
}

/// Why a fetch sends nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstRefusal {
    /// The URL is at a host that isn't held, or isn't http or https.
    NotGranted(NetRefusal),
    /// The URL's port is one Fetch blocks.
    BadPort,
}

/// Why a redirect isn't followed. It holds nothing of the `Location` but,
/// where the host or the scheme is what's refused, those.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectRefusal {
    /// The caller's mode is [`RedirectMode::Error`].
    Unexpected,
    /// The `Location` isn't a URL.
    InvalidLocation,
    /// The `Location` is at a host that isn't held, or isn't http or https.
    NotGranted(NetRefusal),
    /// It's one more than [`MAX_REDIRECTS`].
    TooMany,
    /// The `Location` holds a username or a password.
    Credentials,
    /// It leaves https for http, where [`DOWNGRADE`] refuses that.
    Downgrade,
    /// The body is a stream, which `status` asks to have sent again.
    StreamBody { status: u16 },
    /// The `Location`'s port is one Fetch blocks.
    BadPort,
}

#[cfg(test)]
mod tests;
