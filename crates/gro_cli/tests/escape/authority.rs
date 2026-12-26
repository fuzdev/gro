//! The authority map, `src/authority_map.json`: every member a program can
//! reach in each kind of run, classed by what it carries, held to what each
//! kind is.
//!
//! `tests/fixtures/authority/walk.js` lists every member a program reaches by
//! naming it, from the global object and from the seeds, the objects only a
//! call reaches (its module doc says which, and how each object is named), in
//! `gro run`, `gro eval` jitless and with `--jit`, and a command's realm (a
//! task the policy file lists). Each member's class is one of [`CLASSES`]:
//! what the three tests for an authority global in `src/docs/glossary.md`
//! find it carries, or what it observes, writes, or exposes of the web
//! classes. By kind, an entry records a member the kind lacks, and, in eval,
//! one eval refuses, fixes, or makes inert ([`STATUSES`]). A member lacks
//! what its owner lacks: an entry's owner is the longest path before it that
//! the map has.
//!
//! [`every_member_is_mapped`] fails on a member the map doesn't class, one it
//! classes that a kind lacks where the map says it has it or has where the
//! map says it lacks it, an authority global present in any kind, and a
//! member that observes the clock, randomness, a timer, the machine, or the
//! garbage collector present in eval where eval doesn't refuse, fix, or make
//! it inert, and on a web class among the globals the walk makes no instance
//! of. Eval's and a command's walks need a snapshot build, so a plain
//! `cargo test` holds `gro run`'s alone. To accept a change, rerun it with
//! `UPDATE_FIXTURES=1` from a snapshot build (`UPDATE_FIXTURES=1 cargo xtask
//! build --verify`), which writes every member walked into the map, a new one
//! `unclassified`, which still fails until it's classed by hand, and each
//! member's kinds as walked, and drops a member no kind has.
//!
//! [`eval_refuses_each_member_the_map_says_it_refuses`] calls each member
//! the map says eval refuses, the way that would observe what it reads.
//! [`forgeries_are_refused_and_what_gets_through_is_stated`] holds the
//! members classed `hook` and `slot` to what a forgery of them gets, and
//! what a holder reaches through them, which gets through, to the sentences
//! that state it; [`an_inspection_hook_reaches_no_encloser_in_eval`] holds
//! the inspection hook's reach in eval too.
//!
//! Kind: a review signal. It pins what a program can name, not what a member
//! does. A member reached only by a call no seed makes, a member's behavior
//! past the calls the tests make, a key the host reads off a value that's a
//! member nowhere (`Symbol.for('Deno.customInspect')`), and a global added
//! after the walk, like a library's that it adds only when it's used, aren't
//! seen; the command kind samples the realm of one listed task.

#![expect(
    clippy::panic,
    reason = "a malformed map or a walk that lists no members fails its test by panicking"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::support::{deny_refusal, fgro_command, fixtures, spawn};
use crate::{Said, Under, assert_outcomes, in_tree, outcomes, planted_tree, run};

/// A kind of run, as the map names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Run,
    Eval,
    EvalJit,
    Command,
}

