//! A fetch from its first request to its response, over connections a
//! [`Dialer`] makes: each request sent, and each redirect of a response
//! followed as [`Hop`] says. It reads no JS value, so it runs as a task beside
//! the program; [`client`](super::client) is the program's side.
//!
//! Each request is one connection's, made once its host is checked and dropped
//! with its response, so a fetch that's dropped at any moment, as an abort drops
//! one, leaves no connection open and no slot taken.

use std::sync::Arc;

use super::coding::{ACCEPTED, Codings};
use super::connect::{BLOCKED_PORT, ConnectError, ConnectFailure, Scheme};
use super::dial::{Connection, Dialer};
use super::http1::exchange::{
    ChunkSource, ExchangeError, LENGTH_MISMATCH, RequestBody, Response, exchange,
};
use super::http1::request;
use super::http1::waiting::WaitLimits;
use super::http1::{Field, is_blank};
use super::link::LinkError;
use super::redirects::{Body, FirstRefusal, Hop, MAX_REDIRECTS, RedirectRefusal};
use super::referrer::Referrer;
use super::refusal::NetRefusal;
use crate::error_chain::with_causes;

/// Why a `https:` URL is fetched from nowhere by a program's own `net`.
const LOOPBACK_IS_HTTP: &str = "a program's own net is http only";

/// The fields a program's request loses, each written for the request that's
/// sent. A `content-length` is lost too, once it's checked ([`take_framing`]).
const DROPPED_FIELDS: [&str; 2] = ["connection", "host"];

/// The fields that say how a connection or a body's framing goes, which this
/// client alone decides, so a program that sets one would be told nothing of its
/// having no effect: the fetch fails, as on Node.
const MANAGED_FIELDS: [&str; 4] = ["expect", "keep-alive", "transfer-encoding", "upgrade"];

/// A request made conditional by its program, which has a cache of its own, so
/// that every other cache on the way is to be passed by (Fetch's
/// HTTP-network-or-cache fetch).
const CONDITIONS: [&str; 5] = [
    "if-match",
    "if-modified-since",
    "if-none-match",
    "if-range",
    "if-unmodified-since",
];

/// A request's `cache` mode, as far as what's sent goes: there's no cache here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cache {
    /// `default`, which a conditional request turns into [`Self::PassedBy`].
    Default,
    /// `force-cache`, which would take anything a cache has.
    Forced,
    /// `no-store` and `reload`: no cache is to answer.
    PassedBy,
    /// `no-cache`: a cache is to ask the server first.
    Revalidated,
}

impl Cache {
    /// The mode `name` names, as `Request` has it.
    pub fn of(name: &str) -> Self {
        match name {
            "no-store" | "reload" => Self::PassedBy,
            "no-cache" => Self::Revalidated,
            "force-cache" => Self::Forced,
            _ => Self::Default,
        }
    }
}

/// What a program asks to have fetched, checked.
#[derive(Debug)]
pub struct Outgoing<C> {
    pub hop: Hop,
    /// Every field of the program's, as [`combined`] leaves them, of which each
    /// request sends those its hop names.
    pub fields: Vec<Field>,
    pub cache: Cache,
    /// Where the program says it comes from.
    pub referrer: Referrer,
    pub body: RequestBody<C>,
}

/// The response a fetch ends with.
#[derive(Debug)]
pub struct Incoming<C> {
    /// The last request.
    pub hop: Hop,
    pub response: Response<Connection, C>,
    /// What its body is to be decoded from.
    pub codings: Codings,
}

/// Why a fetch has no response.
#[derive(Debug)]
pub enum Unanswered {
    /// A redirect led to a host that isn't held, or a host resolved to an address
    /// that isn't reached.
    NotGranted(NetRefusal),
    /// A redirect asks for what isn't done, with this message.
    Redirect(String),
    /// It was tried and failed.
    Failed(Failure),
    /// The body's stream failed, with an error only its program has.
    Source,
}

/// The cause of a fetch that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Its message.
    pub why: String,
    /// The system's name for it, where it's the system's ([`code`](super::code)).
    pub code: Option<&'static str>,
}

impl<T: Into<String>> From<T> for Failure {
    fn from(why: T) -> Self {
        Self {
            why: why.into(),
            code: None,
        }
    }
}

impl From<FirstRefusal> for Unanswered {
    fn from(refusal: FirstRefusal) -> Self {
        match refusal {
            FirstRefusal::NotGranted(refusal) => Self::NotGranted(refusal),
            FirstRefusal::BadPort => Self::Failed(BLOCKED_PORT.into()),
        }
    }
}

impl From<RedirectRefusal> for Unanswered {
    fn from(refusal: RedirectRefusal) -> Self {
        Self::Redirect(match refusal {
            RedirectRefusal::NotGranted(refusal) => return Self::NotGranted(refusal),
            RedirectRefusal::Unexpected => return Self::Failed("unexpected redirect".into()),
            RedirectRefusal::BadPort => return Self::Failed(BLOCKED_PORT.into()),
            RedirectRefusal::Downgrade => {
                return Self::Failed("a redirect leads from https: to http:".into());
            }
            RedirectRefusal::InvalidLocation => "a redirect has an invalid `Location`".to_owned(),
            RedirectRefusal::TooMany => {
                format!("too many redirects, more than {MAX_REDIRECTS}")
            }
            RedirectRefusal::Credentials => "a redirect's `Location` holds credentials".to_owned(),
            RedirectRefusal::StreamBody { status } => {
                format!("a stream body can't replay on a {status} redirect")
            }
        })
    }
}

