use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use brotli::CompressorWriter;
use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use serde_json::json;

use super::*;
use crate::Authority;
use crate::host::body;
use crate::host::later::testing::{drain, on_runtime, recorded, run};
use crate::host::native::native_members;
use crate::host::net::testing::block_on;

const TEXT: &[u8] = b"hello hello hello world";

/// What another encoder made of [`TEXT`] with a window past brotli's standard.
const LARGE_WINDOW: &[u8] = b"\x11\x5a\x58\x00\xe0\x37\x52\xba\x79\x13\x55\x19\x5a\xb2\x81\xbc\
    \xd5\x20\xf1\xd4\x01\x4a\x90\x38\x02";

/// What [`Chunks`] keeps.
const SOURCE_HELD: usize = 100;

/// A source of these chunks, always ready, that ends or fails after them.
struct Chunks {
    rest: std::vec::IntoIter<Vec<u8>>,
    fails: bool,
    pulls: Arc<AtomicUsize>,
}

impl Chunks {
    fn new(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            rest: chunks.into_iter(),
            fails: false,
            pulls: Arc::default(),
        }
    }
}

impl BodySource for Chunks {
    fn pull(&mut self) -> Pin<Box<dyn Future<Output = Pulled> + Send + '_>> {
        Box::pin(async {
            self.pulls.fetch_add(1, Ordering::Relaxed);
            match self.rest.next() {
                None if self.fails => Err(SourceFault {
                    message: "the connection closed".to_owned(),
                    cause: FaultCause::None,
                }),
                chunk => Ok(chunk),
            }
        })
    }

    fn held(&self) -> usize {
        SOURCE_HELD
    }
}

fn codings(values: &[&str]) -> Result<Vec<Coding>, TooManyCodings> {
    let fields: Vec<Field> = values
        .iter()
        .map(|value| Field {
            name: "Content-encoding".into(),
            value: value.as_bytes().into(),
        })
        .collect();
    Codings::of(&fields).map(|codings| codings.0)
}

/// What `source` gives to its end, or what it gave and why it failed.
fn read(mut source: Box<dyn BodySource>) -> Result<Vec<u8>, (Vec<u8>, String)> {
    block_on(async {
        let mut whole = Vec::new();
        loop {
            match source.pull().await {
                Ok(Some(chunk)) => {
                    assert!(!chunk.is_empty() && chunk.len() <= READ_SIZE);
                    whole.extend(chunk);
                }
                Ok(None) => return Ok(whole),
                Err(fault) => return Err((whole, fault.message)),
            }
        }
    })
}

fn decode(codings: &[Coding], chunks: Vec<Vec<u8>>) -> Result<Vec<u8>, (Vec<u8>, String)> {
    read(Codings(codings.to_vec()).decode(Chunks::new(chunks)))
}

fn decode_whole(codings: &[Coding], bytes: &[u8]) -> Result<Vec<u8>, (Vec<u8>, String)> {
    decode(codings, vec![bytes.to_vec()])
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn deflate(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn brotli(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = CompressorWriter::new(Vec::new(), 4096, 5, 22);
    encoder.write_all(bytes).unwrap();
    encoder.into_inner()
}

/// [`TEXT`]'s gzip with every optional field in its header.
fn gzip_with_a_full_header() -> Vec<u8> {
    let member = gzip(TEXT);
    let mut bytes = member[..10].to_vec();
    bytes[3] = 0b1_1110;
    // an extra field whose length takes both of its bytes, of zeros, which would
    // end the fields after it
    bytes.extend(257_u16.to_le_bytes());
    bytes.extend([0; 257]);
    bytes.extend(b"name\0comment\0");
    let mut crc = Crc::new();
    crc.update(&bytes);
    bytes.extend(&crc.sum().to_le_bytes()[..2]);
    bytes.extend(&member[10..]);
    bytes
}

/// Bytes that don't compress, the same each run.
fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()[3]
    };
    (0..length).map(|_| next()).collect()
}

