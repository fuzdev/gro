//! The web extensions' scripts the runtime can load, read as text, and the
//! ops each reads: what holds [`WEB_OPS`] and [`WEB_CLASSES`] to the scripts
//! in both directions.
//!
//! A script of `deno_web` reads its ops once, when it loads, by destructuring
//! `core.ops`, so a name it reads that the runtime doesn't register is
//! `undefined` there and fails only where the script calls it. The walk
//! ([`loadable`]) starts from the scripts gro's own sources load (the
//! bootstrap and the fetch classes) and follows every script a walked one
//! names, at its top level (the snapshot then holds it) or inside a function
//! (a residual script, loaded when the function first runs). A builtin's
//! backing script loads none and reads one of the host's functions, which `template.rs`
//! holds byte for byte.

use std::collections::BTreeMap;

use deno_core::ExtensionFileSourceCode;

use super::{WEB_CLASSES, WEB_OPS, declared_extensions};

/// The bootstrap's source.
const BOOTSTRAP: &str = include_str!("../../js/bootstrap.js");

/// The fetch classes' source, which a run loads at their first use.
const FETCH_CLASSES: &str = include_str!("../../js/fetch_classes.js");

/// Every source of gro's that loads web scripts, where the walk starts: its
/// extension's modules, the bootstrap among them, and the fetch classes'.
fn gro_sources() -> Vec<String> {
    declared_extensions(Some(crate::test_support::web_scripts()))
        .iter()
        .filter(|extension| extension.name == "gro")
        .flat_map(|extension| {
            let files = extension.esm_files.iter();
            files.chain(extension.lazy_loaded_js_files.iter())
        })
        .map(|file| file.load().unwrap().as_str().to_owned())
        .chain([FETCH_CLASSES.to_owned()])
        .collect()
}

/// The scripts of `deno_web`'s a web script names and no run loads: the
/// bootstrap's loader answers for the first with gro's own `structuredClone`,
/// and for the message ports' with a function that does nothing.
const ANSWERED: [&str; 2] = [
    "ext:deno_web/02_structured_clone.js",
    "ext:deno_web/13_message_port.js",
];

/// The `ext:` specifiers `source` writes as string literals.
fn ext_literals(source: &str) -> Vec<&str> {
    let mut literals = Vec::new();
    for quote in ['"', '\''] {
        let mut rest = source;
        while let Some(start) = rest.find(&format!("{quote}ext:")) {
            let literal = &rest[start + 1..];
            let end = literal.find(quote).unwrap();
            literals.push(&literal[..end]);
            rest = &literal[end..];
        }
    }
    literals
}

/// Every lazy script the web extensions declare, by specifier, with its
/// file on the build machine.
fn declared_scripts() -> BTreeMap<&'static str, &'static str> {
    declared_extensions(Some(crate::test_support::web_scripts()))
        .iter()
        .filter(|extension| extension.name != "gro")
        .flat_map(|extension| extension.lazy_loaded_js_files.iter())
        .map(|file| match file.code {
            ExtensionFileSourceCode::LoadedFromFsDuringSnapshot(path) => (file.specifier, path),
            _ => panic!("{} isn't read from its crate's path", file.specifier),
        })
        .collect()
}

/// The source of each script of the web extensions the runtime can load, by
/// specifier, [`ANSWERED`] left out.
pub fn loadable() -> BTreeMap<&'static str, String> {
    let declared = declared_scripts();
    let web: Vec<String> = declared_extensions(Some(crate::test_support::web_scripts()))
        .iter()
        .filter(|extension| extension.name != "gro")
        .map(|extension| format!("ext:{}/", extension.name))
        .collect();
    let mut loadable = BTreeMap::new();
    let mut named: Vec<String> = gro_sources()
        .iter()
        .flat_map(|source| ext_literals(source))
        .map(ToOwned::to_owned)
        .collect();
    while let Some(specifier) = named.pop() {
        if ANSWERED.contains(&specifier.as_str())
            || !web.iter().any(|prefix| specifier.starts_with(prefix))
        {
            continue;
        }
        let (specifier, path) = declared
            .get_key_value(specifier.as_str())
            .unwrap_or_else(|| panic!("{specifier} is named and not declared"));
        if loadable.contains_key(specifier) {
            continue;
        }
        let source = std::fs::read_to_string(path).unwrap();
        named.extend(ext_literals(&source).into_iter().map(ToOwned::to_owned));
        loadable.insert(*specifier, source);
    }
    loadable
}

/// Whether `line` is a comment's and nothing else: a line comment, or a
/// line of a block comment written with a leading `*` on each line, as
/// these scripts write them, with no code after the comment's end, which
/// is read as the code it is.
fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    if line.starts_with("//") {
        return true;
    }
    let in_block = line.starts_with("/*") || line.starts_with('*');
    in_block
        && line
            .rfind("*/")
            .is_none_or(|end| line[end + 2..].trim().is_empty())
}

