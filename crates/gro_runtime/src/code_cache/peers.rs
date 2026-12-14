//! The peers' code cache: V8's bytecode of the files of Gro's peers that
//! Gro's library loads, made at build time beside the embed's ([`super`]).
//!
//! The files are the closure of the embedded modules' imports into the
//! project's `node_modules`, as the run's own resolver resolves them under
//! both condition sets a run has, the default and `development`, the JS
//! modules among them. `src/peer_cache.json`
//! ([`PEER_LIST_FILE`]) pins each by the BLAKE3 of its bytes, a path
//! relative to `node_modules`. The build reads each from the checkout's
//! `node_modules` ([`read_peer_sources`]), its bytes held to the pin, so a
//! build whose install differs fails rather than embedding a cache of
//! other bytes, and it never rewrites the list: a test derives the closure
//! from the checkout's install and fails, printing the list it derived,
//! when the pinned one differs, which is how the list is pinned again
//! after the locked peers change. Each file is compiled eagerly at a URL
//! that names no checkout ([`PEER_URL_PREFIX`]), so the bytes are the same
//! from any path.
//!
//! A run holds the peers' cache with Gro's library, decoded when the run
//! first loads the library (`embed::Embed::with_peer_cache`): a run that
//! never names it reads none of it. The loader then asks
//! [`PeerCache::find`] with the code of each JS module it loads from disk
//! once that has happened, the code V8 compiles: an entry of the same
//! length is hashed for, and a cache is handed only when the code's BLAKE3
//! is the entry's. So V8 never reads a cache beside source other than the
//! bytes it was compiled from, whatever the run's `node_modules` holds: a
//! different version, a file changed by a byte, or planted bytes compile
//! from source as a module with no cache does, and a project file whose
//! bytes are a pinned file's gets that file's cache, which is its own.
//!
//! **The cache's bytes are not a protection.** As the embed's cache, they
//! carry the binary's own trust: only the build writes them, and V8 reads
//! them unhardened. Whoever writes the binary or the build's output chooses
//! what V8 reads.
//!
//! **The hand-off's match is a boundary**, a native check made before V8
//! sees the module: against whoever writes a file a run loads (the
//! project, a package in `node_modules`, the run's own code writing to
//! disk), it holds that V8 never deserializes a peer's cache beside source
//! other than the code it was made from; what defeats it is a BLAKE3
//! second preimage.
//!
//! Each entry carries the file's import lines too
//! (`loader::prepass::import_lines`), read from its code when the blob is
//! made, so a walk of what Gro's library reaches (`gro check`'s diff of the
//! policy file, `policy::inference`) parses none of the pinned files whose
//! bytes it reads ([`PeerCache::imports`]), found as a cache is.
//!
//! The blob is little-endian, aligned to 8 bytes:
//!
//! - the count of entries, `n`, then the length of the text, `t`
//! - `n` entries, each the 32-byte BLAKE3 of a peer file's code, its
//!   length as a `u32`, and the length of its import lines as a `u32`
//! - the text, `t` bytes: each entry's import lines in order, then zero
//!   bytes to a multiple of 8
//! - a code cache in [`super`]'s format, keyed by the BLAKE3 of all that
//!   comes before it, holding `n` caches, entry `i`'s at `i`
//!
//! [`super::scripts`] shares the format, its entries carrying no text, so
//! its words of text length are zero.
//!
//! [`PeerCache::decode`] checks its shape, not its key, which no run
//! hashes: `make-embed` checks the key of the cache a binary embeds, and
//! `--verify` remakes the blob byte for byte, as for the embed's.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use url::Url;

use super::{CodeCache, CodeCacheError, KEY_LEN};
use crate::BOM;
use crate::loader::prepass::import_lines;
use crate::loader::strip::js_module_imports;

/// The name of the blob's file, beside the embed's.
pub const PEER_CACHE_FILE: &str = "peer_cache.bin";

/// The name of the list of peer files, in the checkout's `src/`.
pub const PEER_LIST_FILE: &str = "peer_cache.json";

/// The URL prefix each peer file is compiled at, naming no checkout: the
/// rest is its path relative to `node_modules`.
pub const PEER_URL_PREFIX: &str = "gro:peer/";

