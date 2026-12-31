//! Every row of the table first imported in a patched realm
//! (`tests/fixtures/host/patched/`), everything it exports or reaches
//! exercised, with every intrinsic a program can reach a reporting trap.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use gro_runtime::resolver::BUILTINS;
use serde_json::Value;

use crate::support::{Scratch, fgro_command, past_network_note, run_takes_a_proc_grant, spawn};
use crate::{GRANT_ENV, GRANT_NET, GRANT_RUN, fixtures};

/// The exports whose value is the process's own, by builtin, which the
/// patched and plain runs, two processes, show by type: the cases above
/// hold their values.
const PER_PROCESS: [(&str, &str); 1] = [("@fuzdev/gro/pid.ts", "pid")];

/// Property names trapped on the prototypes every value shares, beside the
/// names the builtins' scripts and members have: the ones a promise
/// resolution, a property definition, an iteration, a serialization, and an
/// error read from any object given to them, the options a web class or a
/// clone reads from one, the `prototype` a constructor reads of its
/// `new.target`, and the formatter the host looks up when an error's stack is
/// read. No list can hold every name an intrinsic reads from an object it's
/// given, and nothing can stand beneath `Object.prototype` to catch the rest,
/// so this is the names known to matter, not a proof.
const PROTOCOL_NAMES: [&str; 20] = [
    "then",
    "get",
    "set",
    "value",
    "writable",
    "enumerable",
    "configurable",
    "toJSON",
    "next",
    "done",
    "return",
    "length",
    "name",
    "message",
    "cause",
    "fatal",
    "ignoreBOM",
    "transfer",
    "prototype",
    "prepareStackTrace",
];

/// The indices trapped on the shared prototypes, where a read past an
/// array's end or of a hole lands, and a write of one an object lacks.
const TRAPPED_INDICES: std::ops::Range<u32> = 0..16;

/// The uses of a hostile argument a builtin's function may make, each
/// reviewed, by the function, as the patched realm names its calls, with
/// each use as it reports one: a function that reads, converts, or
/// iterates what it's given runs the giver's code from inside the builtin,
/// so each use is listed here once it's been reviewed, any other fails the
/// test, and so does one listed that no run made.
///
/// Only an error class's constructor and a `fetch` ([`FETCH_USES`]) make
/// any. The constructor converts its kind and its target to strings for its
/// message, and asks its options for a `cause`, as the Node class does. What it runs is the caller's conversions and the caller's
/// options, and a function exported beside it runs none.
const ERROR_CLASS_USES: &[&str] = &[
    // a kind or a target converted to a string
    "proxy.get Symbol(Symbol.toPrimitive)",
    "proxy.get toString",
    "proxy.get valueOf",
    "callable.get Symbol(Symbol.toPrimitive)",
    "callable.get toString",
    "callable.get valueOf",
    "getters.Symbol(Symbol.toPrimitive)",
    "getters.toString",
    "getters.valueOf",
    "string[Symbol.toPrimitive]",
    "array[Symbol.toPrimitive]",
    // the options asked for a `cause`
    "proxy.has cause",
    "callable.has cause",
    "getters.cause",
    "string.cause",
    "array.cause",
];

/// What a `fetch` makes of its arguments, as `new Request` does by `WebIDL`:
/// a URL that's no string is converted to one, and `init` is asked for each
/// member once. All of it runs before the request's host is checked, and the
/// check and the send read the one request it made.
const FETCH_USES: &[&str] = &[
    // the URL converted to a string
    "proxy.get Symbol(Symbol.toPrimitive)",
    "proxy.get toString",
    "proxy.get valueOf",
    "callable.get Symbol(Symbol.toPrimitive)",
    "callable.get toString",
    "callable.get valueOf",
    "getters.Symbol(Symbol.toPrimitive)",
    "getters.toString",
    "getters.valueOf",
    "string[Symbol.toPrimitive]",
    "array[Symbol.toPrimitive]",
    // the members of `init`
    "proxy.get body",
    "proxy.get cache",
    "proxy.get credentials",
    "proxy.get duplex",
    "proxy.get headers",
    "proxy.get integrity",
    "proxy.get keepalive",
    "proxy.get method",
    "proxy.get mode",
    "proxy.get priority",
    "proxy.get redirect",
    "proxy.get referrer",
    "proxy.get referrerPolicy",
    "proxy.get signal",
    "proxy.get window",
    "callable.get body",
    "callable.get cache",
    "callable.get credentials",
    "callable.get duplex",
    "callable.get headers",
    "callable.get integrity",
    "callable.get keepalive",
    "callable.get method",
    "callable.get mode",
    "callable.get priority",
    "callable.get redirect",
    "callable.get referrer",
    "callable.get referrerPolicy",
    "callable.get signal",
    "callable.get window",
];

