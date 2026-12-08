//! The imports Gro reads of a module before it runs agree with the module
//! requests V8 makes of it, and reading them finishes, refusing what nests
//! too deep, on the stack a load reads them on.
//!
//! Gro reads a TypeScript module's imports from its source in the strip's
//! own parse (`strip_module_with_imports`) and a JS module's by tsv's
//! grammar (`js_module_imports`); the pre-pass, the policy walk, and the
//! embed follow what those read (`prepass::loading_records`). V8 then runs
//! the stripped JS, requesting its static imports and re-exports from its
//! own parse (`v8::Module::get_module_requests`, what `deno_core` resolves).
//! Where the two read a module differently, the loader serves only what the
//! pre-pass read and refuses the rest, a native check that is the boundary
//! here, so a disagreement is a module that fails to load, never one that
//! loads more. These tests are what keeps that refusal for broken input:
//! over real modules, every static request V8 makes is one Gro read, and
//! Gro reads no static import V8 doesn't request.
//!
//! V8 requests an `import()` only when the call runs, so it has no reading
//! of one to compare: the dynamic half rests on the loader's refusal alone.
//!
//! The always-run corpus is Gro's own `src/`, every TypeScript and JS
//! module in it, which every checkout has. A wider one, real packages'
//! code, is read from the corpora checkout `GRO_TEST_CORPORA` names, its
//! `collections/` and its installed `node_modules/`, by an ignored test run
//! by hand:
//! `GRO_TEST_CORPORA=../corpora cargo test -p gro_runtime --lib v8_requests -- --ignored`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use deno_core::{JsRuntime, RuntimeOptions, v8};
use url::Url;

use crate::STACK_SIZE;
use crate::confine::Confinement;
use crate::engine::{EngineOptions, init_engine};
use crate::loader::graph::{Reach, StripFailure};
use crate::loader::prepass::specifiers;
use crate::loader::strip::{js_module_imports, strip_module, strip_module_with_imports};

/// The variable naming a corpora checkout for the ignored corpus test.
const CORPORA: &str = "GRO_TEST_CORPORA";

/// The URL every module is read and compiled at: only its text matters
/// here.
const URL: &str = "file:///corpus/module.ts";

/// How Gro and V8 read one module.
#[derive(Debug, PartialEq, Eq)]
enum Reading {
    /// Both read it: the specifiers of Gro's static imports and re-exports,
    /// and of V8's module requests.
    Both {
        gro: BTreeSet<String>,
        v8: BTreeSet<String>,
    },
    /// Gro refused it: a TypeScript module's strip, which fails the load
    /// whatever V8 would read, or a JS module both refuse.
    Refused(StripFailure),
    /// Gro read it and V8 doesn't compile what Gro hands it, which never
    /// runs: Gro read more, harmlessly.
    V8Refused,
    /// A JS module Gro can't read the imports of and V8 compiles: it loads
    /// only from a directory `--allow-read=` names, so Gro reads fewer.
    GroRefused(StripFailure),
}

/// What reading a corpus found, for its assertions.
#[derive(Default)]
struct Tally {
    /// Modules both read, agreeing.
    agreed: usize,
    /// Static requests among those.
    requests: usize,
    /// Modules Gro refused, by the path.
    refused: Vec<(PathBuf, StripFailure)>,
    /// Modules V8 doesn't compile, by the path.
    v8_refused: Vec<PathBuf>,
    /// The disagreements: each module both read differently, with what
    /// only Gro read and what only V8 requested, and each JS module only
    /// V8 reads.
    disagreements: Vec<String>,
}

impl Tally {
    fn add(&mut self, path: &Path, reading: Reading) {
        match reading {
            Reading::Both { gro, v8 } if gro == v8 => {
                self.agreed += 1;
                self.requests += v8.len();
            }
            Reading::Both { gro, v8 } => self.disagreements.push(format!(
                "{}: only Gro reads {:?}, only V8 requests {:?}",
                path.display(),
                gro.difference(&v8).collect::<Vec<_>>(),
                v8.difference(&gro).collect::<Vec<_>>()
            )),
            Reading::Refused(failure) => self.refused.push((path.to_owned(), failure)),
            Reading::V8Refused => self.v8_refused.push(path.to_owned()),
            Reading::GroRefused(failure) => self.disagreements.push(format!(
                "{}: V8 compiles it and Gro can't read its imports ({failure:?})",
                path.display()
            )),
        }
    }
}

/// Whether the loader strips `path` as TypeScript, as against reading it
/// as JS.
fn is_typescript(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "ts" || extension == "mts")
}

/// The modules under `dir`, every TypeScript and JS module file but a
/// declaration file, sorted by path, never through a symlink.
fn modules_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_dir() && !name.starts_with('.') {
                dirs.push(path);
            } else if kind.is_file()
                && !name.contains(".d.")
                && ["ts", "mts", "js", "mjs"]
                    .iter()
                    .any(|extension| name.ends_with(&format!(".{extension}")))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The specifiers of V8's module requests of `code` compiled as a module
