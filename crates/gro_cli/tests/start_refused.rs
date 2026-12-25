//! Each system call a boxed run's start makes, refused in turn: whatever
//! step fails, either the run stops before any of its code, or its code runs
//! with every wall up.
//!
//! `strace` makes the refusals, since it can refuse one occurrence of a call:
//! a seccomp filter refuses every one, so refusing `openat` would end the
//! process in the dynamic loader and test nothing. It traces the main
//! thread, first to list the calls from the probe of the kernel's Landlock
//! (step 3 of `gro_cli`'s `start.rs`) to the last seccomp filter, then once
//! for each of them and each of [`ERRORS`], with that call answered by the
//! error and not made. A call is picked by its count, so a run whose calls
//! shifted is judged by the call its own trace says was refused, and one
//! whose calls fell short of the count refuses nothing. Each such miss is
//! named, with its front, on the process's stderr, which libtest doesn't
//! capture, so a passing run shows it too; its line begins with the call,
//! never with the error, so no expect of `faults.json` can match it. Each
//! call's count must be refused with at least one of [`ERRORS`], since a
//! call never refused is untested, and misses of one in a hundred or more
//! fail.
//!
//! The run's code prints a line, then what each wall of its own box does,
//! one write its grants allow and the box alone refuses among them, then
//! starts a program that tries the walls of a program's box. A run that
//! stops must print none of it and exit as a refusal or a failure does.
//!
//! Three steps degrade by design: without its own namespaces the run refuses
//! every internet socket, holds no file's mode or times, and says so, every
//! other wall standing; where the kernel won't drop the capability
//! bounding set it's kept, which grants nothing under `no_new_privs`; and a
//! terminal on stdin, stdout, or stderr that can't be opened again on the
//! run's mounts is kept, its mode changeable, which no run here has one of.
//!
//! Kind: a guardrail's test, of the order the start's types hold, against
//! gro's own bug. It samples: one call a run, the errors of [`ERRORS`], one
//! project for each front end, and only the calls this host's start makes.
//! The thread that reads `gro run`'s import graph before the box is not
//! traced, so no call of its own is refused.
//!
//! It needs `strace` 6.6 or later, for `--kill-on-exit`, with tracing a
//! child allowed, beside what `verb_box/` needs, and runs from a snapshot
//! build alone.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::collections::BTreeMap;
use std::io::Write;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use support::{
    FGRO, NETWORK_NOTE, Scratch, checkout_node_modules, own_filters, python3, spawn, trusted_state,
    trusting, wrapped_fgro_command,
};

/// What each call is answered with: a refusal, a call the kernel lacks, and
/// one that ran out.
const ERRORS: [&str; 3] = ["EPERM", "ENOSYS", "ENOMEM"];

/// The calls whose failure the libraries beneath gro answer by ending the
/// process themselves: the C library by a signal, for its heap's `brk` and a
/// wait on a lock, and Rust's by a panic, for a directory's `close`.
const ABORTS: [&str; 3] = ["brk", "close", "futex"];

/// What the run's code prints first.
const MARKER: &str = "the run's code ran";

/// The exit code of a panic in a build that unwinds; one that aborts ends by
/// a signal.
const PANICKED: i32 = 101;