/// [`ERROR_CLASS_USES`], by each error family's class, and [`FETCH_USES`].
const ARGUMENT_USES: [(&str, &[&str]); 8] = [
    ("@fuzdev/gro/net.ts net.fetch", FETCH_USES),
    (
        "@fuzdev/gro/net.ts net.narrow(arguments 1).fetch",
        FETCH_USES,
    ),
    ("@fuzdev/gro/spawn.ts started.net.fetch", FETCH_USES),
    ("new @fuzdev/gro/env_error.ts EnvError", ERROR_CLASS_USES),
    ("new @fuzdev/gro/fs_error.ts FsError", ERROR_CLASS_USES),
    (
        "new @fuzdev/gro/spawn_error.ts SpawnError",
        ERROR_CLASS_USES,
    ),
    (
        "new @fuzdev/gro/stdio_error.ts StdioError",
        ERROR_CLASS_USES,
    ),
    ("new @fuzdev/gro/net_error.ts NetError", ERROR_CLASS_USES),
];

/// Asserts that each of `touches`, as the patched realm reports a use of a
/// hostile argument, `<call>: <use>`, is a use [`ARGUMENT_USES`] lists for
/// the function called, and, with `every`, that each one listed was made.
fn assert_argument_uses(touches: &[&str], every: bool) {
    let mut made = BTreeSet::new();
    let mut unreviewed = BTreeSet::new();
    for touch in touches {
        let listed = ARGUMENT_USES.iter().find_map(|(function, uses)| {
            let (_, used) = touch.strip_prefix(function)?.split_once("): ")?;
            uses.contains(&used).then_some((*function, used))
        });
        match listed {
            Some(listed) => {
                made.insert(listed);
            }
            None => {
                unreviewed.insert(*touch);
            }
        }
    }
    assert!(
        unreviewed.is_empty(),
        "the uses of a hostile argument no one reviewed: {unreviewed:#?}"
    );
    if every {
        for (function, uses) in ARGUMENT_USES {
            for used in uses {
                assert!(
                    made.contains(&(function, *used)),
                    "a reviewed use of a hostile argument no call made: {function}: {used}"
                );
            }
        }
    }
}

/// The calls that end the process, each as the patched realm names it,
/// with the code it exits with, in the order they're made: `exit` given
/// nothing, given the code `use.js` has for it, and borrowed by a hostile
/// receiver, which it never reads. Any other call that ends a run fails
/// the test, and so does one of these that returns.
const ENDING_CALLS: [(&str, i32); 3] = [
    ("@fuzdev/gro/exit.ts exit()", 0),
    ("@fuzdev/gro/exit.ts exit(arguments 1)", 7),
    ("@fuzdev/gro/exit.ts exit.call(proxy)", 0),
];

/// The names a builtin's backing script reads: each name the two texts of
/// `gro_runtime`'s `bootstrap/template.rs` destructure or read with `.`,
/// read from its source, so a name the template comes to read is trapped.
/// A destructuring this reader can't take apart, one that renames or
/// nests, fails here rather than trap a name no script reads.
fn script_names() -> BTreeSet<String> {
    let template =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../gro_runtime/src/bootstrap/template.rs");
    let source = std::fs::read_to_string(template).unwrap();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    let mut names = BTreeSet::new();
    for text in [
        "const WITH_ERROR: &str = \"",
        "const WITHOUT_ERROR: &str = \"",
    ] {
        let start = source.find(text).unwrap() + text.len();
        let body = &source[start..start + source[start..].find("\";").unwrap()];
        for line in body.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("const {") {
                let destructured = &rest[..rest.find('}').unwrap()];
                for name in destructured.split(',').map(str::trim) {
                    assert!(!name.is_empty() && name.chars().all(word), "{line}");
                    names.insert(name.to_owned());
                }
            }
            for (at, _) in line.match_indices('.') {
                let read: String = line[at + 1..].chars().take_while(|&c| word(c)).collect();
                if !read.is_empty() {
                    names.insert(read);
                }
            }
        }
    }
    assert!(names.contains("namespace"), "{names:?}");
    names
}

/// The names trapped on the shared prototypes, so a property a builtin
/// reads or writes on an object that lacks it lands on a trap: the names
/// its backing script reads ([`script_names`]), every native member's name,
/// an export's or a method's, as `gro_runtime`'s
/// `tests/native_members.txt` pins the table, each row's exports and the
/// `default` every namespace has, [`PROTOCOL_NAMES`], and
/// [`TRAPPED_INDICES`].
fn trapped_names() -> BTreeSet<String> {
    let members =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../gro_runtime/tests/native_members.txt");
    let members = std::fs::read_to_string(members).unwrap();
    let mut names: BTreeSet<String> = PROTOCOL_NAMES.iter().map(ToString::to_string).collect();
    names.extend(TRAPPED_INDICES.map(|index| index.to_string()));
    names.extend(script_names());
    names.extend(
        members
            .lines()
            .map(|line| line.split(' ').nth(1).unwrap().to_owned()),
    );
    for builtin in BUILTINS {
        names.extend(builtin.exports.iter().map(ToString::to_string));
    }
    names.insert("default".to_owned());
    names
}

