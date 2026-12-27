//! `net.fetch`'s rules, as pure functions of data: which hosts a handle
//! holds ([`hosts`]), which addresses a name may have resolved to
//! ([`addresses`]), and what a redirect asks for next ([`redirects`]).
//! Nothing here opens a socket, resolves a name, or reads a JS value.
//!
//! They're written once, apart from what connects, because each has to be
//! asked again at every hop: a host the grant holds can redirect to one it
//! doesn't, and a name it holds can resolve to an address inside the
//! machine's own network.
//!
//! A URL holds secrets (credentials, a token in its query, its path, or its
//! fragment), so nothing of one but its scheme, its host, and its port is in
//! a refusal, or in any `Debug` or `Display` here. The one header value taken
//! is a response's `Location`.

pub mod addresses;
pub mod hosts;
pub mod redirects;
