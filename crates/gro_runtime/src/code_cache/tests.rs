use super::*;
use crate::embed::{ModuleEntry, encode as encode_embed};
use crate::test_support::embed_contents;

const KEY: [u8; KEY_LEN] = [7; KEY_LEN];

fn caches(lens: &[usize]) -> Vec<Vec<u8>> {
    lens.iter()
        .enumerate()
        .map(|(index, len)| vec![u8::try_from(index + 1).unwrap(); *len])
        .collect()
}

/// A blob decodes to the caches it was made of, each at an aligned offset,
/// with its key, and to none past them.
#[test]
fn a_blob_decodes_to_its_caches() {
    let made = caches(&[1, 9, 8, 13]);
    let blob = encode(&KEY, &made).unwrap();
    let cache = CodeCache::decode(&blob).unwrap();
    assert_eq!(cache.key(), KEY);
    assert_eq!(cache.len(), made.len());
    for (index, expected) in made.iter().enumerate() {
        let got = cache.get(index).unwrap();
        assert_eq!(got, expected.as_slice());
        let offset = got.as_ptr() as usize - blob.as_ptr() as usize;
        assert_eq!(offset % ALIGN, 0, "{index}");
    }
    assert_eq!(cache.get(made.len()), None);
    let empty = encode(&KEY, &[]).unwrap();
    assert_eq!(empty.len(), HEADER);
    assert!(CodeCache::decode(&empty).unwrap().is_empty());
}

/// The blob's layout is the module doc's, byte for byte: the key, the
/// count, four zero bytes, the entries, then each cache aligned.
#[test]
fn the_blob_s_layout_is_the_module_doc_s() {
    let blob = encode(&KEY, &[vec![0xaa; 3], vec![0xbb; 2]]).unwrap();
    let mut expected = KEY.to_vec();
    expected.extend_from_slice(&2u32.to_le_bytes());
    expected.extend_from_slice(&[0; 4]);
    // the entries end at 56, the first cache's offset
    for (offset, len) in [(56u32, 3u32), (64, 2)] {
        expected.extend_from_slice(&offset.to_le_bytes());
        expected.extend_from_slice(&len.to_le_bytes());
    }
    expected.extend_from_slice(&[0xaa; 3]);
    expected.extend_from_slice(&[0; 5]);
    expected.extend_from_slice(&[0xbb; 2]);
    assert_eq!(blob, expected);
}

/// An empty cache is refused when encoded, as no module has one.
#[test]
fn encode_refuses_an_empty_cache() {
    assert!(matches!(
        encode(&KEY, &caches(&[3, 0])),
        Err(CodeCacheError::Malformed(_))
    ));
}

/// Each way a blob can break is refused before anything is read from it.
#[test]
fn decode_refuses_a_malformed_blob() {
    let blob = encode(&KEY, &caches(&[3, 2])).unwrap();
    let refused = |blob: &[u8]| match CodeCache::decode(blob) {
        Err(CodeCacheError::Malformed(reason)) => reason,
        other => panic!("{other:?}"),
    };
    let set = |at: usize, value: u32| {
        let mut broken = blob.clone();
        broken[at..at + WORD].copy_from_slice(&value.to_le_bytes());
        broken
    };
    assert_eq!(refused(&blob[..HEADER - 1]), "it's shorter than its header");
    assert_eq!(
        refused(&set(KEY_LEN + WORD, 1)),
        "its header's last word isn't 0"
    );
    assert_eq!(refused(&set(KEY_LEN, 9)), "it's shorter than its entries");
    assert_eq!(
        refused(&set(KEY_LEN, u32::MAX)),
        "it's shorter than its entries"
    );
    // the first entry's offset into the entries, then unaligned
    assert_eq!(
        refused(&set(HEADER, 48)),
        "a cache starts before the one before it ends"
    );
    assert_eq!(refused(&set(HEADER, 57)), "a cache isn't aligned");
    assert_eq!(refused(&set(HEADER + WORD, 0)), "a module's cache is empty");
    // the first cache's length past the second's start, then past the blob
    assert_eq!(
        refused(&set(HEADER + WORD, 9)),
        "a cache starts before the one before it ends"
    );
    assert_eq!(
        refused(&set(HEADER + ENTRY + WORD, 3)),
        "a cache ends past the blob"
    );
    assert_eq!(
        refused(&blob[..blob.len() - 1]),
        "a cache ends past the blob"
    );
}

/// An embed paired with a cache hands each module the cache at its index,
/// and one of another count of modules is refused.
#[test]
fn an_embed_pairs_with_a_cache_of_its_modules() {
    let contents = embed_contents(&[("a.ts", "a"), ("b.ts", "b")], &[], &[]);
    let embed_blob = encode_embed(&contents).unwrap();
    let embed = Embed::decode(&embed_blob).unwrap();
    let entry = |index, path, code, code_cache| ModuleEntry {
        index,
        path,
        code,
        imports: "",
        code_cache,
    };
    assert_eq!(
        embed.module("a.ts"),
        Some(entry(0, "a.ts", &b"a"[..], None))
    );
    let blob = encode(&embed_key(&embed_blob), &caches(&[3, 2])).unwrap();
    let paired = embed
        .with_code_cache(CodeCache::decode(&blob).unwrap())
        .unwrap();
    assert_eq!(
        paired.module("a.ts"),
        Some(entry(0, "a.ts", &b"a"[..], Some(&[1u8; 3][..])))
    );
    assert_eq!(
        paired.module("b.ts"),
        Some(entry(1, "b.ts", &b"b"[..], Some(&[2u8; 2][..])))
    );
    let other = encode(&KEY, &caches(&[3])).unwrap();
    assert!(matches!(
        embed.with_code_cache(CodeCache::decode(&other).unwrap()),
        Err(EmbedError::CodeCache(CodeCacheError::ModuleCount {
            cache: 1,
            embed: 2
        }))
    ));
}

/// The key is the embed's BLAKE3.
#[test]
fn the_key_is_the_embed_s_blake3() {
    assert_eq!(embed_key(b"abc"), *blake3::hash(b"abc").as_bytes());
    assert_eq!(KEY_LEN, 32);
}

/// Only a run's engine, the default options, makes a cache: any other
/// option changes what V8 checks a cache against, or the locale.
#[test]
fn only_a_run_s_engine_options_make_a_cache() {
    use crate::confine::Jit;
    assert!(check_engine_options(&EngineOptions::default()).is_ok());
    for options in [
        EngineOptions {
            jit: Jit::Off,
            ..EngineOptions::default()
        },
        EngineOptions {
            disallow_code_generation_from_strings: true,
            ..EngineOptions::default()
        },
        EngineOptions {
            locale: Some("en-US"),
            ..EngineOptions::default()
        },
        EngineOptions {
            time_zone: Some("UTC"),
            ..EngineOptions::default()
        },
    ] {
        assert!(
            matches!(
                check_engine_options(&options),
                Err(CodeCacheError::EngineOptions(refused)) if refused == options
            ),
            "{options:?}"
        );
    }
}