/// The directory the peers are installed in, beside the checkout's `src/`.
const NODE_MODULES: &str = "node_modules";

/// The length of the blob's header: the count and the text's length.
const HEADER: usize = 8;

/// The length of an entry: the hash, the code's length, and its text's.
const ENTRY: usize = KEY_LEN + 8;

/// What the text is padded to a multiple of, so the code cache after it
/// stays aligned.
const TEXT_ALIGN: usize = 8;

/// The list file's shape.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PeerList {
    /// What it is.
    #[expect(dead_code, reason = "read to refuse a list without it")]
    description: String,
    /// Each file's path relative to `node_modules`, and the BLAKE3 of its
    /// bytes, in lowercase hex.
    peers: BTreeMap<String, String>,
}

/// A peer file as the build read it.
#[derive(Debug)]
pub struct PeerSource {
    /// Its path relative to `node_modules`, as the list names it.
    pub path: String,
    /// Its code, a leading byte order mark dropped, as a load drops it.
    pub code: String,
}

/// Reads the peer files `<src>/peer_cache.json` lists from the
/// `node_modules` beside `src`, each held to the BLAKE3 the list pins.
///
/// # Errors
///
/// Returns why: `node_modules` is missing, the list or a file couldn't be
/// read, a file's bytes differ from its pin or aren't UTF-8.
pub fn read_peer_sources(src: &Path) -> Result<Vec<PeerSource>, CodeCacheError> {
    let node_modules = src.parent().unwrap_or(src).join(NODE_MODULES);
    if !node_modules.is_dir() {
        return Err(CodeCacheError::PeersUninstalled { dir: node_modules });
    }
    let list_file = src.join(PEER_LIST_FILE);
    let text =
        std::fs::read_to_string(&list_file).map_err(|source| CodeCacheError::PeerListRead {
            path: list_file.clone(),
            source,
        })?;
    let list: PeerList =
        serde_json::from_str(&text).map_err(|source| CodeCacheError::PeerList {
            path: list_file.clone(),
            source,
        })?;
    let mut peers = Vec::with_capacity(list.peers.len());
    for (path, pinned) in list.peers {
        let file = node_modules.join(&path);
        let bytes = std::fs::read(&file).map_err(|source| CodeCacheError::PeerRead {
            path: file.clone(),
            source,
        })?;
        let found = blake3::hash(&bytes).to_hex().to_string();
        if found != pinned {
            return Err(CodeCacheError::PeerPin {
                path: file,
                found,
                pinned,
            });
        }
        let code = String::from_utf8(code_of(bytes))
            .map_err(|_| CodeCacheError::PeerNotUtf8 { path: file.clone() })?;
        peers.push(PeerSource { path, code });
    }
    Ok(peers)
}

/// A module's `bytes` as V8 compiles them, a leading byte order mark
/// dropped, as a load drops it.
fn code_of(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.starts_with(BOM) {
        bytes.drain(..BOM.len());
    }
    bytes
}

/// Encodes the peers' blob: each of `peers`' hash, length, and import
/// lines, read from its code, then `caches`, one per peer in order, in
/// [`super::encode`]'s format, keyed by what comes before them.
///
/// # Errors
///
/// Returns what [`super::encode`] returns, [`CodeCacheError::TooLarge`]
/// for a file past a `u32`, and [`CodeCacheError::Malformed`] for a file
/// whose code doesn't parse for its imports or names a specifier holding a
/// line break.
pub fn encode_peers(peers: &[PeerSource], caches: &[Vec<u8>]) -> Result<Vec<u8>, CodeCacheError> {
    let entries = peers
        .iter()
        .map(|peer| {
            let url = Url::parse(&format!("{PEER_URL_PREFIX}{}", peer.path))
                .map_err(|_| CodeCacheError::Malformed("a peer file's path isn't a URL's"))?;
            let imports = js_module_imports(&peer.code, &url).map_err(|_| {
                CodeCacheError::Malformed("a peer file's code doesn't parse for its imports")
            })?;
            let lines = import_lines(&imports, &peer.code).ok_or(CodeCacheError::Malformed(
                "a peer file's specifier holds a line break",
            ))?;
            Ok(HashedEntry {
                hash: *blake3::hash(peer.code.as_bytes()).as_bytes(),
                len: peer.code.len(),
                text: lines,
            })
        })
        .collect::<Result<Vec<_>, CodeCacheError>>()?;
    encode_hashed(&entries, caches)
}

