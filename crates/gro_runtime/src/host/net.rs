//! `net.fetch`'s rules, as pure functions of data: which hosts a handle
//! holds ([`hosts`]), which addresses a name may have resolved to
//! ([`addresses`]), what a redirect asks for next ([`redirects`]), what each
//! request says it comes from ([`referrer`]), and what a refusal says and fails
//! ([`refusal`]).
//! Beside them is the HTTP/1.1 it speaks over a connection it's given
//! ([`http1`]). None of these opens a socket, resolves a name, or reads a JS
//! value.
//!
//! [`connect`] does the first two, and asks the rules as it does. A boxed run
//! has no way to: a process of its own does it for it ([`helper`]), asked over
//! a control pair ([`wire`]) from the run's side of it ([`link`]), and passes
//! the bytes along ([`relay`]). A run in no box connects in its own process
//! ([`dial`] is either), and so does every run for the servers its own programs
//! are, where they listen on a loopback it may reach ([`loopback`]). Names are looked up on threads kept for it ([`lookup`]).
//! `https:` goes over TLS where the connection is made ([`tls`]).
//! What the system refuses has its name for a program to tell it by ([`code`]).
//!
//! Over them all is `net.fetch` itself: a fetch's requests, one after another
//! ([`sending`]), its body's codings undone as it's read ([`coding`]), and the
//! handles a program calls it on ([`client`]).
//!
//! The rules are written once, apart from what connects, because each has to
//! be asked again at every hop: a host the grant holds can redirect to one it
//! doesn't, and a name it holds can resolve to an address inside the
//! machine's own network.
//!
//! A URL holds secrets (credentials, a token in its query, its path, or its
//! fragment), so nothing of one but its scheme, its host, and its port is in
//! a refusal, or in any `Debug` or `Display` here, and neither is a header's
//! value. The rules take one, a response's `Location`.

pub mod addresses;
pub mod client;
pub mod code;
pub mod coding;
pub mod connect;
pub mod dial;
pub mod helper;
pub mod hosts;
pub mod http1;
pub mod link;
pub mod lookup;
pub mod loopback;
pub mod redirects;
pub mod referrer;
pub mod refusal;
pub mod relay;
pub mod sending;
#[cfg(test)]
pub mod testing;
pub mod tls;
pub mod wire;