/// The fields a request is sent with, of `list`, the names as given and the
/// values: fewer by [`DROPPED_FIELDS`], and one for each name, its values joined
/// as `Headers` joins them, or a `Cookie`'s as one is written (RFC 6265
/// §5.4), under the name first given.
pub fn combined(list: impl IntoIterator<Item = (String, Vec<u8>)>) -> Vec<Field> {
    let mut fields: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, value) in list {
        if is_one_of(&name, &DROPPED_FIELDS) {
            continue;
        }
        let held = fields
            .iter_mut()
            .find(|(held, _)| held.eq_ignore_ascii_case(&name));
        match held {
            Some((_, values)) => {
                let is_cookie = name.eq_ignore_ascii_case("cookie");
                values.extend_from_slice(if is_cookie { b"; " } else { b", " });
                values.extend_from_slice(&value);
            }
            None => fields.push((name, value)),
        }
    }
    fields
        .into_iter()
        .map(|(name, value)| Field {
            name: name.into(),
            value: without_end_blanks(&value).into(),
        })
        .collect()
}

/// A request's body, as far as its framing goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framed {
    /// There's none.
    Nothing,
    /// This many bytes.
    Bytes(usize),
    /// A stream, of a length nobody knows.
    Stream,
}

/// Takes the `content-length` of `fields` out of them, once it's found to be what
/// `body` has, giving the length a stream's says it has.
///
/// A program's says nothing of a request with no body, since the one that asks
/// for a method alone is often left over, so there only one that's no number fails,
/// as on Node, or one too big for a `usize`. A stream's length isn't known until
/// it's read, so that is sent as its program says and held to it.
///
/// # Errors
///
/// Fails for one that isn't the body's, and for each of [`MANAGED_FIELDS`].
pub fn take_framing(fields: &mut Vec<Field>, body: Framed) -> Result<Option<usize>, Failure> {
    for field in &*fields {
        if let Some(name) = one_of(&field.name, &MANAGED_FIELDS) {
            let why = format!("the '{name}' header can't be set: net.fetch manages the connection");
            return Err(why.into());
        }
    }
    let Some(at) = fields
        .iter()
        .position(|field| field.name.eq_ignore_ascii_case("content-length"))
    else {
        return Ok(None);
    };
    let length = length_of(&fields.remove(at).value);
    match (length, body) {
        (Some(_), Framed::Nothing) => Ok(None),
        (Some(length), Framed::Bytes(count)) if count == length => Ok(None),
        (Some(length), Framed::Stream) => Ok(Some(length)),
        _ => Err(LENGTH_MISMATCH.into()),
    }
}

/// The length `value`, decimal digits, is, or `None` for one that's no number.
fn length_of(value: &[u8]) -> Option<usize> {
    let digits = value.iter().all(u8::is_ascii_digit);
    str::from_utf8(value).ok().filter(|_| digits)?.parse().ok()
}

/// `value` less the blanks at its end, where an empty last value leaves the space
/// of what joins it, and no value is sent with one.
fn without_end_blanks(value: &[u8]) -> &[u8] {
    let end = value.iter().rposition(|byte| !is_blank(*byte));
    &value[..end.map_or(0, |last| last + 1)]
}

/// Sends `outgoing` through `dialer`, following each redirect, and gives the
/// response that ends it once its head is here. Each request's server is waited for
/// as long as `limits` has it.
pub async fn send<C: ChunkSource>(
    outgoing: Outgoing<C>,
    dialer: &Dialer,
    limits: WaitLimits,
) -> Result<Incoming<C>, Unanswered> {
    let Outgoing {
        mut hop,
        fields,
        cache,
        mut referrer,
        mut body,
    } = outgoing;
    loop {
        let head = hop.head();
        // a hop is one or the other
        let scheme = if head.url.scheme() == "https" {
            if hop.is_on_loopback() {
                return Err(Unanswered::Failed(LOOPBACK_IS_HTTP.into()));
            }
            Scheme::Https
        } else {
            Scheme::Http
        };
        // the bytes are kept for the next hop to send again. A stream isn't, and a
        // redirect that would have it is refused
        let sent = match &body {
            _ if head.body == Body::None => RequestBody::None,
            RequestBody::Bytes(bytes) => RequestBody::Bytes(Arc::clone(bytes)),
            _ => std::mem::replace(&mut body, RequestBody::None),
        };
        let connection = dialer
            .connect(hop.endpoint(), scheme, hop.hosts())
            .await
            .map_err(|error| unconnected(&hop, &error))?;
        let query = head.url.query().map(|query| format!("?{query}"));
        let target = format!("{}{}", head.url.path(), query.unwrap_or_default());
        let request = request::RequestHead {
            method: &head.method,
            target: &target,
            // with the port only where it isn't the scheme's own
            host: &head.url[url::Position::BeforeHost..url::Position::AfterPort],
            fields: &hop_fields(
                &fields,
                &head.header_names,
                cache,
                referrer.cut_for(&head.url),
            ),
        };
        let response = match exchange(connection, &request, sent, limits).await {
            Ok(response) => response,
            Err(ExchangeError::Source) => return Err(Unanswered::Source),
            Err(error) => {
                return Err(Unanswered::Failed(Failure {
                    why: with_causes(&error),
                    code: error.code(),
                }));
            }
        };
        let location = location_of(&response.head.fields);
        match hop.follow(response.head.status, location.as_deref()) {
            Ok(None) => {
                let has_body =
                    hop.head().method != "HEAD" && !matches!(response.head.status, 204 | 205 | 304);
                let codings = if has_body {
                    Codings::of(&response.head.fields)
                        .map_err(|error| Unanswered::Failed(error.to_string().into()))?
                } else {
                    Codings::default()
                };
                return Ok(Incoming {
                    hop,
                    response,
                    codings,
                });
            }
            // the response is dropped, and its connection with it
            Ok(Some(next)) => {
                referrer.redirected(&response.head.fields);
                hop = next;
            }
            Err(refusal) => return Err(refusal.into()),
        }
    }
}