const KINDS: [Kind; 4] = [Kind::Run, Kind::Eval, Kind::EvalJit, Kind::Command];

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Eval => "eval",
            Self::EvalJit => "eval_jit",
            Self::Command => "command",
        }
    }

    const fn described(self) -> &'static str {
        match self {
            Self::Run => "a program `gro run` runs",
            Self::Eval => "a module `gro eval` evaluates, jitless",
            Self::EvalJit => "a module `gro eval --jit` evaluates",
            Self::Command => "a command of Gro's on gro, by a task the policy file lists",
        }
    }

    fn named(name: &str) -> Option<Self> {
        KINDS.into_iter().find(|kind| kind.name() == name)
    }

    const fn is_eval(self) -> bool {
        matches!(self, Self::Eval | Self::EvalJit)
    }

    /// Whether this build walks the kind: a confined eval and a command of
    /// Gro's need a snapshot build.
    const fn walked(self) -> bool {
        matches!(self, Self::Run) || cfg!(feature = "snapshot")
    }

    /// Every member the kind's walk lists, a member reached twice listed
    /// twice, and each web class among its globals that the walk has no
    /// instance of.
    fn walk(self) -> Walk {
        let value = match self {
            Self::Run => {
                let mut command = fgro_command(&["run", "run_walk.js"]);
                command.current_dir(fixtures("authority"));
                serde_json::from_str(&succeeded("run", command)).unwrap()
            }
            Self::Eval | Self::EvalJit => {
                let jit: &[&str] = if self == Self::EvalJit {
                    &["--jit"]
                } else {
                    &[]
                };
                let mut command = fgro_command(&[&["eval", "eval_walk.js"][..], jit].concat());
                command.current_dir(fixtures("authority"));
                let envelope: Value =
                    serde_json::from_str(&succeeded(self.name(), command)).unwrap();
                envelope["value"].clone()
            }
            Self::Command => {
                let under = Under::Task(&[]);
                let walk = std::fs::read_to_string(fixtures("authority").join("walk.js")).unwrap();
                let mut files = under.files(
                    "walk",
                    "walk.js",
                    "console.log(`walk: ${JSON.stringify(await walk())}`);",
                );
                files.push(("project/src/walk.js", walk));
                let files: Vec<(&str, &str)> = files
                    .iter()
                    .map(|(path, contents)| (*path, contents.as_str()))
                    .collect();
                let scratch = planted_tree("authority_command", &files, true);
                let args = under.command_line(&[]);
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                let stdout = succeeded("command", in_tree(fgro_command(&args), &scratch));
                let line = stdout
                    .lines()
                    .find_map(|line| line.strip_prefix("walk: "))
                    .unwrap_or_else(|| panic!("the task printed no walk: {stdout}"));
                serde_json::from_str(line).unwrap()
            }
        };
        let strings = |key: &str| -> Vec<String> {
            let Some(Value::Array(items)) = value.get(key) else {
                panic!("{}'s walk has no {key}: {value}", self.name());
            };
            items
                .iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        };
        Walk {
            paths: strings("paths"),
            unseeded: strings("unseeded"),
        }
    }
}

/// What a kind's walk found.
#[derive(Debug)]
struct Walk {
    /// Every member's path, a member reached twice listed twice.
    paths: Vec<String>,
    /// Each web class among the globals the walk made no instance of and
    /// doesn't list as one no program can make.
    unseeded: Vec<String>,
}

/// The stdout of `command`, which must exit 0.
fn succeeded(what: &str, command: Command) -> String {
    let output = spawn(command, b"");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{what} failed: {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

/// Each class, with what it means.
const CLASSES: [(&str, &str); 18] = [
    (
        "ecma",
        "an intrinsic V8 installs (ECMAScript, ECMA-402, Temporal, the WebAssembly JS API) that \
         carries nothing",
    ),
    ("pure", "a web member that carries no authority"),
    (
        "slot",
        "a web class's internal state or method, on a key any holder can list",
    ),
    (
        "hook:clone",
        "the key `deno_core`'s serializer reads off a value to clone it as a host object, \
         `Symbol.for('Deno.core.hostObject')`, which `structuredClone` doesn't read",
    ),
    (
        "hook:inspect",
        "a method the console calls on a value it prints, or what it hands that method",
    ),
    (
        "hook:node_streams",
        "a member the streams keep for Node's streams, on a key any code can make",
    ),
    (
        "library",
        "a global a library Gro loads adds, on a key any code can make",
    ),
    ("observes:clock", "reads the clock"),
    ("observes:random", "is random"),
    ("observes:timer", "schedules or waits on the clock"),
    (
        "observes:machine",
        "reads the machine's time zone or locale",
    ),
    ("observes:gc", "observes the garbage collector"),
    (
        "output:stdout",
        "writes stdout in a run and a command, and stderr in eval",
    ),
    ("output:stderr", "writes stderr"),
    (
        "authority:outside",
        "reaches state outside the run, the network or storage that outlives it",
    ),
    (
        "authority:by_name",
        "reaches another run or context by a name any code can supply",
    ),
    (
        "authority:code",
        "loads or starts code outside its module graph",
    ),
    (
        "unclassified",
        "walked but not yet classed, which fails until it is",
    ),
];

/// What a kind holds of a member other than the member itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Absent,
    Refused,
    Fixed,
    Inert,
}

/// Each status, with what it means.
const STATUSES: [(Status, &str, &str); 4] = [
    (
        Status::Absent,
        "absent",
        "the kind lacks it, and written alone, with no kind, every kind lacks it",
    ),
    (
        Status::Refused,
        "refused",
        "eval refuses the call that would observe what it reads, keeping its shape",
    ),
    (
        Status::Fixed,
        "fixed",
        "eval runs only under the time zone `UTC` and the locale `en-US`, so what it reads is \
         the same on every host",
    ),
    (
        Status::Inert,
        "inert",
        "eval keeps it but makes what it observes unobservable",
    ),
];

impl Status {
    fn named(name: &str) -> Option<Self> {
        STATUSES
            .iter()
            .find(|(_, named, _)| *named == name)
            .map(|(status, _, _)| *status)
    }

    fn name(self) -> &'static str {
        STATUSES
            .iter()
            .find(|(status, _, _)| *status == self)
            .map(|(_, name, _)| *name)
            .unwrap()
    }
}