/// Whether `line` holds `word` as a whole identifier.
fn holds_word(line: &str, word: &str) -> bool {
    let is_identifier = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    line.match_indices(word).any(|(at, _)| {
        !line[..at].ends_with(is_identifier) && !line[at + word.len()..].starts_with(is_identifier)
    })
}

/// The names `source` reads from `core.ops`, each by destructuring it in a
/// statement that ends `} = core.ops;`, a line comment among the names
/// passed over.
///
/// # Panics
///
/// Panics when a line outside a comment names `ops` any other way (a member
/// read, an alias, a computed key), which this reader can't follow.
pub fn core_ops_reads<'a>(specifier: &str, source: &'a str) -> Vec<&'a str> {
    const READ: &str = "} = core.ops;";
    for line in source.lines() {
        assert!(
            is_comment(line) || !holds_word(line, "ops") || line.trim_end().ends_with(READ),
            "{specifier} names `ops` outside a destructuring of `core.ops`: {line}"
        );
    }
    let mut reads = Vec::new();
    let mut rest = source;
    while let Some(end) = rest.find(READ) {
        let start = rest[..end].rfind('{').unwrap();
        reads.extend(
            rest[start + 1..end]
                .lines()
                .map(|line| line.split("//").next().unwrap_or_default())
                .flat_map(|line| line.split(','))
                .map(|property| property.split(':').next().unwrap_or_default().trim())
                .filter(|name| !name.is_empty()),
        );
        rest = &rest[end + READ.len()..];
    }
    reads
}

/// Every name a web extension's script the runtime can load reads from
/// `core.ops`, with the scripts that read it.
pub fn loadable_reads() -> BTreeMap<String, Vec<&'static str>> {
    let mut reads: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    let web = loadable();
    let web = web
        .iter()
        .map(|(specifier, source)| (*specifier, source.as_str()));
    for (specifier, source) in web {
        for name in core_ops_reads(specifier, source) {
            reads.entry(name.to_owned()).or_default().push(specifier);
        }
    }
    reads
}

/// The walk starts from every source of gro's, the bootstrap among them,
/// and reaches more than they name: a script another loads.
#[test]
fn the_walk_follows_the_scripts_a_script_names() {
    let sources = gro_sources();
    assert!(sources.iter().any(|source| source == BOOTSTRAP));
    let loadable = loadable();
    for specifier in [
        "ext:deno_web/01_console.js",
        "ext:deno_web/00_infra.js",
        "ext:deno_web/06_streams.js",
    ] {
        assert!(loadable.contains_key(specifier), "{specifier}");
    }
    assert!(!BOOTSTRAP.contains("00_infra.js"));
    // named by a script a run loads, and by the bootstrap, to answer for it
    for (specifier, name) in ANSWERED.iter().zip(["STRUCTURED_CLONE", "MESSAGE_PORT"]) {
        assert!(loadable["ext:deno_web/06_streams.js"].contains(specifier));
        assert!(BOOTSTRAP.contains(&format!("{name} = '{specifier}'")));
    }
}

/// What each web script takes from one of [`ANSWERED`] is what the
/// bootstrap's loader answers with, but for `MessagePort`'s prototype, which
/// only a `MessageEvent` reads, no global of gro's: a script that takes
/// anything else gets `undefined`, and fails only where it's used.
#[test]
fn the_answered_scripts_are_asked_for_what_the_loader_answers() {
    let mut taken = Vec::new();
    for (script, source) in &loadable() {
        let source: String = source.split_whitespace().collect();
        for specifier in ANSWERED {
            for (at, literal) in source.match_indices(&format!("\"{specifier}\"")) {
                let after = source[at + literal.len()..].split(';').next().unwrap();
                let member = after.trim_start_matches([',', ')', '.']);
                let name = if member.is_empty() {
                    let before = source[..at].strip_suffix("}=core.loadExtScript(").unwrap();
                    before.rsplit("const{").next().unwrap()
                } else {
                    member
                };
                taken.push(format!("{script} {specifier} {name}").replace("ext:deno_web/", ""));
            }
        }
    }
    assert_eq!(
        taken,
        [
            "00_url.js 13_message_port.js markNotSerializable",
            "02_event.js 13_message_port.js MessagePortPrototype",
            "06_streams.js 02_structured_clone.js structuredClone",
            "06_streams.js 13_message_port.js markNotSerializable",
            "15_performance.js 02_structured_clone.js structuredClone",
        ]
    );
}

