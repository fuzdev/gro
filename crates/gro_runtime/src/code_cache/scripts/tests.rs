use super::*;
use crate::engine::init_engine;

/// The blob of `scripts`, each `(specifier, source)`, with a cache standing
/// in for each, distinct per index, and those caches.
fn blob(scripts: &[(&str, &str)]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let caches: Vec<Vec<u8>> = (0..scripts.len())
        .map(|index| vec![u8::try_from(index + 1).unwrap(); index + 3])
        .collect();
    let entries: Vec<HashedEntry> = scripts
        .iter()
        .map(|(specifier, source)| HashedEntry {
            hash: *script_hash(specifier, source).as_bytes(),
            len: source.len(),
            text: String::new(),
        })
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

/// The web extensions' scripts are the ones [`is_cached`] takes, and gro's
/// own not: a builtin's backing script, and the fetch classes'.
#[test]
fn the_web_scripts_are_cached_and_gro_s_own_apart() {
    assert!(is_cached("ext:deno_web/06_streams.js"));
    assert!(is_cached("ext:deno_webidl/00_webidl.js"));
    assert!(!is_cached("ext:gro/builtin/@fuzdev/gro/args.ts"));
    assert!(!is_cached(BACKING_PREFIX));
    assert!(!is_cached(FETCH_CLASSES_SPECIFIER));
}

/// A builtin's backing script, a row's or an instance's, is found by its
/// source alone, as its template's under [`BACKING_PREFIX`]: another
/// template's source, one a byte off, and the template's source under a
/// name without the prefix find none.
#[test]
fn a_backing_script_s_cache_is_found_by_its_template() {
    let scripts = gro_scripts(ScriptEngine::Run, None);
    let sources: Vec<(&str, &str)> = scripts
        .iter()
        .map(|template| (template.specifier.as_str(), template.code.as_str()))
        .collect();
    let (blob, caches) = blob(&sources);
    let cache = ScriptCache::decode(&blob).unwrap();
    let [first, second, fetch_classes] = &scripts[..] else {
        panic!("{scripts:?}");
    };
    // the fetch classes' script is found by its own name alone
    let code = &fetch_classes.code;
    assert_eq!(
        cache.find(FETCH_CLASSES_SPECIFIER, code),
        Some(&caches[2][..])
    );
    assert_eq!(cache.find("ext:gro/builtin/x", code), None);
    for name in [
        "ext:gro/builtin/@fuzdev/gro/args.ts",
        "ext:gro/builtin/@fuzdev/gro/fs.ts?holder=1",
    ] {
        assert_eq!(cache.find(name, &first.code), Some(&caches[0][..]));
        assert_eq!(cache.find(name, &second.code), Some(&caches[1][..]));
        let off = first.code.replacen("core", "cord", 1);
        assert_eq!(off.len(), first.code.len());
        assert_eq!(cache.find(name, &off), None);
    }
    assert_eq!(cache.find("ext:gro/bootstrap.js", &first.code), None);
    assert_eq!(cache.find("ext:deno_web/a.js", &second.code), None);
}

/// A run's engine caches each backing template once, each named
/// [`BACKING_PREFIX`], the texts of every row's script: the two the
/// template module shows; and the fetch classes' script. An eval, which
/// imports no builtin and has no fetch classes, caches none.
#[test]
fn a_run_caches_each_of_gro_s_scripts_once() {
    let mut templates = gro_scripts(ScriptEngine::Run, None);
    let fetch_classes = templates.pop().unwrap();
    assert_eq!(fetch_classes.specifier, FETCH_CLASSES_SPECIFIER);
    assert_eq!(templates.len(), 2, "{templates:?}");
    assert!(
        templates
            .iter()
            .all(|template| template.specifier == BACKING_PREFIX)
    );
    assert_ne!(templates[0].code, templates[1].code);
    let texts: std::collections::BTreeSet<String> = bootstrap::backing_scripts()
        .into_iter()
        .map(|(_, script)| script)
        .collect();
    let made: std::collections::BTreeSet<String> = templates
        .iter()
        .map(|template| template.code.clone())
        .collect();
    assert_eq!(made, texts);
    for engine in [ScriptEngine::Eval, ScriptEngine::EvalJit] {
        assert!(gro_scripts(engine, None).is_empty(), "{engine:?}");
    }
}

/// The name of the script whose frame is on top of the stack, as the
/// namespace op reads its caller's (`host/native.rs`'s `calling_row`).
fn caller<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    _args: v8::FunctionCallbackArguments<'s>,
    mut rv: v8::ReturnValue,
) {
    let name = v8::StackTrace::current_stack_trace(scope, 1)
        .and_then(|trace| trace.get_frame(scope, 0))
        .and_then(|frame| frame.get_script_name(scope));
    if let Some(name) = name {
        rv.set(name.into());
    }
}

