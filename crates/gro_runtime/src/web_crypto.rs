//! The native half of `crypto`: `crypto.subtle.digest`'s, the digest of
//! the bytes a run hands it, by an algorithm the bootstrap names by its
//! place in [`DigestAlgorithm::ALL`]; and `getRandomValues`' and
//! `randomUUID`'s, bytes from the operating system's random source
//! ([`random_fill`]).
//!
//! The digest is a pure function of its input: it reads nothing outside
//! the run and decides nothing, so it carries no authority and protects
//! nothing, and eval keeps it. The random bytes carry no authority either,
//! but differ from run to run, so eval refuses them. The bootstrap
//! (`js/bootstrap.js`) does everything Web Crypto checks first, the receiver, the arguments, the buffer, and the
//! algorithm's name, which it matches to an index in its own list, the
//! same names in the same order (a test holds the two lists equal); this
//! side hashes, in the call, so a later change to the buffer changes
//! nothing, and a detached buffer, or a view a resize left out of its
//! buffer's bounds, reads as no bytes, as Node reads it (the bootstrap
//! refuses a `DataView` out of bounds first, as Node does).

use gro_v8::Unfillable;
use sha1::Sha1;
use sha2::{Digest as _, Sha256, Sha384, Sha512};

use crate::bootstrap::functions::passed;
use crate::host::{throw_error, throw_type_error};

/// A digest `crypto.subtle.digest` computes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestAlgorithm {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl DigestAlgorithm {
    /// Every one, in the order the bootstrap's list names them: the
    /// index [`digest`] is passed is a place in it.
    pub const ALL: [Self; 4] = [Self::Sha1, Self::Sha256, Self::Sha384, Self::Sha512];

    /// Its name, as Web Crypto registers it, which the tests hold the
    /// bootstrap's list to.
    #[cfg(test)]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha384 => "SHA-384",
            Self::Sha512 => "SHA-512",
        }
    }

    /// The one at `index` in [`Self::ALL`], or `None`.
    pub fn from_index(index: u32) -> Option<Self> {
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    /// The digest of `data`.
    pub fn digest(self, data: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha1 => Sha1::digest(data).to_vec(),
            Self::Sha256 => Sha256::digest(data).to_vec(),
            Self::Sha384 => Sha384::digest(data).to_vec(),
            Self::Sha512 => Sha512::digest(data).to_vec(),
        }
    }
}

/// The digest of `data`, an `ArrayBuffer` or a view, by the algorithm at
/// `algorithm` in [`DigestAlgorithm::ALL`], as a new `ArrayBuffer`; an index
/// past it throws, which only a bootstrap out of step with the list could
/// pass.
///
/// Bytes off V8's heap are hashed where they are, never copied, since a
/// buffer can be most of what eval may hold; a small view's that are still
/// on the heap are copied to the stack.
pub fn digest<'s>(
    scope: &v8::PinScope<'s, '_>,
    [algorithm, data]: [v8::Local<'s, v8::Value>; 2],
) -> Option<v8::Local<'s, v8::Value>> {
    let algorithm = passed::<v8::Uint32>(scope, algorithm)?.value();
    let Some(algorithm) = DigestAlgorithm::from_index(algorithm) else {
        throw_error(scope, "no digest algorithm has this index");
        return None;
    };
    // a resizable buffer's bytes are given safely only through a view of it
    let view: v8::Local<'s, v8::ArrayBufferView> =
        if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(data) {
            // a detached buffer's length is zero
            v8::Uint8Array::new(scope, buffer, 0, buffer.byte_length())?.into()
        } else {
            passed(scope, data)?
        };
    let mut storage = [0; v8::TYPED_ARRAY_MAX_SIZE_IN_HEAP];
    let digest = algorithm.digest(view.get_contents(&mut storage));
    let store = v8::ArrayBuffer::new_backing_store_from_vec(digest).make_shared();
    Some(v8::ArrayBuffer::with_backing_store(scope, &store).into())
}