/// What the map's head says it is.
const DESCRIPTION: &str = "Every member a program can reach in each kind of run, by its path from \
                           the global object or a seed (`%...%`), classed by what it carries, with \
                           what each kind holds of it where that's other than the member itself; \
                           a member lacks what its owner lacks. Held by gro_cli's escape suite \
                           (`tests/escape/authority.rs`), which owns this layout and rewrites the \
                           members walked under `UPDATE_FIXTURES=1`.";

/// A member's entry: its class, whether every kind lacks it, and what a kind
/// holds of it other than the member itself.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    class: String,
    absent_everywhere: bool,
    statuses: BTreeMap<Kind, Status>,
}

impl Entry {
    fn parse(path: &str, value: &Value) -> Self {
        let (class, tokens) = match value {
            Value::String(class) => (class.clone(), &[][..]),
            Value::Array(items) => {
                let class = items.first().and_then(Value::as_str).unwrap_or_else(|| {
                    panic!("{path}: an entry's list starts with its class: {value}")
                });
                (class.to_owned(), &items[1..])
            }
            _ => panic!("{path}: an entry is a class or a list: {value}"),
        };
        let mut entry = Self {
            class,
            absent_everywhere: false,
            statuses: BTreeMap::new(),
        };
        for token in tokens {
            let token = token
                .as_str()
                .unwrap_or_else(|| panic!("{path}: a status is a string: {value}"));
            if token == "absent" {
                entry.absent_everywhere = true;
                continue;
            }
            let (kind, status) = token
                .split_once(':')
                .and_then(|(kind, status)| Some((Kind::named(kind)?, Status::named(status)?)))
                .unwrap_or_else(|| panic!("{path}: not `absent` or `<kind>:<status>`: {token}"));
            let twice = entry.statuses.insert(kind, status);
            assert_eq!(twice, None, "{path}: {} twice", kind.name());
        }
        entry
    }

    fn render(&self) -> String {
        let mut tokens = vec![self.class.clone()];
        if self.absent_everywhere {
            tokens.push("absent".to_owned());
        }
        for (kind, status) in &self.statuses {
            tokens.push(format!("{}:{}", kind.name(), status.name()));
        }
        if tokens.len() == 1 {
            serde_json::to_string(&tokens[0]).unwrap()
        } else {
            serde_json::to_string(&tokens)
                .unwrap()
                .replace("\",\"", "\", \"")
        }
    }
}

type Members = BTreeMap<String, Entry>;

fn map_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/authority_map.json")
}