/// An entry of a blob in the peers' format: the hash, the length of what it
/// hashes, and the text it carries.
pub(super) struct HashedEntry {
    /// The hash.
    pub(super) hash: [u8; KEY_LEN],
    /// The length of what it hashes.
    pub(super) len: usize,
    /// The text it carries, the peer file's import lines, or none.
    pub(super) text: String,
}

/// Encodes a blob in the peers' format of `entries` and `caches`, one per
/// entry in order: the format [`super::scripts`] shares, whose entries hash
/// more than the code and carry no text.
///
/// # Errors
///
/// Returns what [`super::encode`] returns, or [`CodeCacheError::TooLarge`]
/// for a length past a `u32`.
pub(super) fn encode_hashed(
    entries: &[HashedEntry],
    caches: &[Vec<u8>],
) -> Result<Vec<u8>, CodeCacheError> {
    if entries.len() != caches.len() {
        return Err(CodeCacheError::Malformed(
            "the peers and their caches differ in count",
        ));
    }
    let word = |value: usize| u32::try_from(value).map_err(|_| CodeCacheError::TooLarge);
    let text: String = entries.iter().map(|entry| entry.text.as_str()).collect();
    let mut blob = Vec::with_capacity(HEADER + entries.len() * ENTRY + text.len());
    blob.extend_from_slice(&word(entries.len())?.to_le_bytes());
    blob.extend_from_slice(&word(text.len())?.to_le_bytes());
    for entry in entries {
        blob.extend_from_slice(&entry.hash);
        blob.extend_from_slice(&word(entry.len)?.to_le_bytes());
        blob.extend_from_slice(&word(entry.text.len())?.to_le_bytes());
    }
    blob.extend_from_slice(text.as_bytes());
    blob.resize(blob.len().next_multiple_of(TEXT_ALIGN), 0);
    let key = *blake3::hash(&blob).as_bytes();
    blob.extend_from_slice(&super::encode(&key, caches)?);
    Ok(blob)
}

/// A decoded peers' blob, read in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerCache<'a> {
    /// The header, the entries, and the text, which the caches' key is the
    /// BLAKE3 of.
    keyed: &'a [u8],
    /// The entries' text, each entry's span starting where the one before
    /// it ends.
    text: &'a str,
    /// Their caches.
    caches: CodeCache<'a>,
}

impl<'a> PeerCache<'a> {
    /// Decodes `blob`, its shape checked whole, its key not: see the module
    /// doc.
    ///
    /// # Errors
    ///
    /// Returns [`CodeCacheError::Malformed`], naming what's wrong.
    pub fn decode(blob: &'a [u8]) -> Result<Self, CodeCacheError> {
        let word_at = |at: usize| {
            blob.get(at..at + 4)
                .and_then(|word| <[u8; 4]>::try_from(word).ok())
                .map(u32::from_le_bytes)
                .and_then(|word| usize::try_from(word).ok())
        };
        let count = word_at(0).ok_or(CodeCacheError::Malformed("the peers' blob has no count"))?;
        let text_len = word_at(4).ok_or(CodeCacheError::Malformed(
            "the peers' blob has no text length",
        ))?;
        let entries_end = count
            .checked_mul(ENTRY)
            .and_then(|len| len.checked_add(HEADER))
            .filter(|end| *end <= blob.len())
            .ok_or(CodeCacheError::Malformed("it's shorter than its peers"))?;
        let text_end = entries_end
            .checked_add(text_len)
            .filter(|end| *end <= blob.len())
            .ok_or(CodeCacheError::Malformed("it's shorter than its text"))?;
        let end = text_end
            .checked_next_multiple_of(TEXT_ALIGN)
            .filter(|end| *end <= blob.len())
            .ok_or(CodeCacheError::Malformed(
                "it's shorter than its text's padding",
            ))?;
        let (keyed, rest) = blob.split_at(end);
        if keyed[text_end..].iter().any(|byte| *byte != 0) {
            return Err(CodeCacheError::Malformed("its text's padding isn't zeros"));
        }
        let entries = keyed[HEADER..entries_end].as_chunks::<ENTRY>().0;
        let spans: Option<usize> = entries.iter().try_fold(0_usize, |sum, entry| {
            sum.checked_add(entry_word(entry, KEY_LEN + 4)?)
        });
        if spans != Some(text_len) {
            return Err(CodeCacheError::Malformed(
                "its entries' text lengths aren't its text's",
            ));
        }
        let text = std::str::from_utf8(&keyed[entries_end..text_end])
            .map_err(|_| CodeCacheError::Malformed("its text isn't UTF-8"))?;
        let mut at = 0;
        for entry in entries {
            at += entry_word(entry, KEY_LEN + 4).unwrap_or_default();
            if !text.is_char_boundary(at) {
                return Err(CodeCacheError::Malformed(
                    "an entry's text ends inside a character",
                ));
            }
        }
        let caches = CodeCache::decode(rest)?;
        if caches.len() != count {
            return Err(CodeCacheError::Malformed(
                "the peers' blob holds another count of caches than of peers",
            ));
        }
        Ok(Self {
            keyed,
            text,
            caches,
        })
    }