/// in `scope`, or `None` when it doesn't compile.
fn v8_requests(scope: &mut v8::PinScope<'_, '_>, code: &str) -> Option<BTreeSet<String>> {
    v8::tc_scope!(let scope, scope);
    let name = v8::String::new(scope, URL)?;
    let source = v8::String::new(scope, code)?;
    // a module's origin, as `deno_core` gives one
    let origin = v8::ScriptOrigin::new(
        scope,
        name.into(),
        0,
        0,
        false,
        0,
        None,
        false,
        false,
        true,
        None,
    );
    let mut source = v8::script_compiler::Source::new(source, Some(&origin));
    let module = v8::script_compiler::compile_module(scope, &mut source)?;
    let requests = module.get_module_requests();
    let mut specifiers = BTreeSet::new();
    for index in 0..requests.length() {
        let request = v8::Local::<v8::ModuleRequest>::try_from(requests.get(scope, index)?).ok()?;
        specifiers.insert(request.get_specifier().to_rust_string_lossy(scope));
    }
    Some(specifiers)
}

/// The specifiers of the static imports and re-exports Gro reads of the
/// module `source` parsed to `imports`.
fn gro_statics(imports: &tsv_ts::Imports, source: &str) -> BTreeSet<String> {
    let (specifiers, _) = specifiers(imports, source);
    specifiers
        .into_iter()
        .filter(|(_, reach)| *reach == Reach::Static)
        .map(|(specifier, _)| specifier)
        .collect()
}

/// How Gro and V8 read `source`, the module at `path`, V8 in `scope`.
fn read(scope: &mut v8::PinScope<'_, '_>, path: &Path, source: &str) -> Reading {
    let url = Url::parse(URL).unwrap();
    if is_typescript(path) {
        let (code, imports) = match strip_module_with_imports(source, &url) {
            Ok(read) => read,
            Err(refusal) => return Reading::Refused(refusal.failure),
        };
        let gro = gro_statics(&imports, source);
        v8_requests(scope, &code).map_or(Reading::V8Refused, |v8| Reading::Both { gro, v8 })
    } else {
        match js_module_imports(source, &url) {
            Ok(imports) => {
                let gro = gro_statics(&imports, source);
                v8_requests(scope, source)
                    .map_or(Reading::V8Refused, |v8| Reading::Both { gro, v8 })
            }
            Err(refusal) if v8_requests(scope, source).is_some() => {
                Reading::GroRefused(refusal.failure)
            }
            Err(refusal) => Reading::Refused(refusal.failure),
        }
    }
}

/// How long reading a module of `len` bytes may take before the test calls
/// it a hang: far past what a debug build takes on a loaded machine, and
/// growing with the module, so only a read that never ends, or one that
/// grows far faster than its input, crosses it.
fn deadline(len: usize) -> Duration {
    Duration::from_secs(60) + Duration::from_millis(u64::try_from(len / 100).unwrap_or(u64::MAX))
}

/// Reads every module of `paths` on a thread reserving [`STACK_SIZE`], as a
/// load does, with one V8 runtime, each module within its [`deadline`].
fn read_all(paths: Vec<PathBuf>) -> Tally {
    init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let (sender, receiver) = mpsc::channel();
    let lens: Vec<(PathBuf, usize)> = paths
        .iter()
        .map(|path| {
            let len = std::fs::metadata(path).unwrap().len();
            (path.clone(), usize::try_from(len).unwrap_or(usize::MAX))
        })
        .collect();
    let reader = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || {
            // V8 posts delayed tasks, which `deno_core` hands to tokio
            let tokio = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let _context = tokio.enter();
            let mut runtime = JsRuntime::new(RuntimeOptions::default());
            for path in paths {
                let Ok(source) = std::fs::read_to_string(&path) else {
                    // not UTF-8: no loader reads it as a module
                    sender.send(None).unwrap();
                    continue;
                };
                deno_core::scope!(scope, &mut runtime);
                sender.send(Some(read(scope, &path, &source))).unwrap();
            }
        })
        .unwrap();
    let mut tally = Tally::default();
    for (path, len) in lens {
        match receiver.recv_timeout(deadline(len)) {
            Ok(Some(reading)) => tally.add(&path, reading),
            Ok(None) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("reading {} took past {:?}", path.display(), deadline(len))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                panic!("the reader stopped at {}", path.display())
            }
        }
    }
    reader.join().unwrap();
    tally
}

/// Gro's own modules: Gro reads every static import of each one V8
/// requests and no other, refuses none V8 runs, and reads all in time.
/// Every module the strip refuses or V8 doesn't compile is a fixture that
/// means to be.
#[test]
fn gro_s_own_modules_are_read_as_v8_requests_them() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src");
    let paths = modules_under(&src);
    let tally = read_all(paths);
    assert_eq!(tally.disagreements, Vec::<String>::new());
    // the corpus holds modules with requests, and few that don't read
    assert!(tally.agreed > 300, "{}", tally.agreed);
    assert!(tally.requests > 1000, "{}", tally.requests);
    assert!(
        tally.refused.len() + tally.v8_refused.len() < 10,
        "{:?} {:?}",
        tally.refused,
        tally.v8_refused
    );
}