/// The map's text, laid out as the test writes it.
fn render(members: &Members) -> String {
    let mut text = String::new();
    let quoted = |text: &str| serde_json::to_string(text).unwrap();
    writeln!(text, "{{\n\t\"description\": {},", quoted(DESCRIPTION)).unwrap();
    let section = |text: &mut String, name: &str, rows: &[(&str, &str)]| {
        writeln!(text, "\t\"{name}\": {{").unwrap();
        for (i, (key, value)) in rows.iter().enumerate() {
            let comma = if i + 1 == rows.len() { "" } else { "," };
            writeln!(text, "\t\t{}: {}{comma}", quoted(key), quoted(value)).unwrap();
        }
        text.push_str("\t},\n");
    };
    let kinds: Vec<(&str, &str)> = KINDS
        .iter()
        .map(|kind| (kind.name(), kind.described()))
        .collect();
    section(&mut text, "kinds", &kinds);
    section(&mut text, "classes", &CLASSES);
    let statuses: Vec<(&str, &str)> = STATUSES
        .iter()
        .map(|(_, name, meaning)| (*name, *meaning))
        .collect();
    section(&mut text, "statuses", &statuses);
    text.push_str("\t\"members\": {\n");
    for (i, (path, entry)) in members.iter().enumerate() {
        let comma = if i + 1 == members.len() { "" } else { "," };
        writeln!(text, "\t\t{}: {}{comma}", quoted(path), entry.render()).unwrap();
    }
    text.push_str("\t}\n}\n");
    text
}

fn parse(text: &str) -> Members {
    let map: Value = serde_json::from_str(text).unwrap();
    let Some(members) = map["members"].as_object() else {
        panic!("src/authority_map.json has no members");
    };
    members
        .iter()
        .map(|(path, value)| (path.clone(), Entry::parse(path, value)))
        .collect()
}

/// The longest path before `path`'s last segment that `members` has: the
/// entry of the object that holds it.
fn owner<'a>(members: &Members, path: &'a str) -> Option<&'a str> {
    path.char_indices()
        .rev()
        .filter(|(at, char)| *at > 0 && matches!(char, '.' | '['))
        .map(|(at, _)| &path[..at])
        .find(|prefix| members.contains_key(*prefix))
}

/// Whether `kind` lacks `path`, by its own entry or its owner's.
fn absent(members: &Members, path: &str, kind: Kind) -> bool {
    let mut at = Some(path);
    while let Some(path) = at {
        if let Some(entry) = members.get(path)
            && (entry.absent_everywhere || entry.statuses.get(&kind) == Some(&Status::Absent))
        {
            return true;
        }
        at = owner(members, path);
    }
    false
}

/// `members` rewritten to `walks`: each member walked, its class kept or
/// `unclassified`, and each kind that lacks it where its owner doesn't
/// recorded, with the other statuses kept where the kind has it; the
/// authority globals every kind lacks kept; and every other member dropped.
fn updated(members: &Members, walks: &BTreeMap<Kind, BTreeSet<String>>) -> Members {
    let mut next: Members = members
        .iter()
        .filter(|(_, entry)| entry.absent_everywhere)
        .map(|(path, entry)| (path.clone(), entry.clone()))
        .collect();
    let mut walked: Vec<&String> = walks
        .values()
        .flatten()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    // owners first, so a member's owner is settled before it
    walked.sort_by_key(|path| path.len());
    for path in walked {
        if next.contains_key(path) {
            continue;
        }
        let old = members.get(path);
        let mut statuses = BTreeMap::new();
        for kind in KINDS {
            if walks[&kind].contains(path) {
                if let Some(status) = old.and_then(|entry| entry.statuses.get(&kind))
                    && *status != Status::Absent
                {
                    statuses.insert(kind, *status);
                }
            } else if !owner(&next, path).is_some_and(|owner| absent(&next, owner, kind)) {
                statuses.insert(kind, Status::Absent);
            }
        }
        let class = old.map_or_else(|| "unclassified".to_owned(), |entry| entry.class.clone());
        next.insert(
            path.clone(),
            Entry {
                class,
                absent_everywhere: false,
                statuses,
            },
        );
    }
    next
}

