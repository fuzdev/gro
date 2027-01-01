//! Each case of `tests/fixtures/host/cases.json` run under `gro run` and
//! held to what the Node implementation printed for it, `expected.json`,
//! but for the differences it names.
//! The seeded fs walks also run alone on each runtime, held to their own
//! invariants and nothing else, and an ignored explorer walks fresh seeds.
//!
//! It needs a user whose permissions the modes bind: the fs cases shut
//! directories by mode and the seeded walks set modes, and Node's outcomes
//! are such a user's. Root, or any user with `CAP_DAC_OVERRIDE`, passes
//! a mode that should refuse it, and a shut row that then writes moves
//! the tree every later row prints, so [`require_modes_bind`] refuses to
//! run the cases for such a user.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use gro_runtime::BINARY_NAME;
use gro_runtime::resolver::BUILTINS;
use serde_json::Value;

use crate::fixtures;
use crate::support::{
    Scratch, fgro_command, past_network_note, require_modes_bind, run_may_start_a_program, spawn,
};

/// A fixture file, parsed as JSON.
fn read_json(file: &str) -> Value {
    let path = fixtures().join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}. `node tests/fixtures/host/oracle.js --write` writes expected.json",
            path.display()
        )
    });
    serde_json::from_str(&text).unwrap()
}

/// A case of the table: its name, its host module, the arguments it's run
/// with, `gro run`'s flags before the entry, the environment it's run in,
/// which holds nothing else, a `{cwd}` in a value the copy of the fixtures
/// it runs in, the unix sockets that listen while it runs, by path
/// relative to the fixtures, which git can't hold, the directory it
/// writes in, what it reads on stdin, the values that differ by design on
/// gro, and the lines gro prints for what its rules refused, which fail the run there,
/// where Node has no such rule.
struct Case {
    name: String,
    module: String,
    args: Vec<String>,
    flags: Vec<String>,
    env: Vec<(String, String)>,
    sockets: Vec<String>,
    scratch: Option<ScratchDir>,
    input: String,
    differs: Vec<Difference>,
    refused: Vec<String>,
}

/// A directory of the fixtures a case writes in, made empty but for its
/// symlinks before the case runs and removed after, as the oracle makes
/// it: its path relative to the fixtures, each symlink's name and
/// target, and the name of one to a directory beside it named by a byte
/// that isn't UTF-8, if it has one.
struct ScratchDir {
    dir: String,
    links: Vec<(String, String)>,
    to_unnamed: Option<String>,
}

impl ScratchDir {
    /// Makes the directory, beneath `fixtures`, empty but for its links.
    fn make(&self, fixtures: &Path) {
        let at = fixtures.join(&self.dir);
        self.remove(fixtures);
        std::fs::create_dir(&at).unwrap();
        for (name, target) in &self.links {
            std::os::unix::fs::symlink(target, at.join(name)).unwrap();
        }
        if let Some(link) = &self.to_unnamed {
            let unnamed = std::ffi::OsStr::from_bytes(b"\xff");
            std::fs::create_dir(at.join(unnamed)).unwrap();
            std::os::unix::fs::symlink(unnamed, at.join(link)).unwrap();
        }
    }

    /// Removes the directory, beneath `fixtures`, and everything in it.
    fn remove(&self, fixtures: &Path) {
        let at = fixtures.join(&self.dir);
        if std::fs::symlink_metadata(&at).is_ok() {
            std::fs::remove_dir_all(&at).unwrap();
        }
    }
}

/// A copy of the fixtures, for one test's runs, as the oracle runs its
/// cases: what a case writes never lands in the checkout, and each test
/// writes only its own copy, so libtest running this target's tests at
/// once can't have one remove another's scratch directory. The copy is
/// `host` in a fresh directory under the target's temporary directory,
/// removed with the returned [`Scratch`], made by `cp -a`, which keeps each
/// symlink as it is and every mode, and is the only writer of the
/// executables the spawn cases start, so no descriptor of this process
/// holds one open for writing as a sibling test's child execs.
fn fixtures_copy(test: &str) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(test, &[]);
    let copy = scratch.0.join("host");
    let output = std::process::Command::new("cp")
        .arg("-a")
        .arg(fixtures())
        .arg(&copy)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "cp -a {} {}: {}",
        fixtures().display(),
        copy.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    (scratch, copy)
}