/// The corpora checkout `GRO_TEST_CORPORA` names, every module of its
/// collections and its installed packages: as Gro's own.
#[test]
#[ignore = "reads a corpora checkout: GRO_TEST_CORPORA=<dir> cargo test -p gro_runtime --lib \
            v8_requests -- --ignored"]
fn the_corpora_s_modules_are_read_as_v8_requests_them() {
    let corpora = PathBuf::from(
        std::env::var_os(CORPORA).unwrap_or_else(|| panic!("{CORPORA} names no checkout")),
    );
    let mut paths = modules_under(&corpora.join("collections"));
    paths.extend(modules_under(&corpora.join("node_modules")));
    let tally = read_all(paths);
    let mut refused = std::collections::BTreeMap::<String, usize>::new();
    for (_, failure) in &tally.refused {
        *refused.entry(format!("{failure:?}")).or_default() += 1;
    }
    eprintln!(
        "agreed {} ({} requests), Gro refused {refused:?}, V8 refused {}",
        tally.agreed,
        tally.requests,
        tally.v8_refused.len()
    );
    for path in &tally.v8_refused {
        eprintln!("V8 refused {}", path.display());
    }
    assert_eq!(tally.disagreements, Vec::<String>::new());
    assert!(tally.agreed > 1000, "{}", tally.agreed);
}

/// Input nested or chained far past tsv's depth limits, in each shape the
/// limits count that a module's imports can sit in: a load's three reads
/// refuse it as too deep, or read it, on the stack a load reads on, within
/// the [`deadline`], never overflowing that stack, which would abort this
/// test binary. It pins the outcome and the deadline, not the stack size:
/// these shapes refuse within far less than [`STACK_SIZE`], and what the
/// limits need at their deepest is tsv's own depth gate's to hold.
#[test]
fn input_past_the_depth_limits_is_refused_on_a_load_s_stack() {
    const DEPTH: usize = 100_000;
    let nest = |open: &str, middle: &str, close: &str| {
        format!("{}{middle}{}", open.repeat(DEPTH), close.repeat(DEPTH))
    };
    let shapes: Vec<(&str, String)> = vec![
        ("parens", format!("const a = {};", nest("(", "1", ")"))),
        ("arrays", format!("const a = {};", nest("[", "1", "]"))),
        ("objects", format!("const a = {};", nest("{a: ", "1", "}"))),
        ("calls", format!("f({});", nest("g(", "1", ")"))),
        ("imports", format!("{};", nest("import(", "'./a.ts'", ")"))),
        (
            "templates",
            format!("const a = `{}`;", nest("${`", "", "`}")),
        ),
        ("arrows", format!("const a = {}1;", "() => ".repeat(DEPTH))),
        ("unary", format!("const a = {}1;", "!".repeat(DEPTH))),
        ("awaits", format!("{}1;", "await ".repeat(DEPTH))),
        (
            "conditionals",
            format!("const a = {}1;", "b ? c : ".repeat(DEPTH)),
        ),
        (
            "binary chain",
            format!("const a = 1{};", " + 1".repeat(DEPTH)),
        ),
        (
            "member chain",
            format!("const a = b{};", ".c".repeat(DEPTH)),
        ),
        ("blocks", nest("{", "import('./a.ts');", "}")),
        (
            "functions",
            nest("function f() {", "import('./a.ts');", "}"),
        ),
        (
            "classes",
            nest("class C { m() {", "import('./a.ts');", "} }"),
        ),
        ("types", format!("let a: {};", nest("Array<", "T", ">"))),
        (
            "type objects",
            format!("let a: {};", nest("{a: ", "T", "}")),
        ),
    ];
    init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let url = Url::parse(URL).unwrap();
    for (name, source) in shapes {
        let len = source.len();
        let (sender, receiver) = mpsc::channel();
        let url = url.clone();
        let reader = std::thread::Builder::new()
            .stack_size(STACK_SIZE)
            .spawn(move || {
                let failure = |result: Result<(), StripFailure>| result.err();
                let outcomes = [
                    failure(strip_module(&source, &url).map(drop).map_err(|r| r.failure)),
                    failure(
                        strip_module_with_imports(&source, &url)
                            .map(drop)
                            .map_err(|r| r.failure),
                    ),
                    failure(
                        js_module_imports(&source, &url)
                            .map(drop)
                            .map_err(|r| r.failure),
                    ),
                ];
                sender.send(outcomes).unwrap();
            })
            .unwrap();
        let outcomes = receiver
            .recv_timeout(deadline(len))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        reader.join().unwrap();
        for outcome in outcomes {
            assert!(
                matches!(outcome, None | Some(StripFailure::TooDeep)),
                "{name}: {outcome:?}"
            );
        }
    }
}