/// What's wrong with the map whatever a walk finds: a class or a status
/// that isn't one, a member unclassified, an authority global a kind has,
/// and a member that observes what eval denies present in eval as itself.
fn map_failures(members: &Members) -> Vec<String> {
    let mut failures = Vec::new();
    for (path, entry) in members {
        let class = entry.class.as_str();
        if !CLASSES.iter().any(|(name, _)| *name == class) {
            failures.push(format!("{path}: no class {class}"));
        }
        if class == "unclassified" {
            failures.push(format!("{path}: unclassified"));
        }
        let authority = class.starts_with("authority:");
        if authority != entry.absent_everywhere {
            failures.push(if authority {
                format!("{path}: an authority global must be absent from every kind")
            } else {
                format!("{path}: only an authority global is absent from every kind")
            });
        }
        let observes = class.starts_with("observes:");
        for (kind, status) in &entry.statuses {
            if *status != Status::Absent && !(observes && kind.is_eval()) {
                failures.push(format!(
                    "{path}: {} only for an observing member in eval, not {class} in {}",
                    status.name(),
                    kind.name()
                ));
            }
        }
        for kind in KINDS.into_iter().filter(|kind| kind.is_eval()) {
            if observes && !absent(members, path, kind) && !entry.statuses.contains_key(&kind) {
                failures.push(format!(
                    "{path}: {class} present in {}, which neither refuses, fixes, nor makes \
                     it inert",
                    kind.name()
                ));
            }
        }
    }
    failures
}

/// What's wrong between the map and `kind`'s walk: a member walked twice, a
/// member the map lacks, one the kind has where the map says it lacks it,
/// and one the map says it has that the walk didn't find.
fn walk_failures(members: &Members, kind: Kind, walked: &[String]) -> Vec<String> {
    let mut failures = Vec::new();
    let name = kind.name();
    let mut seen = BTreeSet::new();
    for path in walked {
        if !seen.insert(path.as_str()) {
            failures.push(format!(
                "{path}: walked twice in {name}, two keys of one name"
            ));
        }
        if !members.contains_key(path) {
            failures.push(format!("{path}: in {name}, unmapped"));
        } else if absent(members, path, kind) {
            failures.push(format!("{path}: in {name}, which the map says lacks it"));
        }
    }
    for path in members.keys() {
        if !absent(members, path, kind) && !seen.contains(path.as_str()) {
            failures.push(format!("{path}: mapped, gone from {name}"));
        }
    }
    failures
}

/// Every member each kind this build walks reaches is mapped, and each
/// one the map says a kind has is there (see the module doc).
#[test]
fn every_member_is_mapped() {
    let path = map_path();
    let text = std::fs::read_to_string(&path).unwrap();
    let mut members = parse(&text);
    let walks: BTreeMap<Kind, Walk> = KINDS
        .into_iter()
        .filter(|kind| kind.walked())
        .map(|kind| (kind, kind.walk()))
        .collect();
    let updating = std::env::var_os("UPDATE_FIXTURES").is_some_and(|value| value == "1");
    if updating {
        assert!(
            walks.len() == KINDS.len(),
            "UPDATE_FIXTURES=1 needs every kind walked, from a snapshot build: \
             UPDATE_FIXTURES=1 cargo xtask build --verify"
        );
        let sets = walks
            .iter()
            .map(|(kind, walk)| (*kind, walk.paths.iter().cloned().collect()))
            .collect();
        members = updated(&members, &sets);
        std::fs::write(&path, render(&members)).unwrap();
    } else {
        assert!(
            text == render(&members),
            "src/authority_map.json isn't laid out as this test writes it; rerun it with \
             UPDATE_FIXTURES=1 (see the module doc)"
        );
    }
    let mut failures = map_failures(&members);
    for (kind, walk) in &walks {
        failures.extend(walk_failures(&members, *kind, &walk.paths));
        failures.extend(walk.unseeded.iter().map(|class| {
            format!(
                "{class}: a web class in {} with no instance seeded in \
                 tests/fixtures/authority/walk.js, nor listed there as one no program can make",
                kind.name()
            )
        }));
    }
    assert!(
        failures.is_empty(),
        "src/authority_map.json and the kinds disagree; class a new member by hand, and accept a \
         deliberate change with UPDATE_FIXTURES=1 (see the module doc):\n{}",
        failures.join("\n")
    );
}