/// A side's value at a place where the sides differ: its value, or none
/// where it has no key or index there.
type Side = Option<Value>;

/// The first place, a JSON pointer, where `left` and `right` differ, with
/// the value each has there; none when they are equal.
fn first_difference(left: &Value, right: &Value) -> Option<(String, Side, Side)> {
    let child = |at: String, left: Option<&Value>, right: Option<&Value>| match (left, right) {
        (Some(left), Some(right)) => first_difference(left, right)
            .map(|(inner, left, right)| (format!("{at}{inner}"), left, right)),
        (left, right) => Some((at, left.cloned(), right.cloned())),
    };
    match (left, right) {
        _ if left == right => None,
        (Value::Object(lefts), Value::Object(rights)) => {
            let keys: BTreeSet<&String> = lefts.keys().chain(rights.keys()).collect();
            keys.into_iter().find_map(|key| {
                let at = format!("/{}", key.replace('~', "~0").replace('/', "~1"));
                child(at, lefts.get(key), rights.get(key))
            })
        }
        (Value::Array(lefts), Value::Array(rights)) => (0..lefts.len().max(rights.len()))
            .find_map(|index| child(format!("/{index}"), lefts.get(index), rights.get(index))),
        _ => Some((String::new(), Some(left.clone()), Some(right.clone()))),
    }
}

/// A value of a case's output that differs by design.
struct Difference {
    /// Where, a JSON pointer into the output.
    at: String,
    /// The builtin's value there.
    fgro: Value,
    /// Why it differs.
    why: String,
}

/// What a case's argument, or a part of an environment variable's value,
/// is when it names the copy of the fixtures it runs in.
const CWD: &str = "{cwd}";

/// What a difference's value is when it's the name gro prints.
const BINARY: &str = "{binary}";

/// A difference's builtin value, [`BINARY`] read as [`BINARY_NAME`].
fn named_binary(value: &Value) -> Value {
    match value {
        Value::String(text) if text == BINARY => Value::String(BINARY_NAME.to_owned()),
        value => value.clone(),
    }
}

/// The table's cases.
fn cases() -> Vec<Case> {
    let text = |value: &Value| value.as_str().expect("a string").to_owned();
    read_json("cases.json")
        .as_array()
        .expect("an array of cases")
        .iter()
        .map(|case| Case {
            name: text(&case["name"]),
            module: text(&case["module"]),
            args: case["args"]
                .as_array()
                .expect("an array of arguments")
                .iter()
                .map(text)
                .collect(),
            flags: case["flags"]
                .as_array()
                .map_or_default(|flags| flags.iter().map(text).collect()),
            env: case["env"].as_object().map_or_default(|env| {
                env.iter()
                    .map(|(name, value)| (name.clone(), text(value)))
                    .collect()
            }),
            refused: case["refused"]
                .as_array()
                .map_or_default(|lines| lines.iter().map(text).collect()),
            sockets: case["sockets"]
                .as_array()
                .map_or_default(|paths| paths.iter().map(text).collect()),
            scratch: case["scratch"].as_object().map(|scratch| ScratchDir {
                dir: text(&scratch["dir"]),
                links: scratch["links"]
                    .as_object()
                    .expect("an object of links")
                    .iter()
                    .map(|(name, target)| (name.clone(), text(target)))
                    .collect(),
                to_unnamed: scratch.get("to_unnamed").map(text),
            }),
            input: case["input"].as_str().unwrap_or_default().to_owned(),
            differs: case["differs"]
                .as_array()
                .expect("an array of differences")
                .iter()
                .map(|difference| Difference {
                    at: text(&difference["at"]),
                    fgro: named_binary(&difference["fgro"]),
                    why: text(&difference["why"]),
                })
                .collect(),
        })
        .collect()
}