    /// Whether its caches are keyed by its entries, which `make-embed`
    /// checks of the blob a binary embeds.
    #[must_use]
    pub fn is_keyed(&self) -> bool {
        self.caches.key() == blake3::hash(self.keyed).as_bytes()
    }

    /// The cache of the peer file whose code is `code`, byte for byte, if
    /// the build compiled one: hashed only when an entry has its length.
    #[must_use]
    pub fn find(&self, code: &[u8]) -> Option<&'a [u8]> {
        self.find_hashed(code.len(), || blake3::hash(code))
    }

    /// The import lines of the peer file whose code is `code`, byte for
    /// byte, which the build read from it (`loader::prepass::import_lines`),
    /// if it pinned that file: hashed only when an entry has its length.
    #[must_use]
    pub fn imports(&self, code: &[u8]) -> Option<&'a str> {
        let index = self.find_index(code.len(), || blake3::hash(code))?;
        let entries = self.entries();
        let start: usize = entries[..index]
            .iter()
            .filter_map(|entry| entry_word(entry, KEY_LEN + 4))
            .sum();
        let len = entry_word(&entries[index], KEY_LEN + 4)?;
        self.text.get(start..start + len)
    }

    /// The cache of the entry of length `len` whose hash is `hash`'s, which
    /// is called only when an entry has that length.
    pub(super) fn find_hashed(
        &self,
        len: usize,
        hash: impl FnOnce() -> blake3::Hash,
    ) -> Option<&'a [u8]> {
        self.find_index(len, hash)
            .and_then(|index| self.caches.get(index))
    }

    /// The index of the entry of length `len` whose hash is `hash`'s, which
    /// is called only when an entry has that length.
    fn find_index(&self, len: usize, hash: impl FnOnce() -> blake3::Hash) -> Option<usize> {
        let hashed = std::cell::LazyCell::new(hash);
        self.entries().iter().position(|entry| {
            entry_word(entry, KEY_LEN) == Some(len) && hashed.as_bytes() == &entry[..KEY_LEN]
        })
    }

    /// The entries, after the header.
    fn entries(&self) -> &'a [[u8; ENTRY]] {
        let count = self.caches.len();
        self.keyed
            .get(HEADER..HEADER + count * ENTRY)
            .map_or(&[][..], |entries| entries.as_chunks::<ENTRY>().0)
    }

    /// How many peer files it holds a cache of.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.caches.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.caches.is_empty()
    }
}

/// The `u32` of `entry` at `at`, a length.
fn entry_word(entry: &[u8; ENTRY], at: usize) -> Option<usize> {
    entry
        .get(at..at + 4)
        .and_then(|word| <[u8; 4]>::try_from(word).ok())
        .map(u32::from_le_bytes)
        .and_then(|word| usize::try_from(word).ok())
}

#[cfg(test)]
mod tests;