/// The patched realm's fixtures.
const PATCHED_FILES: [&str; 7] = [
    "realm.js",
    "exercise.js",
    "use.js",
    "patched.js",
    "plain.js",
    "control.js",
    "ended.js",
];

/// A project of the patched realm's fixtures, with `w`, a directory a run
/// writes ([`GRANT_WRITE`]), `bin/tool`, a program it makes
/// ([`GRANT_RUN`]), and the modules the test writes: from the
/// builtin table, `modules.js`, importing every row's namespace with its
/// exports, each marked when its value is the process's own, and
/// `names.js`, the names to trap; and `skips.js`, the calls to skip, none
/// ([`skips_module`]). Its `package.json` has a name, so it's no type
/// marker and the project is its own root wherever the target's temporary
/// directory lies, never a project above it. Each file's times are
/// [`PROJECT_FILE_TIME`], so a file's `stat` shows the same in two such
/// projects however far apart they're made.
fn patched_project(name: &str) -> Scratch {
    let fixtures = fixtures().join("patched");
    let fixture = |file: &str| std::fs::read_to_string(fixtures.join(file)).unwrap();
    let mut imports = Vec::new();
    let mut rows = Vec::new();
    for (i, builtin) in BUILTINS.iter().enumerate() {
        imports.push(format!("import * as m{i} from '{}';\n", builtin.specifier));
        let exports: Vec<Value> = builtin
            .exports
            .iter()
            .map(|export| {
                let per_process = PER_PROCESS.contains(&(builtin.specifier, export));
                serde_json::json!([export, per_process])
            })
            .collect();
        rows.push(format!(
            "\t[{}, {}, m{i}]",
            Value::from(builtin.specifier),
            Value::from(exports)
        ));
    }
    let modules = format!(
        "{}export const MODULES = [\n{}\n];\n",
        imports.concat(),
        rows.join(",\n")
    );
    let names = format!(
        "export const NAMES = {};\n",
        serde_json::to_string(&trapped_names()).unwrap()
    );
    let sources = PATCHED_FILES.map(fixture);
    let skips = skips_module(&[]);
    let mut files = vec![
        (
            "package.json",
            "{\"name\": \"patched\", \"type\": \"module\"}\n",
        ),
        ("w/.keep", ""),
        ("bin/tool", "#!/bin/sh\nexit 0\n"),
        ("modules.js", modules.as_str()),
        ("names.js", names.as_str()),
        ("skips.js", skips.as_str()),
    ];
    files.extend(
        PATCHED_FILES
            .into_iter()
            .zip(sources.iter().map(String::as_str)),
    );
    let project = Scratch::new(name, &files);
    project.make_executable("bin/tool");
    for (file, _) in &files {
        project.set_times(file, UNIX_EPOCH + PROJECT_FILE_TIME);
    }
    project
}

/// The access and modification times of every file [`patched_project`]
/// makes, past the epoch, with a fraction of a millisecond, which the
/// file's `mtime_ms` shows as [`PROJECT_FILE_MTIME_MS`]. A file's times are
/// the kernel's coarse clock when it's written, a tick apart in two
/// projects made across one.
const PROJECT_FILE_TIME: Duration = Duration::new(1_700_000_000, 123_250_000);

/// [`PROJECT_FILE_TIME`] as a `stat`'s `mtime_ms` is shown.
const PROJECT_FILE_MTIME_MS: &str = "mtime_ms [ecw]: number 1700000000123.25;";

/// The module naming the calls a run skips, `ended`: the ones an earlier
/// run of the same entry ended the process in.
fn skips_module(ended: &[String]) -> String {
    format!(
        "export const ENDED = {};\n",
        serde_json::to_string(ended).unwrap()
    )
}

/// What a run of the patched realm's fixtures reported, in order: each line
/// of its stdout, `[kind, value]`.
struct Reports(Vec<(String, Value)>);

impl Reports {
    /// The values of the reports of `kind`, in order, each a string.
    fn strings(&self, kind: &str) -> Vec<&str> {
        let of_kind = self.0.iter().filter(|(reported, _)| reported == kind);
        of_kind
            .map(|(_, value)| value.as_str().expect("a string"))
            .collect()
    }

    /// The `line` reports, in order, with the path of `project`, the run's
    /// own, as `{project}`, and of its temporary directory ([`patched_tmp`]),
    /// the box's private directory there dropped, as `{project}/tmp`.
    /// A temporary directory's name ends in six random letters, shown as
    /// `XXXXXX`.
    fn lines(&self, project: &Scratch) -> Vec<String> {
        let dir = project.0.canonicalize().unwrap();
        let dir = dir.to_str().unwrap();
        let tmp = format!("{dir}_tmp");
        let lines = self.strings("line").into_iter();
        lines
            .map(|line| {
                let line = without_private_dirs(&line.replace(&tmp, "{project}/tmp"));
                let line = unrandom_pids(&unrandom_temp_names(&line.replace(dir, "{project}")));
                unrandom_written_times(&line)
            })
            .collect()
    }