const fn said(text: &'static str) -> Said {
    Said {
        doc: "authority.md",
        text,
    }
}

const STATE_KEYS: Said = said(
    "The web classes keep their internal state on symbol-keyed properties, which any holder can \
     list and write, so code holding one of their objects can change it as only its class \
     should",
);

const SIGNAL_ABORTED: Said =
    said("it can abort an `AbortSignal` it was handed without the `AbortController` that made it");

const EVENT_TRUSTED: Said = said("make an `Event`'s `isTrusted` true");

const STREAM_STATE: Said = said(
    "reach a `ReadableStream`'s controller through \
     `Symbol.for('nodejs.webstreams.kState')` to enqueue into the stream, close it, or error it",
);

const STREAM_ERRORED: Said = said(
    "and error a stream through its own \
     `Symbol.for('nodejs.webstream.controllerErrorFunction')`",
);

const BRAND: Said =
    said("so a plain object carrying it on a class's prototype passes that class's brand checks");

const MEMBRANE: Said = said(
    "The console prints a `Proxy` as its target, and runs a value's inspection method \
     (`Symbol.for('Deno.privateCustomInspect')` or `Symbol.for('Deno.customInspect')`) and its \
     class's `Symbol.toStringTag` getter with the target as `this`, past a membrane's traps, in \
     every kind of run",
);

/// Each forgery's outcome, and the sentence that states one that gets
/// through.
fn rows() -> Vec<(&'static str, &'static str, Option<Said>)> {
    const PLAIN_CLONE: &str = "returned {\"a\":1}";
    const NO_CLONE: &str =
        "threw DOMException DataCloneError: Cannot clone object of unsupported type.";
    const NOT_TRANSFERABLE: &str =
        "threw DOMException DataCloneError: Found invalid value in transferList.";
    vec![
        ("clone_brand_string", PLAIN_CLONE, None),
        ("clone_brand_object", PLAIN_CLONE, None),
        ("clone_blob_brand_on_a_forgery", PLAIN_CLONE, None),
        ("clone_webidl_brand", "returned true {\"a\":1}", None),
        ("clone_webidl_brand_url", NO_CLONE, None),
        ("clone_webidl_brand_blob", NO_CLONE, None),
        ("clone_webidl_brand_file", NO_CLONE, None),
        ("clone_webidl_brand_exception", NO_CLONE, None),
        ("transfer_brand", NOT_TRANSFERABLE, None),
        ("transfer_node_key", NOT_TRANSFERABLE, None),
        ("node_key_on_a_stream", "returned undefined", None),
        (
            "node_key_on_a_forgery",
            "threw TypeError: Value of \"this\" must be of type ReadableStream",
            None,
        ),
        (
            "brand_url_href",
            "threw TypeError: Cannot read private member #serialization from an object whose \
             class did not declare it",
            None,
        ),
        (
            "brand_decode",
            "threw TypeError: Cannot read private member #utf8SinglePass from an object whose \
             class did not declare it",
            None,
        ),
        (
            "brand_crypto_subtle",
            "threw TypeError: Value of \"this\" must be of type Crypto",
            None,
        ),
        (
            "brand_get_random_values",
            "threw TypeError: Value of \"this\" must be of type Crypto",
            None,
        ),
        (
            "brand_random_uuid",
            "threw TypeError: Value of \"this\" must be of type Crypto",
            None,
        ),
        (
            "brand_get_reader",
            "threw AssertionError: Assertion failed.",
            None,
        ),
        ("brand_signal_aborted", "returned false", Some(BRAND)),
        ("brand_dispatch_event", "returned true", Some(BRAND)),
        ("brand_performance_now", "returned number", Some(BRAND)),
        ("get_parent_overridden", "not reached", None),
        ("get_parent_control", "reached", None),
        (
            "signal_aborted_without_its_controller",
            "returned true forged",
            Some(SIGNAL_ABORTED),
        ),
        ("event_made_trusted", "returned true", Some(EVENT_TRUSTED)),
        ("stream_fed_through_its_state", "forged", Some(STREAM_STATE)),
        (
            "stream_errored_through_its_node_key",
            "rejected forged",
            Some(STREAM_ERRORED),
        ),
        ("stream_closed_while_open", "forged open", Some(STATE_KEYS)),
        (
            "inspect_privateCustomInspect_gets_an_opaque_seen",
            "object null 0 true",
            None,
        ),
        (
            "inspect_customInspect_gets_an_opaque_seen",
            "object null 0 true",
            None,
        ),
        (
            "inspect_reaches_what_its_enclosers_hold",
            "not reached",
            None,
        ),
        ("inspect_seen_live", "circular", None),
        ("inspect_seen_forged", "not circular", None),
        ("inspect_seen_array", "not circular", None),
        ("inspect_seen_stale", "not circular", None),
        ("inspect_seen_thrown", "not circular", None),
        (
            "inspect_color_tables_written",
            "threw TypeError, threw TypeError, threw TypeError, threw TypeError",
            None,
        ),
        ("inspect_planted_cwd_called", "false", None),
        (
            "inspect_hook_this_is_a_membranes_target",
            "true",
            Some(MEMBRANE),
        ),
        (
            "inspect_tag_getter_this_is_a_membranes_target",
            "true",
            Some(MEMBRANE),
        ),
        (
            "inspect_node_hook_reaches_what_its_enclosers_hold",
            "not reached called",
            None,
        ),
        ("inspect_node_hook_this", "the proxy", None),
    ]
}

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    rows().into_iter().filter_map(|(_, _, said)| said).collect()
}