/// Runs `code` as `deno_core` loads a lazy script at `specifier`, handed
/// `cache`, with a bootstrap object whose namespace op returns its caller's
/// script name: whether V8 rejected the cache, and the name.
fn run_cached(
    scope: &mut v8::PinScope<'_, '_>,
    specifier: &str,
    code: &str,
    cache: &[u8],
) -> (bool, String) {
    v8::tc_scope!(let scope, scope);
    let name = v8::String::new(scope, specifier).unwrap();
    let source = v8::String::new(scope, code).unwrap();
    let parameter = v8::String::new(scope, BOOTSTRAP_PARAMETER).unwrap();
    let origin = v8::ScriptOrigin::new(
        scope,
        name.into(),
        0,
        0,
        false,
        -1,
        None,
        false,
        false,
        false,
        None,
    );
    let mut source = v8::script_compiler::Source::new_with_cached_data(
        source,
        Some(&origin),
        v8::CachedData::new(cache),
    );
    let function = v8::script_compiler::compile_function(
        scope,
        &mut source,
        &[parameter],
        &[],
        v8::script_compiler::CompileOptions::ConsumeCodeCache,
        v8::script_compiler::NoCacheReason::NoReason,
    )
    .unwrap();
    let rejected = source
        .get_cached_data()
        .is_none_or(v8::CachedData::rejected);
    let op = v8::Function::new(scope, caller).unwrap();
    let ops = v8::Object::new(scope);
    let key = v8::String::new(scope, "op_gro_namespace").unwrap();
    ops.set(scope, key.into(), op.into()).unwrap();
    let core = v8::Object::new(scope);
    let key = v8::String::new(scope, "ops").unwrap();
    core.set(scope, key.into(), ops.into()).unwrap();
    let primordials = v8::Object::new(scope);
    let bootstrap = v8::Object::new(scope);
    let key = v8::String::new(scope, "core").unwrap();
    bootstrap.set(scope, key.into(), core.into()).unwrap();
    let key = v8::String::new(scope, "primordials").unwrap();
    bootstrap
        .set(scope, key.into(), primordials.into())
        .unwrap();
    let undefined = v8::undefined(scope).into();
    let called = function
        .call(scope, undefined, &[bootstrap.into()])
        .unwrap();
    (rejected, called.to_rust_string_lossy(scope))
}

/// A template's cache made under one row's name and handed to another
/// row's script, in a runtime of its own, is accepted, and the script runs
/// under the other row's name: V8 names a script it deserializes by the
/// origin it's compiled at, never by the name the cache was made under,
/// so the namespace op, which knows the row by its caller's script name,
/// gives every row its own namespace from one cache.
#[test]
fn a_template_s_cache_runs_as_the_script_it_is_handed_to() {
    init_engine(
        crate::confine::Confinement::Unconfined,
        &ScriptEngine::Run.options(),
    )
    .unwrap();
    std::thread::Builder::new()
        .stack_size(crate::STACK_SIZE)
        .spawn(|| {
            let tokio = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let _context = tokio.enter();
            let made_under = bootstrap::BACKING_SPECIFIERS[0];
            let handed_to = [
                bootstrap::BACKING_SPECIFIERS[1],
                "ext:gro/builtin/@fuzdev/gro/fs.ts?holder=1",
            ];
            let mut templates = gro_scripts(ScriptEngine::Run, None);
            templates.retain(|script| script.specifier == BACKING_PREFIX);
            let caches: Vec<Vec<u8>> = {
                let mut runtime = JsRuntime::new(deno_core::RuntimeOptions::default());
                deno_core::scope!(scope, &mut runtime);
                templates
                    .iter()
                    .map(|template| compile_lazily(scope, made_under, &template.code).unwrap())
                    .collect()
            };
            let mut runtime = JsRuntime::new(deno_core::RuntimeOptions::default());
            deno_core::scope!(scope, &mut runtime);
            for (template, cache) in templates.iter().zip(&caches) {
                for specifier in handed_to {
                    assert_eq!(
                        run_cached(scope, specifier, &template.code, cache),
                        (false, specifier.to_owned()),
                        "{}",
                        template.code
                    );
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