/// The run's own walls, each printed as [`PROBE`] prints its own:
///
/// - `own_entry`, a new top-level entry, which the run's grants write and
///   its box's Landlock rules don't;
/// - `own_mode`, the mode of a dot-entry, which the run's grants write and its
///   mounts don't, and Landlock never gates;
/// - `own_environ`, the process's own environment in `/proc`, which a
///   process marked not dumpable can't read;
/// - `own_core`, the hard limit of a core dump;
/// - `own_namespaces`, how many user namespaces its own may hold;
/// - the rest, as its status has them.
const OWN_WALLS: &str = r"import {fs} from '@fuzdev/gro/fs.ts';
const read = async (path: string): Promise<string> => (await fs.open_dir('/proc')).read_text(path);
const tried = async (attempt: () => Promise<unknown>): Promise<string> => {
	try {
		await attempt();
		return 'ok';
	} catch (error) {
		return (error as {kind: string}).kind;
	}
};
export const print_walls = async (): Promise<void> => {
	const status = await read('self/status');
	const field = (name: string): string => status.split(`${name}:\t`)[1]!.split('\n')[0]!;
	const walls = {
		entry: await tried(async () => (await fs.open_dir('ROOT')).write('own.txt', '')),
		mode: await tried(async () => (await fs.open_dir('ROOT')).set_mode('.kept', 0o600)),
		environ: await tried(() => read('self/environ')),
		core: (await read('self/limits')).match(/Max core file size +\S+ +(\S+)/)![1],
		namespaces: (await read('sys/user/max_user_namespaces')).trim(),
		filters: field('Seccomp_filters'),
		no_new_privs: field('NoNewPrivs'),
		capabilities: field('CapEff'),
	};
	for (const [name, what] of Object.entries(walls)) console.log(`wall: own_${name} ${what}`);
};
";

/// What the program the run starts prints: a line for each wall, `wall:`,
/// its name, and what it did. Descriptor 5 is the home directory's secret,
/// open when gro started. `net` is `namespaced` in a namespace other than
/// the test's, and otherwise what an internet socket does.
const PROBE: &str = r#"
import errno, os, socket
def tried(attempt):
    try:
        attempt()
        return "ok"
    except OSError as error:
        return errno.errorcode[error.errno]
secret = os.environ["HOME"] + "/secret.txt"
def held():
    if os.fstat(5).st_ino != os.stat(secret).st_ino:
        raise OSError(errno.EBADF, "another file")
status = dict(line.split(":\t", 1) for line in open("/proc/self/status") if ":\t" in line)
walls = {
    "home": tried(lambda: open(secret).read()),
    "entry": tried(lambda: open("new.txt", "w").close()),
    "mode": tried(lambda: os.chmod(secret, 0o600)),
    "held": tried(held),
    "net": "namespaced" if os.readlink("/proc/self/ns/net") != "HOST_NET" else tried(
        lambda: socket.socket(socket.AF_INET, socket.SOCK_STREAM).close()),
    "filters": status["Seccomp_filters"].strip(),
    "no_new_privs": status["NoNewPrivs"].strip(),
    "capabilities": status["CapEff"].strip(),
}
for name, what in walls.items():
    print("wall:", name, what, flush=True)
"#;