/// Bodies of [`TEXT`], once or more, each with its codings.
fn bodies() -> Vec<(&'static str, Vec<Coding>, Vec<u8>)> {
    use Coding::{Brotli, Deflate, Gzip};
    let member = gzip(TEXT);
    vec![
        ("gzip", vec![Gzip], member.clone()),
        ("a full header", vec![Gzip], gzip_with_a_full_header()),
        (
            "members",
            vec![Gzip],
            [&*member, &gzip_with_a_full_header()].concat(),
        ),
        ("padded", vec![Gzip], [&*member, b"\0\0junk"].concat()),
        ("zlib", vec![Deflate], zlib(TEXT)),
        (
            "zlib, more",
            vec![Deflate],
            [&*zlib(TEXT), b"junk"].concat(),
        ),
        ("deflate", vec![Deflate], deflate(TEXT)),
        ("stored", vec![Deflate], {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::none());
            encoder.write_all(TEXT).unwrap();
            encoder.finish().unwrap()
        }),
        ("brotli", vec![Brotli], brotli(TEXT)),
        (
            "brotli, more",
            vec![Brotli],
            [&*brotli(TEXT), b"junk"].concat(),
        ),
        ("gzip, br", vec![Gzip, Brotli], brotli(&member)),
        ("br, deflate", vec![Brotli, Deflate], zlib(&brotli(TEXT))),
        ("deflate, gzip", vec![Deflate, Gzip], gzip(&deflate(TEXT))),
    ]
}

#[test]
fn a_body_is_decoded_where_every_coding_is_known() {
    use Coding::{Brotli, Deflate, Gzip};
    for (values, expected) in [
        (&[][..], &[][..]),
        (&["gzip"], &[Gzip]),
        (&["X-GZIP"], &[Gzip]),
        (&["\tDeflate "], &[Deflate]),
        (&["br"], &[Brotli]),
        (&["br , deflate"], &[Brotli, Deflate]),
        (&["gzip", "br"], &[Gzip, Brotli]),
        // sent as they came, whatever else is listed
        (&["zstd"], &[]),
        (&["gzip, zstd"], &[]),
        (&["identity"], &[]),
        (&["identity, gzip"], &[]),
        (&["compress"], &[]),
        (&["gzip;q=1"], &[]),
        (&["brotli"], &[]),
        (&[""], &[]),
        (&["gzip,"], &[]),
        (&["gzip", ""], &[]),
        (&["gzip\u{b}"], &[]),
        (&["gzip,gzip"], &[Gzip; 2]),
    ] {
        assert_eq!(codings(values).as_deref(), Ok(expected), "{values:?}");
    }
    for values in [
        &["gzip,gzip,gzip"][..],
        &["gzip,gzip", "gzip"],
        &["gzip", "gzip", "gzip"],
        &["identity,identity,identity"],
        &[",,"],
    ] {
        assert_eq!(codings(values), Err(TooManyCodings), "{values:?}");
    }
}

#[test]
fn what_is_accepted_is_what_is_decoded() {
    let accepted: Vec<_> = ACCEPTED
        .split(',')
        .flat_map(|name| codings(&[name]).unwrap())
        .collect();
    assert_eq!(accepted, [Coding::Gzip, Coding::Deflate, Coding::Brotli]);
}

#[test]
fn a_body_decodes_to_the_same_however_it_is_split() {
    for (name, codings, bytes) in bodies() {
        let expected = if name == "members" {
            TEXT.repeat(2)
        } else {
            TEXT.to_vec()
        };
        assert_eq!(
            decode_whole(&codings, &bytes),
            Ok(expected.clone()),
            "{name}"
        );
        let each = bytes.iter().map(|byte| vec![*byte]).collect();
        assert_eq!(
            decode(&codings, each),
            Ok(expected.clone()),
            "{name}, by the byte"
        );
        for at in 1..bytes.len() {
            let (first, second) = bytes.split_at(at);
            let halves = vec![first.to_vec(), second.to_vec()];
            assert_eq!(
                decode(&codings, halves),
                Ok(expected.clone()),
                "{name} at {at}"
            );
        }
    }
    // past what one read gives, both ways
    let long = noise(5 * READ_SIZE + 1);
    for (codings, bytes) in [
        (Coding::Gzip, gzip(&long)),
        (Coding::Deflate, zlib(&long)),
        (Coding::Brotli, brotli(&long)),
    ] {
        for size in [1000, READ_SIZE, bytes.len()] {
            let chunks = bytes.chunks(size).map(<[u8]>::to_vec).collect();
            assert!(
                decode(&[codings], chunks) == Ok(long.clone()),
                "{codings} by {size}"
            );
        }
    }
}

#[test]
fn no_bytes_are_an_empty_body() {
    for (name, codings, _) in bodies() {
        assert_eq!(decode(&codings, vec![]), Ok(vec![]), "{name}");
    }
    let empty = [
        (Coding::Gzip, gzip(b"")),
        (Coding::Deflate, zlib(b"")),
        (Coding::Deflate, deflate(b"")),
        (Coding::Brotli, brotli(b"")),
    ];
    for (coding, bytes) in empty {
        assert_eq!(decode_whole(&[coding], &bytes), Ok(vec![]), "{coding}");
    }
}