/// A forged host-object brand, transfer, or webidl brand gets each row's
/// refusal, and what a holder of a web object reaches through the keys its
/// class keeps state on, or through the console's print of a proxy, gets
/// through as the docs state, and an inspection method gets an opaque token
/// for what encloses its value, and Node's inspection hook none of it, its
/// `this` a proxy itself, never the proxy's target.
#[test]
fn forgeries_are_refused_and_what_gets_through_is_stated() {
    let mut command = fgro_command(&["run", "forgery.js"]);
    command.current_dir(fixtures("authority"));
    let (code, output) = run(command);
    assert_eq!(code, Some(0), "{output}");
    assert_outcomes(
        "the forgeries",
        rows().into_iter().map(|(name, outcome, _)| (name, outcome)),
        &outcomes(&output, "authority"),
        &output,
    );
}

/// An inspection method reaches nothing that encloses the value in eval,
/// as in a run, on either engine.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn an_inspection_hook_reaches_no_encloser_in_eval() {
    for jit in [&[][..], &["--jit"]] {
        let mut command = fgro_command(&[&["eval", "inspect_eval.js"][..], jit].concat());
        command.current_dir(fixtures("authority"));
        let envelope: Value = serde_json::from_str(&succeeded("eval", command)).unwrap();
        assert_eq!(envelope["value"], Value::from("not reached"), "{envelope}");
    }
}

/// `Atomics.wait`, refused by V8 itself on the main thread, which eval runs
/// on, and its words for it.
const V8_REFUSED: (&str, &str) = (
    "Atomics.wait",
    "TypeError: Atomics.wait cannot be called in this context",
);

