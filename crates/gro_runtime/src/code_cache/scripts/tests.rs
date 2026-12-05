use super::*;

/// The blob of `scripts`, each `(specifier, source)`, with a cache standing
/// in for each, distinct per index, and those caches.
fn blob(scripts: &[(&str, &str)]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let caches: Vec<Vec<u8>> = (0..scripts.len())
        .map(|index| vec![u8::try_from(index + 1).unwrap(); index + 3])
        .collect();
    let entries: Vec<([u8; KEY_LEN], usize)> = scripts
        .iter()
        .map(|(specifier, source)| (*script_hash(specifier, source).as_bytes(), source.len()))
        .collect();
    (encode_hashed(&entries, &caches).unwrap(), caches)
}

/// A script's cache is found only by its specifier and its source, byte
/// for byte: the same source under another specifier, a source a byte off
/// at the same length, and one a byte longer find none.
#[test]
fn a_script_s_cache_is_found_by_its_specifier_and_source() {
    let scripts = [
        ("ext:deno_web/a.js", "(function () { return 1; })();\n"),
        ("ext:deno_web/b.js", "(function () { return 2; })();\n"),
    ];
    let (blob, caches) = blob(&scripts);
    let cache = ScriptCache::decode(&blob).unwrap();
    assert_eq!(cache.len(), 2);
    assert!(cache.is_keyed());
    for ((specifier, source), made) in scripts.iter().zip(&caches) {
        assert_eq!(cache.find(specifier, source), Some(&made[..]));
    }
    let (a, source) = scripts[0];
    assert_eq!(cache.find("ext:deno_web/b.js", source), None);
    assert_eq!(cache.find("ext:deno_web/c.js", source), None);
    assert_eq!(cache.find(a, &source.replace('1', "3")), None);
    assert_eq!(cache.find(a, &format!("{source}\n")), None);
    assert_eq!(cache.find(a, ""), None);
}

/// The specifier and the source are hashed apart: moving a byte from one
/// to the other changes the hash.
#[test]
fn the_hash_parts_the_specifier_from_the_source() {
    assert_ne!(script_hash("ext:a", "b"), script_hash("ext:", "ab"));
    assert_ne!(script_hash("ext:a", "b"), script_hash("ext:ab", ""));
}

/// Each engine is found by the flags its options set, a run's by
/// `gro run`'s default options, and options that set another engine's
/// flags, or none of the three's, find that engine or none.
#[test]
fn an_engine_is_found_by_its_flags() {
    for engine in ScriptEngine::ALL {
        assert_eq!(ScriptEngine::of(&engine.options()), Some(engine));
        assert_eq!(ScriptEngine::from_name(engine.name()), Some(engine));
    }
    assert_eq!(
        ScriptEngine::of(&EngineOptions::default()),
        Some(ScriptEngine::Run)
    );
    // a locale is ICU's, outside V8's flags
    let located = EngineOptions {
        locale: Some("de-DE"),
        ..EngineOptions::default()
    };
    assert_eq!(ScriptEngine::of(&located), Some(ScriptEngine::Run));
    let jitless_run = EngineOptions {
        jit: Jit::Off,
        ..EngineOptions::default()
    };
    assert_eq!(ScriptEngine::of(&jitless_run), None);
    assert_eq!(ScriptEngine::from_name("eval_jit"), None);
    let files: std::collections::BTreeSet<&str> = ScriptEngine::ALL
        .iter()
        .map(|engine| engine.file())
        .collect();
    assert_eq!(files.len(), ScriptEngine::ALL.len());
}

/// The web extensions' scripts a run can load are cached, one no run can
/// load and a builtin's backing script not.
#[test]
fn only_the_loadable_web_scripts_are_cached() {
    assert!(is_cached("ext:deno_web/06_streams.js"));
    assert!(is_cached("ext:deno_webidl/00_webidl.js"));
    assert!(!is_cached("ext:deno_web/16_image_data.js"));
    assert!(!is_cached("ext:gro/builtin/@fuzdev/gro/args.ts"));
}