/// Sets the value at `pointer`, a JSON pointer, in `output`, adding the
/// key when its parent, an object, lacks it.
fn set_at(output: &mut Value, pointer: &str, value: Value) {
    let (parent, key) = pointer.rsplit_once('/').expect("a JSON pointer");
    let parent = output
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("no object at {parent}"));
    parent.insert(key.to_owned(), value);
}

/// Every row of the builtin table has a case, every case an expectation
/// and the reverse, and every difference names where, the builtin's value,
/// and why, and is one: its value isn't Node's.
#[test]
fn every_builtin_has_a_case_and_every_difference_is_one() {
    let cases = cases();
    let expected = read_json("expected.json");
    let modules: BTreeSet<String> = cases
        .iter()
        .map(|case| format!("@fuzdev/gro/{}.ts", case.module))
        .collect();
    let rows: BTreeSet<String> = BUILTINS
        .iter()
        .map(|builtin| builtin.specifier.to_owned())
        .collect();
    assert_eq!(modules, rows);
    let names: BTreeSet<&str> = cases.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(names.len(), cases.len(), "a case's name is used twice");
    let expectations: BTreeSet<&str> = expected
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(names, expectations);
    for case in &cases {
        for difference in &case.differs {
            assert!(
                difference.at.starts_with('/') && !difference.why.is_empty(),
                "{}",
                case.name
            );
            assert_ne!(
                expected[&case.name]["output"].pointer(&difference.at),
                Some(&difference.fgro),
                "{}: {} doesn't differ from Node's, so it isn't a difference",
                case.name,
                difference.at
            );
        }
    }
}

/// Unix sockets listening at paths of the fixtures while held, each
/// removed when dropped, as the oracle makes a case's.
struct Sockets(Vec<(PathBuf, std::os::unix::net::UnixListener)>);

impl Sockets {
    /// A socket listening at each of `paths`, relative to `dir`, a socket an
    /// earlier run left there removed first. Each binds through its
    /// directory's descriptor, `/proc/self/fd/<fd>/<name>`, so the address
    /// fits `sun_path` however long the copy's path is.
    fn listen(dir: &Path, paths: &[String]) -> Self {
        use std::os::fd::AsRawFd as _;
        use std::os::unix::fs::FileTypeExt as _;
        Self(
            paths
                .iter()
                .map(|path| {
                    let at = dir.join(path);
                    if std::fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_socket())
                    {
                        std::fs::remove_file(&at).unwrap();
                    }
                    let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else {
                        panic!("{}: no directory and name", at.display());
                    };
                    let parent = std::fs::File::open(parent)
                        .unwrap_or_else(|error| panic!("{}: {error}", parent.display()));
                    let address =
                        Path::new(&format!("/proc/self/fd/{}", parent.as_raw_fd())).join(name);
                    let listener = std::os::unix::net::UnixListener::bind(&address)
                        .unwrap_or_else(|error| panic!("{}: {error}", at.display()));
                    (at, listener)
                })
                .collect(),
        )
    }
}

impl Drop for Sockets {
    fn drop(&mut self) {
        for (at, _) in &self.0 {
            let _ = std::fs::remove_file(at);
        }
    }
}