    /// Each trap the run reported, as `<call>: <trap>`, the call the one
    /// under way when it fired, the last reported starting before it, or
    /// none outside every call.
    fn traps(&self) -> Vec<String> {
        let mut call = "";
        let mut traps = Vec::new();
        for (kind, value) in &self.0 {
            let value = value.as_str().unwrap_or_default();
            match kind.as_str() {
                "call" => call = value,
                "trap" => traps.push(format!("{call}: {value}")),
                _ => {}
            }
        }
        traps
    }

    /// The run's last report, `done`, which a run that got to its end makes.
    fn done(&self) -> &Value {
        match self.0.last() {
            Some((kind, value)) if kind == "done" => value,
            last => panic!("the run ended before its end: {last:?}"),
        }
    }

    /// Whether the run got to its end.
    fn is_whole(&self) -> bool {
        matches!(self.0.last(), Some((kind, _)) if kind == "done")
    }

    /// The call under way when the run ended, the last it reported
    /// starting, in a run that didn't get to its end.
    fn ended_in(&self) -> &str {
        let calls = self.strings("call");
        let last = calls.last().expect("a run that ended in a call");
        let line = format!("{last}: ");
        assert!(
            self.strings("line")
                .iter()
                .all(|shown| !shown.starts_with(&line)),
            "{last} returned, so the run ended past it"
        );
        last
    }
}

/// The traps a builtin's call may fire, each reviewed, by the call: a
/// promise fulfilled with an object makes V8 read the object's `then`,
/// through its prototypes, as the language's promise resolution does, which
/// no API skips. A read that fulfils with a `Uint8Array`, as the Node
/// module's does, reads `Object.prototype.then` so, once its work is done
/// and with none of the host's state borrowed, so a `then` a program set
/// there runs as it would on Node: a directory's whole-file reads, and an
/// open file's `read_all`, each call of which fulfils, its options as given
/// or ignored when no record.
const SETTLED_THEN_READS: [&str; 12] = [
    "@fuzdev/gro/fs.ts fs.project.read(arguments 1): get Object.prototype.then",
    "@fuzdev/gro/fs.ts fs.project.read_if_exists(arguments 1): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(arguments 1): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(arguments 1, getters at 0): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(arguments 1, string at 0): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(arguments 1, array at 0): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(arguments 1, indexed at 0): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(getters): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(string): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(array): get Object.prototype.then",
    "@fuzdev/gro/fs.ts read_file.read_all(indexed): get Object.prototype.then",
];

/// Asserts that each of `traps`, as [`Reports::traps`] gives them, is one
/// [`SETTLED_THEN_READS`] lists, each listed one fired at most once, the
/// one read V8's resolution makes, so a read of the host's own in the same
/// call isn't hidden by it, and, with `every`, exactly once.
fn assert_reviewed_traps(traps: &[String], every: bool) {
    let unreviewed: Vec<&String> = traps
        .iter()
        .filter(|trap| !SETTLED_THEN_READS.contains(&trap.as_str()))
        .collect();
    assert_eq!(unreviewed, [&""; 0], "the traps a builtin used");
    for reviewed in SETTLED_THEN_READS {
        let fired = traps.iter().filter(|trap| *trap == reviewed).count();
        let expected = if every { 1..=1 } else { 0..=1 };
        assert!(
            expected.contains(&fired),
            "{reviewed} is listed, and fired {fired} times"
        );
    }
}

/// The grant to write `w` in the project [`patched_project`] makes, so a
/// handle on it writes and its writes get past their grant to the data and
/// options they read.
const GRANT_WRITE: &str = "--allow-write=w";

/// `line` with each private directory of a run's box in `{project}/tmp`
/// (`gro-<pid>-<start>`, its process's, which differ run to run) left
/// out, so a temporary directory made in it reads as one made in `tmp`.
fn without_private_dirs(line: &str) -> String {
    const TMP: &str = "{project}/tmp/gro-";
    let mut shown = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(TMP) {
        let (before, after) = rest.split_at(at + "{project}/tmp/".len());
        shown.push_str(before);
        // `gro-<digits>-<digits>/`, else left as it is
        let named = after.strip_prefix("gro-").and_then(|after| {
            let (pid, after) = after.split_once('-')?;
            let (start, after) = after.split_once('/')?;
            (pid.bytes().all(|b| b.is_ascii_digit())
                && start.bytes().all(|b| b.is_ascii_digit())
                && !pid.is_empty()
                && !start.is_empty())
            .then_some(after)
        });
        if let Some(after) = named {
            rest = after;
        } else {
            shown.push_str("gro-");
            rest = &after["gro-".len()..];
        }
    }
    shown.push_str(rest);
    shown
}