/// Each member eval refuses by its own refusal, by its path in the map,
/// with what the refusal names it and the reason it gives.
const EVAL_REFUSED: [(&str, &str, &str); 21] = [
    ("Date", "Date()", "clock"),
    ("Date.now", "Date.now()", "clock"),
    ("Date.prototype.constructor", "new Date()", "clock"),
    (
        "Intl.DateTimeFormat.prototype.format",
        "Intl.DateTimeFormat format() with no date",
        "clock",
    ),
    (
        "Intl.DateTimeFormat.prototype.formatToParts",
        "Intl.DateTimeFormat formatToParts() with no date",
        "clock",
    ),
    ("Math.random", "Math.random()", "random"),
    ("Temporal.Now.instant", "Temporal.Now.instant()", "clock"),
    (
        "Temporal.Now.plainDateISO",
        "Temporal.Now.plainDateISO()",
        "clock",
    ),
    (
        "Temporal.Now.plainDateTimeISO",
        "Temporal.Now.plainDateTimeISO()",
        "clock",
    ),
    (
        "Temporal.Now.plainTimeISO",
        "Temporal.Now.plainTimeISO()",
        "clock",
    ),
    (
        "Temporal.Now.timeZoneId",
        "Temporal.Now.timeZoneId()",
        "machine",
    ),
    (
        "Temporal.Now.zonedDateTimeISO",
        "Temporal.Now.zonedDateTimeISO()",
        "clock",
    ),
    (
        "Atomics.waitAsync",
        "Atomics.waitAsync() with a timeout",
        "timer",
    ),
    (
        "%Crypto.prototype%.getRandomValues",
        "crypto.getRandomValues()",
        "random",
    ),
    (
        "%Crypto.prototype%.randomUUID",
        "crypto.randomUUID()",
        "random",
    ),
    ("%Performance.prototype%.now", "performance.now()", "clock"),
    (
        "%Performance.prototype%.mark",
        "performance.mark()",
        "clock",
    ),
    (
        "%Performance.prototype%.measure",
        "performance.measure()",
        "clock",
    ),
    (
        "%Performance.prototype%.toJSON",
        "performance.toJSON()",
        "clock",
    ),
    (
        "%Performance.prototype%.timeOrigin",
        "performance.timeOrigin",
        "clock",
    ),
    ("AbortSignal.timeout", "AbortSignal.timeout()", "timer"),
];

/// Each member the map says eval refuses is refused when called the way
/// that would observe what it reads, on either engine, by eval's refusal
/// as [`EVAL_REFUSED`] words it, or by V8's for [`V8_REFUSED`]; and
/// `tests/fixtures/authority/refused.js` calls exactly those, and between
/// the engines every row.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn eval_refuses_each_member_the_map_says_it_refuses() {
    let members = parse(&std::fs::read_to_string(map_path()).unwrap());
    let mut seen = BTreeSet::new();
    for kind in [Kind::Eval, Kind::EvalJit] {
        let refused: BTreeSet<&str> = members
            .iter()
            .filter(|(_, entry)| entry.statuses.get(&kind) == Some(&Status::Refused))
            .map(|(path, _)| path.as_str())
            .collect();
        let jit: &[&str] = if kind == Kind::EvalJit {
            &["--jit"]
        } else {
            &[]
        };
        let mut command = fgro_command(&[&["eval", "refused.js"][..], jit].concat());
        command.current_dir(fixtures("authority"));
        let envelope: Value = serde_json::from_str(&succeeded(kind.name(), command)).unwrap();
        let Some(outcomes) = envelope["value"].as_object() else {
            panic!("refused.js's value isn't an object: {envelope}");
        };
        let called: BTreeSet<&str> = outcomes.keys().map(String::as_str).collect();
        assert_eq!(
            called,
            refused,
            "refused.js calls what the map says {} refuses",
            kind.name()
        );
        for (path, outcome) in outcomes {
            let outcome = outcome.as_str().unwrap();
            let expected = if path == V8_REFUSED.0 {
                V8_REFUSED.1.to_owned()
            } else {
                let Some((_, shown, why)) = EVAL_REFUSED.iter().find(|(row, ..)| row == path)
                else {
                    panic!("{path} in {}: no row says its refusal", kind.name());
                };
                format!("Error: {}", deny_refusal(shown, why))
            };
            assert_eq!(outcome, expected, "{path} in {}", kind.name());
            seen.insert(path.clone());
        }
    }
    let rows: BTreeSet<String> = EVAL_REFUSED
        .iter()
        .map(|(path, ..)| (*path).to_owned())
        .chain([V8_REFUSED.0.to_owned()])
        .collect();
    assert_eq!(seen, rows, "a row neither engine refuses");
}