/// Each case under `gro run` with its flags, in an environment holding
/// the case's and nothing else, with its sockets listening and its scratch
/// directory made, exits with the
/// code Node's did, prints nothing on stderr, and prints what Node's did but
/// for the case's named differences; a case whose calls gro's rules
/// refuse prints the refusals it names on stderr instead, and turns Node's 0
/// into 1. Every case runs, in a copy of the fixtures ([`fixtures_copy`]),
/// and the failure names each that differs, with what: its stderr, its exit
/// code, and the first place its output differs.
#[test]
fn each_case_matches_the_node_implementation_but_for_its_named_differences() {
    require_modes_bind("each_case_matches_the_node_implementation_but_for_its_named_differences");
    let (_copy, started_in) = fixtures_copy("host_differential");
    let expected = read_json("expected.json");
    let mut differ = Vec::new();
    for case in cases() {
        let mut args = vec!["run"];
        args.extend(case.flags.iter().map(String::as_str));
        args.extend(["on_fgro.js", case.module.as_str()]);
        args.extend(case.args.iter().map(|arg| {
            if arg == CWD {
                started_in.to_str().unwrap()
            } else {
                arg.as_str()
            }
        }));
        let mut command = fgro_command(&args);
        let cwd = started_in.to_str().unwrap();
        command
            .env_clear()
            .envs(
                case.env
                    .iter()
                    .map(|(name, value)| (name, value.replace(CWD, cwd))),
            )
            .current_dir(&started_in);
        let sockets = Sockets::listen(&started_in, &case.sockets);
        if let Some(scratch) = &case.scratch {
            scratch.make(&started_in);
        }
        let output = spawn(command, case.input.as_bytes());
        if let Some(scratch) = &case.scratch {
            scratch.remove(&started_in);
        }
        drop(sockets);
        let stderr = String::from_utf8(output.stderr).unwrap();
        let flags: Vec<&str> = case.flags.iter().map(String::as_str).collect();
        let stderr = if run_may_start_a_program(&flags) {
            past_network_note(&stderr)
        } else {
            stderr
        };
        let stdout = String::from_utf8(output.stdout).unwrap();
        let code = output.status.code().map(i64::from);
        let mut held = |what: &str, printed: String, held_to: String| {
            if printed != held_to {
                differ.push(format!(
                    "{}: {what}\n  {BINARY_NAME}: {printed}\n  held to: {held_to}",
                    case.name
                ));
                // printed now too, so a later case's panic loses none
                eprintln!("{}", differ.last().unwrap());
            }
        };
        // the run's box makes its private directory in the temporary
        // directory, which it refuses in the project, where this case has it
        if cfg!(feature = "snapshot")
            && let Some((_, temp)) = case.env.iter().find(|(name, _)| name == "TMPDIR")
        {
            held(
                "the exit code",
                format!("{code:?}"),
                format!("{:?}", Some(2)),
            );
            held(
                "stderr",
                format!("{stderr:?}"),
                format!(
                    "{:?}",
                    format!(
                        "error: the kernel box makes the run's private directory in the OS's \
                         temporary directory, and {} is inside the project, where the run could \
                         write what later commands read: point TMPDIR outside the project\n",
                        started_in.join(temp).display()
                    )
                ),
            );
            continue;
        }
        let mut refusals = String::new();
        for line in &case.refused {
            writeln!(refusals, "{line}").unwrap();
        }
        held("stderr", format!("{stderr:?}"), format!("{refusals:?}"));
        let node = &expected[&case.name];
        let node_code = match node["code"].as_i64() {
            Some(0) if !case.refused.is_empty() => Some(1),
            code => code,
        };
        held(
            "the exit code",
            format!("{code:?}"),
            format!("{node_code:?}"),
        );
        let printed: Value = match serde_json::from_str(&stdout) {
            Ok(printed) => printed,
            Err(error) => {
                held("stdout, not JSON", format!("{stdout:?}"), error.to_string());
                continue;
            }
        };
        let mut held_to = node["output"].clone();
        for difference in &case.differs {
            set_at(&mut held_to, &difference.at, difference.fgro.clone());
        }
        if let Some((at, printed, held_to)) = first_difference(&printed, &held_to) {
            // a JSON string prints quoted, so no value can read as this
            let shown = |side: Side| side.map_or_else(|| "no value".to_owned(), |v| v.to_string());
            let at = if at.is_empty() {
                "the root".to_owned()
            } else {
                format!("`{at}`")
            };
            differ.push(format!(
                "{}: the output, held to Node's with the case's differences, first differs at \
                 {at}\n  {BINARY_NAME}: {}\n  held to: {}",
                case.name,
                shown(printed),
                shown(held_to)
            ));
            eprintln!("{}", differ.last().unwrap());
        }
    }
    assert!(differ.is_empty(), "\n{}", differ.join("\n"));
}