/// `line` with each temporary directory's name in the project's `tmp`
/// ending in `XXXXXX` in place of its six random letters.
fn unrandom_temp_names(line: &str) -> String {
    const TMP: &str = "{project}/tmp/";
    let mut shown = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(TMP) {
        let (before, after) = rest.split_at(at + TMP.len());
        shown.push_str(before);
        let end = after.find(['"', ' ', '/']).unwrap_or(after.len());
        let (name, after) = after.split_at(end);
        let kept = name.len().saturating_sub(6);
        shown.push_str(&name[..kept]);
        shown.push_str(&"X".repeat(name.len() - kept));
        rest = after;
    }
    shown.push_str(rest);
    shown
}

/// `line` with the modification time of the file the run opens to write,
/// which its writes set to the clock's time, in place of its digits, when
/// `line` shows that file's `stat`.
fn unrandom_written_times(line: &str) -> String {
    const STAT: &str = "@fuzdev/gro/fs.ts write_file.stat(";
    const TIME: &str = "mtime_ms [ecw]: number ";
    if !line.starts_with(STAT) {
        return line.to_owned();
    }
    let Some(at) = line.find(TIME) else {
        return line.to_owned();
    };
    let (before, after) = line.split_at(at + TIME.len());
    let rest = after.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    format!("{before}<written>{rest}")
}

/// `line` with each started child's `pid`, a number of the process's, in
/// place of its digits.
fn unrandom_pids(line: &str) -> String {
    const PID: &str = "pid [e--]: number ";
    let mut shown = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(PID) {
        let (before, after) = rest.split_at(at + PID.len());
        shown.push_str(before);
        shown.push_str("<pid>");
        rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    shown.push_str(rest);
    shown
}

/// The grant to make temporary directories, which the run makes beside the
/// project [`patched_project`] makes ([`patched_tmp`]), as `TMPDIR` names
/// it, or in its box's private directory there.
const GRANT_TEMP: &str = "--allow-temp";

/// The temporary directory of a run of the project [`patched_project`]
/// makes: beside it, never in it, where the run's box refuses one.
fn patched_tmp(project: &Scratch) -> PathBuf {
    PathBuf::from(format!("{}_tmp", project.0.display()))
}

/// `gro run` of `entry` in `project`, granted [`GRANT_ENV`],
/// [`GRANT_WRITE`], [`GRANT_TEMP`], [`GRANT_NET`], and [`GRANT_RUN`], given two
/// arguments, in an environment holding only `GRO_PATCHED_SET`, `TMPDIR`,
/// and a `PATH` of the project's `bin`: its exit code, what it reported,
/// and its stderr.
fn run_entry(project: &Scratch, entry: &str) -> (Option<i32>, Reports, String) {
    let mut command = fgro_command(&[
        "run",
        GRANT_ENV,
        GRANT_WRITE,
        GRANT_TEMP,
        GRANT_NET,
        GRANT_RUN,
        entry,
        "a",
        "b c",
    ]);
    let tmp = patched_tmp(project);
    std::fs::create_dir_all(&tmp).unwrap();
    command
        .env_clear()
        .env("GRO_PATCHED_SET", "set")
        .env("TMPDIR", &tmp)
        .env("PATH", project.0.join("bin"))
        .current_dir(&project.0);
    let output = spawn(command, b"");
    let _ = std::fs::remove_dir_all(&tmp);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let reports = stdout
        .lines()
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|error| panic!("{entry}: {error}: {line}"))
        })
        .collect();
    let stderr = String::from_utf8(output.stderr).unwrap();
    (
        output.status.code(),
        Reports(reports),
        past_network_note(&stderr),
    )
}

/// What a run of `entry` that got to its end reported, having exited `0`
/// with nothing on stderr.
fn run_whole(project: &Scratch, entry: &str) -> Reports {
    let (code, reports, stderr) = run_entry(project, entry);
    assert_eq!(stderr, "", "{entry}");
    assert_eq!(code, Some(0), "{entry}");
    reports.done();
    reports
}

/// What a run of `entry` reported once it got to its end, with each call
/// that ended an earlier run of it and the code that run exited with: a
/// run that ends in a call is run again with the call skipped, at most as
/// often as [`ENDING_CALLS`] has calls. No run printed anything on stderr,
/// and the last exited `0`.
fn run_past_ends(project: &Scratch, entry: &str) -> (Reports, Vec<(String, i32)>, Vec<Reports>) {
    let mut ended: Vec<(String, i32)> = Vec::new();
    let mut cut_short = Vec::new();
    loop {
        let skipped: Vec<String> = ended.iter().map(|(call, _)| call.clone()).collect();
        std::fs::write(project.0.join("skips.js"), skips_module(&skipped)).unwrap();
        let (code, reports, stderr) = run_entry(project, entry);
        assert_eq!(stderr, "", "{entry} after {ended:?}");
        let code = code.expect("the run exits, not killed by a signal");
        if reports.is_whole() {
            assert_eq!(code, 0, "{entry} after {ended:?}");
            return (reports, ended, cut_short);
        }
        assert!(
            ended.len() < ENDING_CALLS.len(),
            "{entry} ended in {}, after {ended:?}",
            reports.ended_in()
        );
        ended.push((reports.ended_in().to_owned(), code));
        cut_short.push(reports);
    }
}