/// Fills the bytes `data`, a view, spans from the operating system's random
/// source (`getrandom`, the source V8's own entropy comes from,
/// `engine.rs`), for `crypto.getRandomValues` and `crypto.randomUUID`, whose
/// checks the bootstrap runs first, a view on a shared or resizable buffer
/// refused among them. A detached buffer holds no bytes and is filled with
/// none. Eval refuses it (`bootstrap::functions`), as its `deny` refuses both
/// members.
pub fn random_fill<'s>(
    scope: &v8::PinScope<'s, '_>,
    [data]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    let view = passed::<v8::ArrayBufferView>(scope, data)?;
    match gro_v8::fill_random(scope, view) {
        Ok(Ok(())) | Err(Unfillable::Detached) => {}
        Ok(Err(_)) => throw_error(scope, "the operating system's random source failed"),
        Err(Unfillable::Shared | Unfillable::Resizable) => {
            throw_type_error(scope, "random bytes fill a view on a fixed-length buffer");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::path::Path;

    use super::DigestAlgorithm;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
    }

    /// The bytes of the corpus case `name` the fixture's buffers hold as
    /// they are, not through a view of part of one.
    fn corpus_case(name: &str) -> Option<Vec<u8>> {
        let fill = |length: usize| -> Vec<u8> {
            (0..length)
                .map(|i| u8::try_from((i * 31 + 7) & 255).unwrap_or_default())
                .collect()
        };
        Some(match name {
            "empty" => Vec::new(),
            "one" => vec![0x61],
            "sixty_four" => fill(64),
            "array_buffer" => fill(200),
            "mib" => fill(1024 * 1024),
            _ => return None,
        })
    }

    /// Each algorithm's digest of the corpus equals Node's, as
    /// `gro_cli`'s fixture `run/web_crypto.txt` records it (the cases
    /// through a view of part of a buffer are `gro run`'s to check).
    #[test]
    fn the_digests_are_nodes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../gro_cli/tests/fixtures/run/web_crypto.txt");
        let node = std::fs::read_to_string(&path).unwrap_or_default();
        let mut checked = 0;
        for line in node.lines() {
            let Some(rest) = line.strip_prefix("digest ") else {
                continue;
            };
            let (key, expected) = rest.split_once('=').unwrap_or_default();
            let (name, case) = key.split_once(' ').unwrap_or_default();
            let Some(data) = corpus_case(case) else {
                continue;
            };
            let algorithm = DigestAlgorithm::ALL
                .into_iter()
                .find(|algorithm| algorithm.name() == name);
            assert!(algorithm.is_some(), "{line}");
            if let Some(algorithm) = algorithm {
                assert_eq!(hex(&algorithm.digest(&data)), expected, "{line}");
                checked += 1;
            }
        }
        assert_eq!(
            checked,
            DigestAlgorithm::ALL.len() * 5,
            "{}",
            path.display()
        );
    }

    /// The index is a place in the list, and none past it names one.
    #[test]
    fn an_index_names_its_place_or_nothing() {
        for (index, algorithm) in DigestAlgorithm::ALL.into_iter().enumerate() {
            assert_eq!(
                DigestAlgorithm::from_index(u32::try_from(index).unwrap_or(u32::MAX)),
                Some(algorithm)
            );
        }
        for index in [4, 5, u32::MAX] {
            assert_eq!(DigestAlgorithm::from_index(index), None);
        }
    }

    /// The bootstrap's list names the algorithms in [`DigestAlgorithm::ALL`]'s
    /// order, so the index it passes picks the one it matched.
    #[test]
    fn the_bootstrap_lists_the_same_names_in_the_same_order() {
        let source = include_str!("../js/bootstrap.js");
        let names: Vec<String> = DigestAlgorithm::ALL
            .into_iter()
            .map(|algorithm| format!("'{}'", algorithm.name()))
            .collect();
        let line = format!("const DIGESTS = [{}];", names.join(", "));
        assert_eq!(source.matches(&line).count(), 1, "{line}");
    }
}