/// The walks of `cases/fs_walk.js` (`cases.json`'s `fs_walks` cases), run
/// on each runtime alone, held to their own invariants and to nothing the
/// other printed: under `gro run` and on Node, each case is run whatever an
/// earlier one did, and each invariant a walk breaks is printed as
/// `<runtime>: <what broke> (<walk and step>, <case>)`. The differential
/// above holds gro to what Node printed when `expected.json` was written,
/// so a mistake in the Node twin's `fs`, or one both runtimes share, that a
/// walk's invariant sees shows here, named by the invariant, and one in the
/// builtin's shows here as it would on Node.
#[test]
fn the_walks_break_no_invariant_on_either_runtime() {
    require_modes_bind("the_walks_break_no_invariant_on_either_runtime");
    let (_copy, started_in) = fixtures_copy("host_walks");
    // found before the walks' environment is cleared
    let node = gro_runtime::find_on_path("node", std::env::var("PATH").ok().as_deref())
        .unwrap()
        .expect("a node on PATH");
    let mut broke = Vec::new();
    for case in cases()
        .into_iter()
        .filter(|case| case.name.starts_with("fs_walks"))
    {
        let scratch = case.scratch.as_ref().expect("a walk's scratch directory");
        let mut on_gro = vec!["run"];
        on_gro.extend(case.flags.iter().map(String::as_str));
        on_gro.extend(["on_fgro.js", case.module.as_str()]);
        on_gro.extend(case.args.iter().map(String::as_str));
        let mut on_node = std::process::Command::new(&node);
        on_node
            .arg(fixtures().join("on_node.js"))
            .arg(&case.module)
            .args(&case.args);
        for (runtime, mut command) in [(BINARY_NAME, fgro_command(&on_gro)), ("node", on_node)] {
            command.env_clear().current_dir(&started_in);
            scratch.make(&started_in);
            let output = spawn(command, b"");
            scratch.remove(&started_in);
            if output.status.success() {
                continue;
            }
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            // the walk's own throw, `fs walk <walk> step <step>: <what>`
            let walks: Vec<String> = stderr
                .lines()
                .filter_map(|line| line.split_once("fs walk ").map(|(_, walk)| walk))
                .filter_map(|walk| walk.split_once(": "))
                .map(|(at, what)| format!("{runtime}: {what} (fs walk {at}, {})", case.name))
                .collect();
            if walks.is_empty() {
                broke.push(format!(
                    "{runtime}: {} exited {} with no walk broken: {stderr}",
                    case.name, output.status
                ));
            }
            broke.extend(walks);
        }
    }
    assert!(broke.is_empty(), "\n{}", broke.join("\n"));
}

/// The variable naming the seeds [`explore_fs_walks`] walks, `<from>..<to>`.
const FS_WALKS: &str = "GRO_FS_WALKS";

/// How many steps each of [`explore_fs_walks`]'s walks takes, fewer than
/// the committed walks of `cases.json` take, so a range of seeds goes
/// further for its time.
const FS_WALK_STEPS: u32 = 40;

/// How many walks one run takes, so a run stays well inside the spawn's
/// deadline.
const FS_WALKS_PER_RUN: u32 = 100;