/// Every row of the builtin table, imported for the first time in a realm
/// whose every reachable intrinsic is a trap, with everything it exports or
/// reaches exercised there (each function called with no arguments, with
/// hostile ones, with each argument `use.js` gives for it replaced in turn
/// by a hostile one, and with a hostile receiver, each class constructed,
/// each getter read, each setter given a value, and the same for what a
/// call returns or throws and what an object or a prototype the builtin
/// made holds), is what it is in a realm nothing patched: the same
/// namespace, exports, and outcomes, shown property by property. And no
/// trap reported a use while the backing scripts ran, which the import
/// runs, or in a call, but the reviewed reads of a fulfilled value's `then`
/// ([`SETTLED_THEN_READS`]), and no hostile argument a use but the
/// reviewed ones. The rows come from the table, so a new one is
/// imported and exercised here without being listed; a function it exports
/// or reaches fails here until `use.js` has an entry for it, with the
/// arguments it takes or none. A call that ends the process, as `exit`'s
/// do, is one of [`ENDING_CALLS`], with its code, in both realms, and the
/// run it cut short reported no trap and no touch before it ended; any
/// other call that ends a run fails here. Each run has a project of its own, so what a
/// builtin's function did to one's files the other doesn't find, and a
/// path under it is shown as `{project}`; their files have the same times
/// ([`PROJECT_FILE_TIME`]), which a `stat` of the project's `package.json`
/// shows in both.
#[test]
fn every_builtin_is_the_same_in_a_patched_realm_and_uses_none_of_it() {
    if !run_takes_a_proc_grant("every_builtin_is_the_same_in_a_patched_realm") {
        return;
    }
    for (specifier, export) in PER_PROCESS {
        let row = BUILTINS
            .iter()
            .find(|builtin| builtin.specifier == specifier);
        assert!(
            row.is_some_and(|row| row.exports.contains(&export)),
            "{specifier} {export}"
        );
    }
    let plain_dir = patched_project("plain");
    let patched_dir = patched_project("patched");
    let (plain, plain_ended, plain_cut_short) = run_past_ends(&plain_dir, "plain.js");
    let (patched, patched_ended, patched_cut_short) = run_past_ends(&patched_dir, "patched.js");
    let ending_calls: Vec<(String, i32)> = ENDING_CALLS
        .iter()
        .map(|(call, code)| ((*call).to_owned(), *code))
        .collect();
    assert_eq!(plain_ended, ending_calls);
    assert_eq!(patched_ended, ending_calls);
    assert_eq!(plain.done()["replaced"], 0);
    // the intrinsics' own properties alone are thousands
    let replaced = &patched.done()["replaced"];
    assert!(replaced.as_u64().unwrap() > 2000, "{replaced}");
    assert_reviewed_traps(&patched.traps(), true);
    let lines = plain.lines(&plain_dir);
    assert_eq!(patched.lines(&patched_dir), lines);
    // a `stat` shows the file's own times, the same in both projects
    for call in [
        "stat_sync(arguments 1): returned",
        "stat(arguments 1) settled: fulfilled",
    ] {
        let stat = format!("@fuzdev/gro/fs.ts fs.project.{call} ");
        let shown = |line: &String| line.starts_with(&stat) && line.contains(PROJECT_FILE_MTIME_MS);
        assert!(lines.iter().any(shown), "{stat}: {lines:?}");
    }
    // the two projects are two directories, which a row that shows one tells apart
    assert_ne!(patched.strings("line"), plain.strings("line"));
    // a run a call ended used nothing before it did: its traps reported as they fired
    for run in plain_cut_short.iter().chain(&patched_cut_short) {
        assert_reviewed_traps(&run.traps(), false);
        assert_argument_uses(&run.strings("touch"), false);
        assert_eq!(run.strings("unexercised"), [""; 0]);
    }
    for (call, _) in ENDING_CALLS {
        let skipped = format!("{call}: ended the process");
        assert!(lines.contains(&skipped), "{lines:?}");
    }
    for run in [&plain, &patched] {
        assert_eq!(
            run.strings("unexercised"),
            [""; 0],
            "the functions `use.js` has no entry for"
        );
        assert_eq!(
            run.done()["unused"],
            serde_json::json!([]),
            "the arguments `use.js` has for a function nothing reached"
        );
        // the uses a builtin's function made of a hostile argument
        assert_argument_uses(&run.strings("touch"), true);
    }
    for builtin in BUILTINS {
        let specifier = builtin.specifier;
        let shown = |prefix: String| lines.iter().any(|line| line.starts_with(&prefix));
        assert!(shown(format!("{specifier}: object of null")), "{lines:?}");
        for export in builtin.exports {
            assert!(shown(format!("{specifier} {export}: ")), "{lines:?}");
        }
    }
    // some row exports a function, called every way
    for call in ["(): returned ", "(proxy): ", ".call(proxy): "] {
        assert!(lines.iter().any(|line| line.contains(call)), "{lines:?}");
    }
}

