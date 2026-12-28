//! What a fetch's requests say they come from, their `Referer`: the `referrer`
//! its program gave, cut at each hop to what the referrer policy lets that
//! hop's server see (W3C Referrer Policy, as the Fetch standard calls it).
//!
//! A program that gives none sends none, since a run has no page it could be.
//! What's cut stays cut, as a dropped credential does: a hop is given what the
//! last one was, at most, though it leads back to the first origin. A URL's
//! credentials and its fragment are in none.

use std::fmt;

use url::{Host, Url};

use super::http1::Field;

/// The length past which only a referrer's origin is sent.
const MAX_LENGTH: usize = 4096;

/// How much of a referrer is sent where. A URL is trustworthy whose connection
/// is encrypted or never leaves the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferrerPolicy {
    /// `no-referrer`: none.
    NoReferrer,
    /// `no-referrer-when-downgrade`: all of it, but none of a trustworthy one
    /// to a server that isn't.
    NoReferrerWhenDowngrade,
    /// `same-origin`: all of it to its own origin, and none to another.
    SameOrigin,
    /// `origin`: its origin.
    Origin,
    /// `strict-origin`: its origin, but none of a trustworthy one to a server
    /// that isn't.
    StrictOrigin,
    /// `origin-when-cross-origin`: all of it to its own origin, and its origin
    /// to another.
    OriginWhenCrossOrigin,
    /// `strict-origin-when-cross-origin`, the default: all of it to its own
    /// origin, and to another what [`Self::StrictOrigin`] sends.
    StrictOriginWhenCrossOrigin,
    /// `unsafe-url`: all of it.
    UnsafeUrl,
}

impl ReferrerPolicy {
    /// The policy `name` is, or `None` for one that isn't any, the empty one
    /// included.
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "no-referrer" => Self::NoReferrer,
            "no-referrer-when-downgrade" => Self::NoReferrerWhenDowngrade,
            "same-origin" => Self::SameOrigin,
            "origin" => Self::Origin,
            "strict-origin" => Self::StrictOrigin,
            "origin-when-cross-origin" => Self::OriginWhenCrossOrigin,
            "strict-origin-when-cross-origin" => Self::StrictOriginWhenCrossOrigin,
            "unsafe-url" => Self::UnsafeUrl,
            _ => return None,
        })
    }
}

/// A fetch's referrer, as its next request has it.
#[derive(Clone)]
pub struct Referrer {
    /// With no credentials and no fragment, or `None` when none is to be sent.
    url: Option<Url>,
    policy: ReferrerPolicy,
}

/// The scheme, the host, and the port, and nothing else of the URL.
impl fmt::Debug for Referrer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let url = self.url.as_ref();
        f.debug_struct("Referrer")
            .field("url", &url.map(|url| url.origin().ascii_serialization()))
            .field("policy", &self.policy)
            .finish()
    }
}

impl Referrer {
    /// A `Request`'s `referrer` and `referrerPolicy`, each empty where it has
    /// none. A URL with no host and no path of its own, as `about:client` and a
    /// `data:` one are, names no place a request could come from.
    pub fn new(url: &str, policy: &str) -> Self {
        let url = Url::parse(url).ok().filter(|url| !url.cannot_be_a_base());
        Self {
            url: url.map(|mut url| {
                // fails only for a URL that can hold neither
                let _ = url.set_username("");
                let _ = url.set_password(None);
                url.set_fragment(None);
                url
            }),
            policy: ReferrerPolicy::of(policy)
                .unwrap_or(ReferrerPolicy::StrictOriginWhenCrossOrigin),
        }
    }

    /// The `Referer` of a request for `to`, which every later one is cut from.
    pub fn cut_for(&mut self, to: &Url) -> Option<&str> {
        self.url = self.url.take().and_then(|url| cut(url, self.policy, to));
        self.url.as_ref().map(Url::as_str)
    }

    /// Takes the policy a redirect with `fields` names, the last it has that's
    /// one, for the requests after it.
    pub fn redirected(&mut self, fields: &[Field]) {
        let named = fields
            .iter()
            .filter(|field| field.name.eq_ignore_ascii_case("referrer-policy"))
            .flat_map(|field| field.value.split(|byte| *byte == b','))
            .rev()
            .find_map(|name| ReferrerPolicy::of(str::from_utf8(name.trim_ascii()).ok()?));
        if let Some(policy) = named {
            self.policy = policy;
        }
    }
}

/// What `policy` lets a request for `to` say of `url`.
fn cut(url: Url, policy: ReferrerPolicy, to: &Url) -> Option<Url> {
    let is_same_origin = url.origin() == to.origin();
    let is_downgrade = is_trustworthy(&url) && !is_trustworthy(to);
    let is_whole = match policy {
        ReferrerPolicy::NoReferrer => return None,
        ReferrerPolicy::SameOrigin if !is_same_origin => return None,
        ReferrerPolicy::NoReferrerWhenDowngrade
        | ReferrerPolicy::StrictOrigin
        | ReferrerPolicy::StrictOriginWhenCrossOrigin
            if is_downgrade =>
        {
            return None;
        }
        ReferrerPolicy::Origin | ReferrerPolicy::StrictOrigin => false,
        ReferrerPolicy::OriginWhenCrossOrigin | ReferrerPolicy::StrictOriginWhenCrossOrigin => {
            is_same_origin
        }
        ReferrerPolicy::NoReferrerWhenDowngrade
        | ReferrerPolicy::SameOrigin
        | ReferrerPolicy::UnsafeUrl => true,
    };
    if is_whole && url.as_str().len() <= MAX_LENGTH {
        return Some(url);
    }
    let mut origin = url;
    origin.set_path("");
    origin.set_query(None);
    Some(origin)
}

/// Whether what's sent to `url`, or shown at it, is encrypted or stays on the
/// machine (W3C Secure Contexts' potentially trustworthy URL).
fn is_trustworthy(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "wss" | "file")
        || match url.host() {
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            Some(Host::Domain(name)) => {
                let name = name.strip_suffix('.').unwrap_or(name);
                name == "localhost" || name.ends_with(".localhost")
            }
            None => false,
        }
}

#[cfg(test)]
mod tests;