/// The explorer of `cases/fs_walk.js`, which no gate runs: walks each seed
/// `GRO_FS_WALKS` names on Node and under `gro run`, a run of each for each
/// [`FS_WALKS_PER_RUN`] seeds, and fails on the first seed whose walk
/// differs, naming it and its first step that differs, or that breaks an
/// invariant on either, printing what the walk threw, which names its seed
/// and step. A walk it finds joins `cases/fs_walks_found.js` as its ops,
/// which a change to the draws leaves as they were. It writes in its own
/// copy of the fixtures ([`fixtures_copy`]), as the cases do.
#[test]
#[ignore = "walks fresh seeds on Node and gro: GRO_FS_WALKS=<from>..<to> cargo test -p gro_cli \
            --test host -- --ignored explore_fs_walks"]
fn explore_fs_walks() {
    require_modes_bind("explore_fs_walks");
    let range = std::env::var(FS_WALKS).unwrap_or_else(|_| panic!("{FS_WALKS}=<from>..<to>"));
    let (from, to) = range
        .split_once("..")
        .and_then(|(from, to)| Some((from.parse::<u32>().ok()?, to.parse::<u32>().ok()?)))
        .unwrap_or_else(|| panic!("{FS_WALKS}=<from>..<to>, not {range}"));
    let (_copy, dir) = fixtures_copy("host_explore_walks");
    let scratch = ScratchDir {
        dir: "scratch".to_owned(),
        links: Vec::new(),
        to_unnamed: None,
    };
    let steps = FS_WALK_STEPS.to_string();
    // found before the walks' environment is cleared
    let node = gro_runtime::find_on_path("node", std::env::var("PATH").ok().as_deref())
        .unwrap()
        .expect("a node on PATH");
    let run = |mut command: std::process::Command, side: &str| {
        command.env_clear().current_dir(&dir);
        scratch.make(&dir);
        let output = spawn(command, b"");
        scratch.remove(&dir);
        let stderr = String::from_utf8(output.stderr).unwrap();
        let lines: Vec<String> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        (
            output.status.success() && stderr.is_empty(),
            lines,
            format!("{side}: {stderr}"),
        )
    };
    let mut seed = from;
    while seed < to {
        let count = FS_WALKS_PER_RUN.min(to - seed);
        let walks = ["fs", "walks", &seed.to_string(), &count.to_string(), &steps];
        let mut on_node = std::process::Command::new(&node);
        on_node.arg(fixtures().join("on_node.js")).args(walks);
        let mut gro = vec!["run", "--allow-write=scratch", "on_fgro.js"];
        gro.extend(walks);
        let (node_ok, node_lines, node_stderr) = run(on_node, "node");
        let (gro_ok, gro_lines, gro_stderr) = run(fgro_command(&gro), BINARY_NAME);
        for (node_line, gro_line) in node_lines.iter().zip(&gro_lines) {
            if node_line == gro_line {
                continue;
            }
            let node_walk: Value = serde_json::from_str(node_line).unwrap();
            let gro_walk: Value = serde_json::from_str(gro_line).unwrap();
            let step = |walk: &Value, at: usize| walk["steps"].get(at).cloned();
            // none when the steps agree and only the trees at the end differ
            let at = (0..=FS_WALK_STEPS as usize)
                .find(|at| step(&node_walk, *at) != step(&gro_walk, *at));
            panic!(
                "seed {} differs at {}:\nnode: {}\n{BINARY_NAME}: {}\nnode's tree: {}\n\
                 {BINARY_NAME}'s tree: {}",
                node_walk["seed"],
                at.map_or_else(|| "the end".to_owned(), |at| format!("step {at}")),
                at.and_then(|at| step(&node_walk, at)).unwrap_or_default(),
                at.and_then(|at| step(&gro_walk, at)).unwrap_or_default(),
                node_walk["tree"],
                gro_walk["tree"]
            );
        }
        assert!(
            node_ok && gro_ok && node_lines.len() == gro_lines.len(),
            "a walk of seeds {seed}..{} broke:\n{node_stderr}\n{gro_stderr}",
            seed + count
        );
        seed += count;
    }
}