/// The patched realm reports each thing a builtin must not do, done once in
/// it while armed: a global read, a method of an intrinsic's constructor and
/// of its prototype, an iteration, a string made of an object, `instanceof`,
/// a species lookup, a read and a write of a property an object lacks, a read
/// of a member's name and of one a backing script reads where an object lacks
/// it, a thenable lookup, a property definition's read of its descriptor, a
/// read past an array's end, a web class's read of its options, and the
/// lookup of a stack's formatter. And the exerciser reaches every place a
/// builtin can do one from: a function only when it's given an argument, a
/// method, a getter, and a setter of an exported object, a method of a call's
/// result and of what a call threw, and a class's constructor, static method,
/// and getter, with a method that needs its own instance called on one; it
/// reports each call before it makes it, and skips the ones it's told ended
/// an earlier run; it reports each use made of a hostile argument, of every
/// kind, a callback's call, a fourth argument's, and one past a check that
/// only a given argument passes among them, the functions it was given no
/// entry for, and the entry given for a function it never reached; and it
/// reads no error's stack, which would use the realm itself. So a patched run
/// that reports nothing was watched. What a call leaves to run later, a
/// promise's reaction, runs after the traps are disarmed: nothing here
/// watches it.
#[test]
fn the_patched_realm_reports_what_a_builtin_must_not_do() {
    if !run_takes_a_proc_grant("the_patched_realm_reports_what_a_builtin_must_not_do") {
        return;
    }
    let project = patched_project("control");
    let reports = run_whole(&project, "control.js");
    // the reports after each `use`, by what the use is
    let mut uses: Vec<(String, Vec<&(String, Value)>)> = Vec::new();
    for report in &reports.0 {
        match (report.0.as_str(), uses.last_mut()) {
            ("use", _) => uses.push((report.1.to_string(), Vec::new())),
            (_, Some((_, after))) => after.push(report),
            (_, None) => panic!("{report:?} before any use"),
        }
    }
    // a property reached through more than one object is named for the
    // first that reached it, so each is matched by its key
    let expected = [
        "get globalThis.Object",
        ".ownKeys",
        ".map",
        ".call",
        ".Symbol(Symbol.iterator)",
        "get Object.prototype.Symbol(Symbol.toPrimitive)",
        "Symbol(Symbol.hasInstance)",
        "Symbol(Symbol.species)",
        "get Object.prototype.default",
        "set Object.prototype.cwd",
        "get Object.prototype.narrow",
        "get Object.prototype.namespace",
        "get Object.prototype.then",
        "get Object.prototype.get",
        "get Array.prototype.5",
        "get Object.prototype.fatal",
        ".prepareStackTrace",
    ];
    let (probe, done) = uses.split_last().unwrap();
    assert_eq!(done.len(), expected.len(), "{uses:?}");
    for ((_, after), expected) in done.iter().zip(expected) {
        let traps = after.iter().filter(|(kind, _)| kind == "trap");
        let mut traps = traps.map(|(_, trap)| trap.as_str().unwrap());
        assert!(
            traps.any(|trap| trap.contains(expected)),
            "{expected} in {after:?}"
        );
    }
    // the probe: what each call reported, the reports before its line
    assert_eq!(probe.0, "\"probe\"");
    let mut calls: Vec<(&str, Vec<String>)> = Vec::new();
    let mut before = Vec::new();
    for (kind, value) in &probe.1 {
        let value = value.as_str().unwrap_or_default();
        if kind == "line" {
            calls.push((value, std::mem::take(&mut before)));
        } else if kind != "call" {
            before.push(format!("{kind} {value}"));
        }
    }
    let reported = |call: &str| {
        let found = calls.iter().find(|(line, _)| line.starts_with(call));
        &found.unwrap_or_else(|| panic!("no {call} in {calls:?}")).1
    };
    let trap = "trap get globalThis.Object";
    for (call, uses_the_realm) in [
        ("probe.with_parameter(): returned", false),
        ("probe.with_parameter(proxy): returned", true),
        ("probe.with_parameter(getters): returned", true),
        ("probe.with_parameter(string): returned", true),
        ("probe.with_parameter(array): returned", true),
        ("probe.holder.method(): returned", true),
        ("get probe.holder.getter: returned", true),
        ("set probe.holder.written: returned", true),
        ("set probe.holder.written = proxy: returned", true),
        ("probe.throws(): threw", false),
        ("probe.throws() thrown.method(): returned", true),
        ("probe.returns_holder(): returned", false),
        ("probe.returns_holder().method(): returned", true),
        ("new probe.Handle(): returned", true),
        ("new probe.Handle(proxy): returned", true),
        ("new probe.Handle().read(): returned number 1", false),
        ("new probe.Handle().read.call(proxy): threw", false),
        ("probe.Handle.prototype.read(): threw", false),
        ("get new probe.Handle().size: returned", true),
        ("probe.Handle.open(): returned", true),
    ] {
        let reported = reported(call);
        assert_eq!(
            reported.iter().any(|use_| use_ == trap),
            uses_the_realm,
            "{call}: {reported:?}"
        );
    }
    for (call, touch) in [
        (
            "probe.coerces(proxy): ",
            "proxy.get Symbol(Symbol.toPrimitive)",
        ),
        (
            "probe.coerces(getters): ",
            "getters.Symbol(Symbol.toPrimitive)",
        ),
        ("probe.coerces(getters): ", "getters.toString"),
        ("probe.coerces(string): ", "string[Symbol.toPrimitive]"),
        (
            "probe.iterates(proxy): ",
            "proxy.get Symbol(Symbol.iterator)",
        ),
        (
            "probe.iterates(getters): ",
            "getters.Symbol(Symbol.iterator)",
        ),
        ("probe.iterates(array): ", "array[Symbol.iterator]"),
        ("probe.reads_option(proxy): ", "proxy.get recursive"),
        // past a check of the first argument, which only the given one passes
        (
            "probe.guarded(arguments 1, proxy at 1): ",
            "proxy.get recursive",
        ),
        // a callback, called
        ("probe.calls(callable): ", "callable.apply"),
        // a fourth argument, which a call of three hostile ones wouldn't pass
        (
            "probe.fourth(getters): ",
            "getters.Symbol(Symbol.toPrimitive)",
        ),
    ] {
        let reported = reported(call);
        let touch = format!("touch {call}{touch}");
        assert!(reported.contains(&touch), "{touch}: {reported:?}");
    }
    // an error's stack is the engine's accessor, which formats it with the realm: never read
    assert!(reported("probe.returns_error(): returned").is_empty());
    assert!(
        calls.iter().all(|(line, _)| !line.contains(".stack")),
        "{calls:?}"
    );
    // a setter that uses nothing reports nothing, whatever it's given: a hostile value is made
    // before the traps are armed
    for given in [
        "",
        " = proxy",
        " = callable",
        " = getters",
        " = string",
        " = array",
    ] {
        let call = format!("set probe.holder.kept{given}: returned");
        assert_eq!(reported(&call), &[""; 0], "{call}");
    }
    // a hostile argument's own report uses no trap: a proxy's trap of one argument has no key
    let enumerated = reported("probe.enumerates(proxy): ");
    assert!(
        enumerated
            .iter()
            .any(|use_| use_.ends_with("proxy.ownKeys")),
        "{enumerated:?}"
    );
    assert!(
        enumerated.iter().all(|use_| use_.starts_with("touch ")),
        "{enumerated:?}"
    );
    // the arguments given for a function reach what no other call does, and touch nothing
    assert_eq!(
        reported("probe.coerces(arguments 1): returned string \"given\""),
        &[""; 0]
    );
    // each call is reported before it's made, so the last reported is the one a run ended in
    let made = reports.strings("call");
    let shown: Vec<&str> = calls.iter().map(|(line, _)| *line).collect();
    assert!(made.len() > 50, "{made:?}");
    for (call, line) in made.iter().zip(
        shown
            .iter()
            .filter(|line| !line.ends_with(": ended the process")),
    ) {
        assert!(
            line.starts_with(&format!("{call}: ")),
            "{call} before {line}"
        );
    }
    // a call an earlier run ended in is skipped, and shown so, and the function's others are made
    assert_eq!(reported("probe.ended_a_run(): ended the process"), &[""; 0]);
    assert!(!made.contains(&"probe.ended_a_run()"), "{made:?}");
    assert!(reported("probe.ended_a_run(proxy): returned").contains(&trap.to_owned()));
    // a function with no entry, whether it declares a parameter or none
    assert_eq!(
        reports.strings("unexercised"),
        [
            "probe.with_parameter",
            "probe.reads_option",
            "probe.returns_holder"
        ]
    );
    assert_eq!(
        reports.done()["unused"],
        serde_json::json!(["probe.never_reached"])
    );
}

/// A trap's report is printed when the trap is used, never kept for the
/// run's end: a run that uses the realm once, armed, and then fails has
/// reported the use, though it never got to its end. So a builtin's
/// function that ends the process leaves what it used before it did.
#[test]
fn a_trap_reports_as_it_is_used() {
    if !run_takes_a_proc_grant("a_trap_reports_as_it_is_used") {
        return;
    }
    let project = patched_project("ended");
    let (code, reports, stderr) = run_entry(&project, "ended.js");
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("ended"), "{stderr}");
    assert_eq!(reports.strings("trap"), ["get globalThis.Object"]);
    assert!(reports.0.iter().all(|(kind, _)| kind != "done"));
}