/// Each of a body's beginnings fails, once what it decodes to is given, but where
/// what's left out is only dropped.
#[test]
fn a_cut_body_never_reads_as_whole() {
    let member = gzip(TEXT).len();
    for (name, codings, bytes) in bodies() {
        for length in 1..bytes.len() {
            let is_whole = match name {
                "members" => length == member,
                "padded" => length >= member,
                "zlib, more" | "brotli, more" => length >= bytes.len() - 4,
                _ => false,
            };
            let got = decode_whole(&codings, &bytes[..length]);
            if is_whole {
                assert_eq!(got, Ok(TEXT.to_vec()), "{name} to {length}");
                continue;
            }
            let (given, why) = got.unwrap_err();
            assert!(TEXT.repeat(2).starts_with(&given), "{name} to {length}");
            let of_one = "the response's body can't be decoded: it ended before its ";
            assert!(why.starts_with(of_one), "{name} to {length}: {why}");
        }
    }
    assert_eq!(
        decode_whole(&[Coding::Gzip], &gzip(TEXT)[..20])
            .unwrap_err()
            .1,
        "the response's body can't be decoded: it ended before its gzip did"
    );
}

/// The connection's own error is what a body it cut fails with, wherever in the
/// coding that was, its end included.
#[test]
fn a_body_the_connection_cut_fails_with_its_error() {
    for (name, codings, bytes) in bodies() {
        for length in [0, 1, bytes.len() / 2, bytes.len() - 1, bytes.len()] {
            let mut source = Chunks::new(vec![bytes[..length].to_vec()]);
            source.fails = true;
            let got = read(Codings(codings.clone()).decode(source));
            let (_, why) = got.unwrap_err();
            assert_eq!(why, "the connection closed", "{name} to {length}");
        }
    }
}

#[test]
fn what_is_not_the_coding_fails() {
    let member = gzip(TEXT);
    let changed = |at: usize, byte: u8| {
        let mut bytes = member.clone();
        bytes[at] = byte;
        bytes
    };
    let end = member.len();
    let mut full = gzip_with_a_full_header();
    full[27] ^= 1;
    // the last byte of its header's own sum, just before its data
    let mut other_header_sum = gzip_with_a_full_header();
    let sum_end = other_header_sum.len() - (end - 10) - 1;
    other_header_sum[sum_end] ^= 1;
    let gzip = [
        ("text", TEXT.to_vec()),
        ("the first byte", changed(0, 0)),
        ("the second byte", changed(1, 0)),
        ("another method", changed(2, 7)),
        ("a reserved flag", changed(3, 0x20)),
        ("another reserved flag", changed(3, 0x40)),
        ("the last reserved flag", changed(3, 0x80)),
        ("the sum", changed(end - 8, member[end - 8] ^ 1)),
        ("the length", changed(end - 1, 1)),
        ("a header its sum isn't of", full),
        ("the header's sum", other_header_sum),
        ("junk after it", [&*member, b"junk"].concat()),
        ("zlib", zlib(TEXT)),
    ];
    let mut other_sum = zlib(TEXT);
    *other_sum.last_mut().unwrap() ^= 1;
    let dictionary = b"\x78\xbb\x06\x2c\x02\x15\xcb\x00\x11\x0a\xc8\x64\x79\x7e\x51\x4e\x0a\x00\
        \x68\x7d\x08\xc5";
    let deflate = [
        ("text", TEXT.to_vec()),
        ("the sum", other_sum),
        ("a dictionary", dictionary.to_vec()),
        ("gzip", member),
    ];
    let brotli = [
        ("text", TEXT.to_vec()),
        ("a large window", LARGE_WINDOW.to_vec()),
    ];
    for (coding, bodies) in [
        (Coding::Gzip, &gzip[..]),
        (Coding::Deflate, &deflate),
        (Coding::Brotli, &brotli),
    ] {
        for (name, bytes) in bodies {
            let (_, why) = decode_whole(&[coding], bytes).unwrap_err();
            assert_eq!(
                why,
                format!("the response's body can't be decoded: it isn't valid {coding}"),
                "{name}"
            );
        }
    }
}