/// The fields of one request: those of `fields` that `names` still has, then the
/// ones Fetch adds where the program gave none, for any `Accept`, for the codings
/// that are decoded, and for `cache`. To a request for a `Range` it adds that no
/// coding is to be used, since a part of a coded body can't be decoded, joined to
/// what the program accepts, and `referrer` as the `Referer`, which Fetch joins to
/// one the program gave as a header, with no policy of its own.
///
/// Nothing else is added, so no request says what runtime, machine, or user it's
/// from unless its program does.
fn hop_fields(
    fields: &[Field],
    names: &[String],
    cache: Cache,
    referrer: Option<&str>,
) -> Vec<Field> {
    let mut sent: Vec<Field> = fields
        .iter()
        .filter(|field| {
            names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&field.name))
        })
        .cloned()
        .collect();
    if let Some(referrer) = referrer {
        join(&mut sent, "referer", referrer);
    }
    if sent
        .iter()
        .any(|field| field.name.eq_ignore_ascii_case("range"))
    {
        join(&mut sent, "accept-encoding", "identity");
    }
    let is_conditional = sent.iter().any(|field| is_one_of(&field.name, &CONDITIONS));
    let cache = match cache {
        Cache::Default if is_conditional => Cache::PassedBy,
        cache => cache,
    };
    let for_cache: &[(&str, &str)] = match cache {
        Cache::Default | Cache::Forced => &[],
        Cache::PassedBy => &[("pragma", "no-cache"), ("cache-control", "no-cache")],
        Cache::Revalidated => &[("cache-control", "max-age=0")],
    };
    let always = [("accept", "*/*"), ("accept-encoding", ACCEPTED)];
    for (name, value) in always.iter().chain(for_cache) {
        if !sent
            .iter()
            .any(|field| field.name.eq_ignore_ascii_case(name))
        {
            sent.push(Field {
                name: (*name).into(),
                value: value.as_bytes().into(),
            });
        }
    }
    sent
}

/// Adds `value` to `fields` as `name`, joined to what's there as `Headers` joins
/// it.
fn join(fields: &mut Vec<Field>, name: &str, value: &str) {
    let given = fields
        .iter_mut()
        .find(|field| field.name.eq_ignore_ascii_case(name));
    match given {
        Some(given) => {
            given.value = [&*given.value, value.as_bytes()].join(&b", "[..]).into();
        }
        None => fields.push(Field {
            name: name.into(),
            value: value.as_bytes().into(),
        }),
    }
}

fn is_one_of(name: &str, names: &[&str]) -> bool {
    one_of(name, names).is_some()
}

/// The one of `names`, in lower case, that `name` is.
fn one_of<'a>(name: &str, names: &[&'a str]) -> Option<&'a str> {
    let held = names.iter().find(|held| name.eq_ignore_ascii_case(held));
    held.copied()
}

/// The `Location` among `fields`, several joined as `Headers` joins them.
fn location_of(fields: &[Field]) -> Option<Vec<u8>> {
    let values: Vec<&[u8]> = fields
        .iter()
        .filter(|field| field.name.eq_ignore_ascii_case("location"))
        .map(|field| &*field.value)
        .collect();
    (!values.is_empty()).then(|| values.join(b", ".as_slice()))
}

/// Why `hop` has no connection.
fn unconnected(hop: &Hop, error: &LinkError) -> Unanswered {
    match error {
        LinkError::Connect(ConnectError {
            failure: ConnectFailure::Address(refused),
            ..
        }) => Unanswered::NotGranted(hop.refuse_address(*refused)),
        error => Unanswered::Failed(Failure {
            why: with_causes(error),
            code: error.code(),
        }),
    }
}

#[cfg(test)]
mod tests;