/// The web scripts the runtime declares (`deno_web`'s from
/// `crate::snapshot::DENO_WEB_SCRIPTS`) are the ones the walk reaches, and
/// a script loads another only by naming it as a literal, so the runtime
/// declares every script a run can load and no other: the build caches
/// each it declares (`crate::code_cache::scripts::is_cached`).
#[test]
fn the_declared_scripts_are_the_ones_a_run_can_load() {
    const LOAD: &str = "loadExtScript(";
    let loadable = loadable();
    let specifiers: Vec<&str> = loadable.keys().copied().collect();
    let declared: Vec<&str> = declared_scripts().keys().copied().collect();
    assert_eq!(specifiers, declared);
    for specifier in &specifiers {
        assert!(
            crate::code_cache::scripts::is_cached(specifier),
            "{specifier}"
        );
    }
    for (specifier, source) in &loadable {
        for (at, _) in source.match_indices(LOAD) {
            let argument = source[at + LOAD.len()..].trim_start();
            assert!(
                argument.starts_with(['"', '\'']),
                "{specifier} loads a script it doesn't name: {}",
                &argument[..argument.len().min(40)]
            );
        }
    }
}

/// The reader takes each destructured name, a renamed one by the name it
/// reads, and refuses any other use of `ops`.
#[test]
fn the_reader_takes_destructured_names_and_refuses_other_reads() {
    let source = "const { core } = __bootstrap;
const {
  op_a,
  // a comment among the names, with a comma
  Class: Renamed, // and one after a name
} = core.ops;
// the ops a comment names are no read
const { op_b } = core.ops;
";
    assert_eq!(core_ops_reads("x", source), ["op_a", "Class", "op_b"]);
    for other in [
        "core.ops.op_a();",
        "const ops = core.ops;",
        "const { ops } = core;",
        "core.ops[name]();",
        "/* a comment first */ core.ops.op_a();",
        "*/ core.ops.op_a();",
    ] {
        let read = std::panic::catch_unwind(|| core_ops_reads("x", other).len());
        assert!(read.is_err(), "{other}");
    }
    assert!(core_ops_reads("x", "defineEnumerableProps(Event, props);").is_empty());
}

/// The kept lists are the scripts' reads, in both directions: every name a
/// loadable script reads from `core.ops` is registered, the web extensions'
/// by being on [`WEB_OPS`] or [`WEB_CLASSES`], and every name on those is
/// one a loadable script reads. So an op a script comes to read fails here
/// until it's kept, and a kept op nothing reads any more until it's dropped.
#[test]
fn the_kept_web_ops_are_the_ones_a_loadable_script_reads() {
    let reads = loadable_reads();
    let registered: Vec<&str> = include_str!("../../tests/op_names.txt").lines().collect();
    let declared: Vec<&str> = declared_extensions(Some(crate::test_support::web_scripts()))
        .iter()
        .filter(|extension| extension.name != "gro")
        .flat_map(|extension| {
            let classes = extension.objects.iter().map(|class| class.name.0);
            classes.chain(extension.ops.iter().map(|op| op.name))
        })
        .collect();
    let is_kept = |name: &str| WEB_OPS.contains(&name) || WEB_CLASSES.contains(&name);
    for (name, scripts) in &reads {
        if declared.contains(&name.as_str()) {
            assert!(is_kept(name), "{scripts:?} read {name}, which isn't kept");
        } else {
            assert!(
                registered.contains(&name.as_str()),
                "{scripts:?} read {name}, which no extension registers"
            );
        }
    }
    for name in WEB_OPS.iter().chain(&WEB_CLASSES) {
        assert!(
            reads.contains_key(*name),
            "{name} is kept, and no loadable script reads it"
        );
    }
}

/// Every op and class the web extensions declare and the runtime drops,
/// pinned in `tests/dropped_op_names.txt` as the registered ones are in
/// `tests/op_names.txt`, a class by its constructor and its methods: a
/// `deno_web` upgrade that adds an op or a class adds it here, since it's on
/// neither kept list, and fails until it's reviewed. One a loadable script
/// reads then joins the kept list (the test above fails until it does), and
/// `REFUSED_OPS` too when it compiles code, imports, or reads the clock or
/// randomness; one no script reads stays dropped, which no list of refusals
/// names, since eval refuses only ops the runtime registers. To accept a
/// change deliberately, write the list the assertion prints over the file,
/// one name a line.
#[test]
fn the_dropped_web_ops_are_pinned() {
    let mut dropped: Vec<&str> = Vec::new();
    for extension in declared_extensions(Some(crate::test_support::web_scripts())) {
        if extension.name == "gro" {
            continue;
        }
        for class in extension.objects.iter() {
            if !WEB_CLASSES.contains(&class.name.0) {
                // the runtime lists a constructor by its class's name
                dropped.extend(class.constructor.map(|_| class.name.0));
                let methods = class.methods.iter().chain(class.static_methods);
                dropped.extend(methods.map(|op| op.name));
            }
        }
        let ops = extension.ops.iter().map(|op| op.name);
        dropped.extend(ops.filter(|name| !WEB_OPS.contains(name)));
    }
    let mut listed = dropped.join("\n");
    listed.push('\n');
    assert_eq!(
        listed,
        include_str!("../../tests/dropped_op_names.txt"),
        "the dropped ops differ from tests/dropped_op_names.txt; update it only if the change \
         is deliberate (see this test's doc)"
    );
}