/// No change of a bit panics, or gives another result as the bytes are split
/// another way, and none that a coding checks reads as whole.
#[test]
fn a_changed_body_is_never_taken_for_another() {
    for (name, codings, bytes) in bodies() {
        // only these check all of what they decode to, and "padded" ends in what's
        // dropped
        let is_checked = matches!(name, "gzip" | "a full header" | "zlib" | "members");
        let expected = decode_whole(&codings, &bytes);
        for at in 0..bytes.len() {
            for bit in 0..8 {
                let mut changed = bytes.clone();
                changed[at] ^= 1 << bit;
                let got = decode_whole(&codings, &changed);
                if is_checked && got.is_ok() {
                    // the time, the system, a second member turned to padding
                    let is_padding = name == "members" && changed[at] == 0;
                    assert!(is_padding || got == expected, "{name}, bit {bit} of {at}");
                }
                let each = changed.iter().map(|byte| vec![*byte]).collect();
                let split = decode(&codings, each);
                assert_eq!(got.is_ok(), split.is_ok(), "{name}, bit {bit} of {at}");
                if got.is_ok() {
                    assert_eq!(got, split, "{name}, bit {bit} of {at}");
                }
            }
        }
    }
    let noise = noise(20_000);
    for coding in [Coding::Gzip, Coding::Deflate, Coding::Brotli] {
        let start = if coding == Coding::Gzip {
            &gzip(b"")[..10]
        } else {
            &[]
        };
        for chunk in noise.chunks(20) {
            // what it gives is another test's: this one is that it ends
            let _ = decode_whole(&[coding], &[start, chunk].concat());
        }
    }
}

/// Writes `first` and has all of it sent, giving the bytes so far, then `second`,
/// giving the rest.
fn in_two(coding: Coding, first: &[u8], second: &[u8]) -> [Vec<u8>; 2] {
    macro_rules! in_two {
        ($encoder:expr, $finish:ident) => {{
            let mut encoder = $encoder;
            encoder.write_all(first).unwrap();
            encoder.flush().unwrap();
            let sent = encoder.get_ref().clone();
            encoder.write_all(second).unwrap();
            let whole = encoder.$finish();
            let rest = whole[sent.len()..].to_vec();
            [sent, rest]
        }};
    }
    let level = Compression::default();
    match coding {
        Coding::Gzip => in_two!(Ended(GzEncoder::new(Vec::new(), level)), end),
        Coding::Deflate => in_two!(Ended(ZlibEncoder::new(Vec::new(), level)), end),
        Coding::Brotli => in_two!(CompressorWriter::new(Vec::new(), 4096, 5, 22), into_inner),
    }
}

/// An encoder of `flate2`'s, whose end can't fail over a `Vec`.
struct Ended<E>(E);

impl<E> std::ops::Deref for Ended<E> {
    type Target = E;

    fn deref(&self) -> &E {
        &self.0
    }
}

impl<E> std::ops::DerefMut for Ended<E> {
    fn deref_mut(&mut self) -> &mut E {
        &mut self.0
    }
}

impl Ended<GzEncoder<Vec<u8>>> {
    fn end(self) -> Vec<u8> {
        self.0.finish().unwrap()
    }
}

impl Ended<ZlibEncoder<Vec<u8>>> {
    fn end(self) -> Vec<u8> {
        self.0.finish().unwrap()
    }
}

#[test]
fn what_a_server_has_sent_is_given_before_more_is_waited_for() {
    for coding in [Coding::Gzip, Coding::Deflate, Coding::Brotli] {
        let source = Chunks::new(in_two(coding, b"first", b"second").to_vec());
        let pulls = Arc::clone(&source.pulls);
        let mut body = Codings(vec![coding]).decode(source);
        block_on(async {
            let first = body.pull().await.unwrap();
            assert_eq!(first.as_deref(), Some(&b"first"[..]), "{coding}");
            assert_eq!(pulls.load(Ordering::Relaxed), 1, "{coding}");
            let second = body.pull().await.unwrap();
            assert_eq!(second.as_deref(), Some(&b"second"[..]), "{coding}");
            assert_eq!(body.pull().await.unwrap(), None, "{coding}");
        });
    }
}

/// How many bytes [`bombs`] expand to.
const EXPANDED: usize = 32 << 20;

/// Small bodies that expand far.
fn bombs() -> Vec<(Vec<Coding>, Vec<u8>)> {
    use Coding::{Brotli, Deflate, Gzip};
    let zeros = vec![0; EXPANDED];
    let once = gzip(&zeros);
    vec![
        (vec![Gzip, Gzip], gzip(&once)),
        (vec![Gzip], once),
        (vec![Deflate], zlib(&zeros)),
        (vec![Brotli], brotli(&zeros)),
    ]
}