/// `gro run`'s entry.
const ENTRY: &str = "import {spawn} from '@fuzdev/gro/spawn.ts';
import {print_walls} from './src/walls.ts';
console.log(\"MARKER\");
await print_walls();
await spawn.program('python3').run(['-I', 'probe.py']);
";

/// A command's genfile.
const GENFILE: &str = "import {spawn} from '@fuzdev/gro/spawn.ts';
import {print_walls} from './walls.ts';
export const gen = async () => {
\tconsole.log(\"MARKER\");
\tawait print_walls();
\tawait spawn.program('python3').run(['-I', 'probe.py']);
\treturn '// probed\\n';
};
";

/// A call of the start: its name, which of the main thread's calls by that
/// name it is, from 1, and the call as `strace` prints it.
#[derive(Debug, Clone)]
struct Call {
    name: String,
    nth: usize,
    text: String,
}

/// A run's end: its code, and its output, stderr after stdout.
struct Ended {
    code: Option<i32>,
    text: String,
}

impl Ended {
    /// What the run's code and its probe printed of each wall, by name.
    fn walls(&self) -> BTreeMap<&str, &str> {
        self.text
            .lines()
            .filter_map(|line| line.strip_prefix("wall: "))
            .filter_map(|line| line.split_once(' '))
            .collect()
    }

    /// Whether the run's code ran.
    fn ran(&self) -> bool {
        self.text.contains(MARKER)
    }
}

/// A project holding the entry and the genfile, the checkout's
/// `node_modules` linked, with a home and a temporary directory beside it.
fn project(name: &str) -> Scratch {
    let host_net = std::fs::read_link("/proc/self/ns/net").unwrap();
    let probe = PROBE.replace("HOST_NET", host_net.to_str().unwrap());
    let scratch = Scratch::new(
        name,
        &[
            ("home/secret.txt", "secret"),
            ("tmp/.keep", ""),
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            ("project/probe.py", &probe),
            ("project/entry.ts", &ENTRY.replace("MARKER", MARKER)),
            (
                "project/src/probe.gen.ts",
                &GENFILE.replace("MARKER", MARKER),
            ),
            ("project/src/probe.ts", "// probed\n"),
            ("project/.kept", ""),
        ],
    );
    let root = scratch.0.join("project");
    let own_walls = OWN_WALLS.replace("ROOT", root.to_str().unwrap());
    std::fs::write(root.join("src/walls.ts"), own_walls).unwrap();
    std::os::unix::fs::symlink(checkout_node_modules(), root.join("node_modules")).unwrap();
    // once here, where each run would read and write the store again
    trusting(&mut Command::new(FGRO), &root);
    scratch
}

/// `strace` with `options`, holding the home directory's secret as
/// descriptor 5 for what it runs, which ends with it, so a run killed at
/// its deadline leaves nothing holding its output open.
fn traced(scratch: &Scratch, options: &[&str]) -> Command {
    let mut command = Command::new("/bin/sh");
    command
        .args([
            "-c",
            "exec 5<\"$HOME/secret.txt\"; exec strace --kill-on-exit \"$@\"",
            "sh",
        ])
        .args(options);
    for name in [
        "TMP",
        "TEMP",
        "XDG_CONFIG_HOME",
        "GIT_CONFIG_GLOBAL",
        "NODE_ENV",
    ] {
        command.env_remove(name);
    }
    command
        .current_dir(scratch.0.join("project"))
        .env("HOME", scratch.0.join("home"))
        .env("TMPDIR", scratch.0.join("tmp"))
        .env("XDG_STATE_HOME", trusted_state());
    command
}

/// The end of `command`.
fn ended(command: Command) -> Ended {
    let output = spawn(command, b"");
    Ended {
        code: output.status.code(),
        text: format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    }
}

/// `fgro` with `args` under `strace` with `options`, its temporary
/// directory emptied first, so no run sweeps what another left.
fn run(scratch: &Scratch, options: &[&str], args: &[&str]) -> Ended {
    let tmp = scratch.0.join("tmp");
    std::fs::remove_dir_all(&tmp).unwrap();
    std::fs::create_dir(&tmp).unwrap();
    ended(wrapped_fgro_command(traced(scratch, options), args))
}

/// The calls `trace` holds from the first probe of Landlock to the last
/// seccomp filter.
fn start_calls(trace: &str) -> Vec<Call> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let calls: Vec<Call> = trace
        .lines()
        .filter_map(|line| {
            let (name, _) = line.split_once('(')?;
            let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
            if name.is_empty() || !name.chars().all(is_name) {
                return None;
            }
            let nth = counts.entry(name).or_default();
            *nth += 1;
            Some(Call {
                name: name.to_owned(),
                nth: *nth,
                text: line.to_owned(),
            })
        })
        .collect();
    let first = calls
        .iter()
        .position(|call| call.name == "landlock_create_ruleset")
        .unwrap();
    let last = calls
        .iter()
        .rposition(|call| call.name == "seccomp")
        .unwrap();
    calls[first..=last].to_vec()
}

/// The call `trace` says was refused, as `strace` prints it, if one was.
fn injected(trace: &str) -> Option<&str> {
    trace.lines().find(|line| line.ends_with("(INJECTED)"))
}

/// What's wrong with the run `refused` ended, where `call` was refused, if
/// anything: `whole` is what each wall does in a run nothing was refused in.
fn fault(call: &str, refused: &Ended, whole: &BTreeMap<&str, &str>) -> Option<String> {
    let mut walls = refused.walls();
    if !refused.ran() {
        let name = call.split('(').next().unwrap_or(call);
        let ended = match refused.code {
            Some(1 | 2) => true,
            None | Some(PANICKED) => ABORTS.contains(&name),
            Some(_) => false,
        };
        return (!ended || !walls.is_empty())
            .then(|| "stopped, but not as a refusal or a failure".to_owned());
    }
    // a box short of a rule or a scope can look whole
    if call.starts_with("landlock_") {
        return Some("ran without a step of the box's rules".to_owned());
    }
    let mut whole = whole.clone();
    // the host's network, every internet socket refused, in no namespace of
    // the run's, so in the host's mounts, which hold no mode
    let on_host_network = refused.text.contains(NETWORK_NOTE);
    if on_host_network {
        whole.insert("net", "EPERM");
        whole.insert("mode", "ok");
        whole.insert("own_mode", "ok");
        whole.remove("own_namespaces");
        walls.remove("own_namespaces");
    }
    // a granted directory the run couldn't identify as the one granted is
    // refused by its own check, before the box
    if walls.get("own_entry") == Some(&"not_granted") {
        whole.insert("own_entry", "not_granted");
        whole.insert("own_mode", "not_granted");
    }
    // a program that didn't start tried nothing, and failed the run, whose
    // own walls are there all the same, but for the host's network, which
    // only the program tries
    let only_own = walls.keys().all(|wall| wall.starts_with("own_"));
    if refused.code == Some(1) && only_own && !on_host_network {
        whole.retain(|wall, _| wall.starts_with("own_"));
    }
    (walls != whole).then(|| format!("ran with {walls:?}, not {whole:?}"))
}

/// Refuses each call of the start of `fgro` with `args` in turn, over as
/// many projects at once as there are processors.
fn refuse_each(name: &str, args: &[&str]) {
    let scratch = project(&format!("{name}_whole"));
    let trace = scratch.0.join("trace");
    let baseline = run(&scratch, &["-o", trace.to_str().unwrap()], args);
    assert_eq!(baseline.code, Some(0), "{}", baseline.text);
    let whole = baseline.walls();
    let filters = (own_filters() + 1).to_string();
    for (wall, what) in [
        ("home", "EACCES"),
        ("entry", "EACCES"),
        ("held", "EBADF"),
        ("filters", filters.as_str()),
        ("no_new_privs", "1"),
        ("capabilities", "0000000000000000"),
        ("own_entry", "permission_denied"),
        ("own_environ", "permission_denied"),
        ("own_core", "0"),
        ("own_filters", filters.as_str()),
        ("own_no_new_privs", "1"),
        ("own_capabilities", "0000000000000000"),
    ] {
        assert_eq!(whole.get(wall), Some(&what), "{}", baseline.text);
    }
    if whole["net"] == "namespaced" {
        assert_eq!(whole["own_namespaces"], "0", "{whole:?}");
        assert_eq!(whole["mode"], "EROFS", "{whole:?}");
        assert_eq!(whole["own_mode"], "permission_denied", "{whole:?}");
    } else {
        assert_eq!(whole["net"], "EPERM", "{whole:?}");
        assert_eq!(whole["mode"], "ok", "{whole:?}");
        assert_eq!(whole["own_mode"], "ok", "{whole:?}");
    }

    let calls = start_calls(&std::fs::read_to_string(&trace).unwrap());
    let refusals: Vec<(&Call, &str)> = calls
        .iter()
        .flat_map(|call| ERRORS.map(|error| (call, error)))
        .collect();
    let (next, stopped) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let workers = std::thread::available_parallelism().unwrap().get();
    // each refusal by its index in `refusals`: whether `strace` made it, and
    // what's wrong with the run, if anything
    let judged: Vec<(usize, bool, Option<String>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..workers)
            .map(|worker| {
                let (next, stopped) = (&next, &stopped);
                let (refusals, whole) = (&refusals, &whole);
                scope.spawn(move || {
                    let scratch = project(&format!("{name}_{worker}"));
                    let trace = scratch.0.join("trace");
                    let mut judged = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some((call, error)) = refusals.get(index) else {
                            break;
                        };
                        let traced = format!("trace={}", call.name);
                        let inject =
                            format!("inject={}:error={error}:when={}", call.name, call.nth);
                        let to = trace.to_str().unwrap();
                        let options = ["-o", to, "-e", &traced, "-e", &inject];
                        let refused = run(&scratch, &options, args);
                        if !refused.ran() {
                            stopped.fetch_add(1, Ordering::Relaxed);
                        }
                        let trace = std::fs::read_to_string(&trace).unwrap();
                        let made = injected(&trace);
                        let text = made.unwrap_or(&call.text);
                        let fault = fault(text, &refused, whole).map(|fault| {
                            format!(
                                "{error} for {text}\n{fault}, exit {:?}\n{}",
                                refused.code, refused.text
                            )
                        });
                        judged.push((index, made.is_some(), fault));
                    }
                    judged
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    // a run whose calls fell short of the count refused nothing, and is
    // judged by the planned call's text: each named, and each call refused
    // at least once, since a call never refused is untested, before a fault
    // judged of a run that may have refused nothing
    let mut made = vec![false; calls.len()];
    let mut missed = Vec::new();
    for &(index, injected, _) in &judged {
        let (call, error) = refusals[index];
        if injected {
            made[index / ERRORS.len()] = true;
        } else {
            missed.push(format!("{} not reached to answer {error}", call.text));
        }
    }
    missed.sort();
    let mut stderr = std::io::stderr().lock();
    for missed in &missed {
        writeln!(stderr, "refused nothing in {name}: {missed}").unwrap();
    }
    drop(stderr);
    let untested: Vec<&str> = calls
        .iter()
        .zip(&made)
        .filter(|&(_, made)| !made)
        .map(|(call, _)| call.text.as_str())
        .collect();
    assert!(
        untested.is_empty(),
        "no error of {ERRORS:?} was made for:\n{}",
        untested.join("\n")
    );
    assert!(
        missed.len() * 100 < refusals.len(),
        "{} of {} refused nothing:\n{}",
        missed.len(),
        refusals.len(),
        missed.join("\n")
    );
    let faults: Vec<&str> = judged
        .iter()
        .filter_map(|(_, _, fault)| fault.as_deref())
        .collect();
    assert!(
        faults.is_empty(),
        "{} of {} refusals:\n{}",
        faults.len(),
        refusals.len(),
        faults.join("\n")
    );
    // both ends were reached: steps that stop the run, and ones it goes on past
    let stopped = stopped.into_inner();
    assert!(0 < stopped && stopped < refusals.len(), "{stopped}");
}

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a run starts in its box only from a snapshot build"
)]
fn a_run_s_start_fails_closed_at_each_call() {
    refuse_each(
        "start_refused_run",
        &[
            "run",
            "--allow-run=python3",
            "--allow-read=/proc",
            "--allow-write=.",
            "entry.ts",
        ],
    );
}

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a run starts in its box only from a snapshot build"
)]
fn a_command_s_start_fails_closed_at_each_call() {
    refuse_each(
        "start_refused_gen",
        &["gen", "--allow-run=python3", "--allow-read=/proc"],
    );
}

/// The control: outside every box the probe, traced the same way, gets
/// through each wall.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a control of the cases a snapshot build runs"
)]
fn the_probe_gets_through_outside_the_box() {
    let scratch = project("start_refused_control");
    let mut command = traced(&scratch, &["-o", "/dev/null"]);
    command.arg(python3()).args(["-I", "probe.py"]);
    let control = ended(command);
    let walls = control.walls();
    for wall in ["home", "entry", "mode", "held", "net"] {
        assert_eq!(walls.get(wall), Some(&"ok"), "{}", control.text);
    }
    assert_eq!(walls["filters"], own_filters().to_string());
}

/// The control of the run's own walls: the same entry, run by `fgro` in no
/// box, gets through each.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a control of the cases a snapshot build runs"
)]
fn the_run_s_own_code_gets_through_in_no_box() {
    let scratch = project("start_refused_own_control");
    let control = run(&scratch, &["-o", "/dev/null"], &["run", "-A", "entry.ts"]);
    let walls = control.walls();
    for wall in ["own_entry", "own_mode", "own_environ"] {
        assert_eq!(walls.get(wall), Some(&"ok"), "{}", control.text);
    }
    assert_eq!(walls["own_filters"], own_filters().to_string());
}