/// A read decodes no more than it gives, and what's kept until the next is
/// bounded, however far a body expands.
#[test]
fn a_body_that_expands_is_decoded_as_it_is_read() {
    for (codings, bytes) in bombs() {
        assert!(bytes.len() < READ_SIZE, "{codings:?}: {}", bytes.len());
        // what one gzip or deflate has still to decode counts too
        let least = match codings[..] {
            [Coding::Gzip | Coding::Deflate] => SOURCE_HELD + INFLATE_HELD + bytes.len(),
            _ => SOURCE_HELD,
        };
        let source = Chunks::new(vec![bytes]);
        let pulls = Arc::clone(&source.pulls);
        let most = SOURCE_HELD + codings.len() * (READ_SIZE + (16 << 20));
        let mut body = Codings(codings.clone()).decode(source);
        assert_eq!(body.held(), SOURCE_HELD);
        block_on(async {
            let mut length = 0;
            while length < EXPANDED {
                let chunk = body.pull().await.unwrap().unwrap();
                assert!(chunk.len() <= READ_SIZE, "{codings:?}");
                assert!(length > 0 || body.held() >= least, "{codings:?}");
                assert!(body.held() <= most, "{codings:?}: {}", body.held());
                assert_eq!(pulls.load(Ordering::Relaxed), 1, "{codings:?}");
                length += chunk.len();
                // a coding that's over keeps nothing
                assert!(
                    body.held() > SOURCE_HELD || length == EXPANDED,
                    "{codings:?}"
                );
            }
            assert_eq!(body.pull().await.unwrap(), None);
        });
    }
}

/// A body that expands to nothing, through a coding that expands, has the thread
/// for no more than a turn of the event loop at a time.
#[test]
fn decoding_leaves_the_event_loop_its_turns() {
    // empty stored blocks, and no last one
    let nothing = b"\0\0\0\xff\xff".repeat(EXPANDED / 5);
    let bytes = gzip(&nothing);
    let mut body = Codings(vec![Coding::Deflate, Coding::Gzip]).decode(Chunks::new(vec![bytes]));
    block_on(async {
        let had_a_turn = Arc::new(AtomicBool::new(false));
        let other = Arc::clone(&had_a_turn);
        tokio::spawn(async move { other.store(true, Ordering::Relaxed) });
        let fault = body.pull().await.unwrap_err();
        assert_eq!(
            fault.message,
            "the response's body can't be decoded: it ended before its deflate did"
        );
        assert!(had_a_turn.load(Ordering::Relaxed));
    });
}

native_members! {
    /// `bomb(index)`: a body of one of [`bombs`].
    fn bomb(state; scope, index) for "@fuzdev/gro/blake3.ts" {
        let index = usize::try_from(index.uint32_value(scope)?).ok()?;
        let (codings, bytes) = bombs().swap_remove(index);
        let body = Codings(codings).decode(Chunks::new(vec![bytes]));
        body::make(state, scope, body).map(Into::into)
    }

    /// `read(body)` ([`body::read`]).
    later read_next(state; scope, body) for "@fuzdev/gro/blake3.ts" {
        body::read(state, scope, body)
    }

    /// `read_whole(body, limit)` ([`body::read_whole`]).
    later read_whole(state; scope, body, limit) for "@fuzdev/gro/blake3.ts" {
        let limit = usize::try_from(limit.uint32_value(scope)?).ok()?;
        body::read_whole(state, scope, body, limit)
    }
}

/// A whole read's limit is on what a body decodes to, and V8 is told of the
/// window one that's part read keeps.
#[test]
fn a_whole_read_of_a_body_that_expands_stops_at_its_limit() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            let count = bombs().len();
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "for (let i = 0; i < {count}; i++) {{
    read_whole(bomb(i), 1000000).catch((error) => {{ results[i] = `${{error}}`; }});
}}"
                ),
            );
            for index in 0..count {
                assert_eq!(
                    got[index.to_string()],
                    json!("RangeError: the body is longer than 1000000 bytes")
                );
            }
            run(runtime, &format!("globalThis.part = bomb({});", count - 1));
            let mut external = || {
                let isolate = runtime.v8_isolate();
                isolate.low_memory_notification();
                isolate.adjust_amount_of_external_allocated_memory(0)
            };
            let before = external();
            run(runtime, "read_next(part);");
            assert!(drain(runtime, event_loop), "the event loop hung");
            let isolate = runtime.v8_isolate();
            isolate.low_memory_notification();
            let grown = isolate.adjust_amount_of_external_allocated_memory(0) - before;
            assert!(grown > 1 << 20, "{grown}");
        },
    );
}
