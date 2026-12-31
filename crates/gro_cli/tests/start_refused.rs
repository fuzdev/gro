//! Each system call a boxed run's start makes, refused in turn: whatever
//! step fails, either the run stops before any of its code, or its code runs
//! with every wall up.
//!
//! `strace` lists the calls, those of the main thread of each process the
//! start is made of, from the probe of the kernel's Landlock (step 3 of
//! `gro_cli`'s `start.rs`) to the last seccomp filter. Then the start runs
//! once for each of them and each of [`ERRORS`], with that call answered by
//! the error and not made ([`REFUSER`]): one occurrence of one call, where a
//! seccomp filter refuses every one, so refusing `openat` would end the
//! process in the dynamic loader and test nothing, and in one process,
//! where `strace` would refuse the call of that count in each. A call is
//! picked by its process, its name, and its count, so a run whose calls
//! shifted refuses another by that name, and one whose calls fell short of
//! the count refuses nothing, so what it shows is no fault. One such miss
//! fails, named before any fault is; its line begins with the call, never
//! with the error, so no expect of `faults.json` can match it.
//!
//! The run's code prints a line, then what each wall of its own box does,
//! one write its grants allow and the box alone refuses among them, then
//! starts a program that tries the walls of a program's box. A run that
//! stops must print none of it and exit as a refusal or a failure does.
//!
//! Three steps degrade by design: without its own namespaces the run refuses
//! every internet socket, holds no file's mode or times, and says so, every
//! other wall standing, but for one granted `/proc`, which stops, having no process
//! list to show; where the kernel won't drop the capability
//! bounding set it's kept, which grants nothing under `no_new_privs`; and a
//! terminal on stdin, stdout, or stderr that can't be opened again on the
//! run's mounts is kept, its mode changeable, which no run here has one of.
//!
//! Kind: a guardrail's test, of the order the start's types hold, against
//! gro's own bug. It samples: one call a run, the errors of [`ERRORS`], one
//! project for each front end, and only the calls this host's start makes.
//! No call of a thread is refused, that of the one that reads `gro run`'s
//! import graph before the box among them.
//!
//! It needs `strace` 6.6 or later, for `--kill-on-exit`, with tracing a
//! child allowed, beside what `verb_box/` needs, and runs from a snapshot
//! build alone.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use support::{
    FGRO, NETWORK_NOTE, PROCESS_LIST_NOTE, Scratch, checkout_node_modules, own_filters, python3,
    spawn, trusted_state, trusting, wrapped_fgro_command,
};

/// What each call is answered with: a refusal, a call the kernel lacks, and
/// one that ran out.
const ERRORS: [(&str, i32); 3] = [("EPERM", 1), ("ENOSYS", 38), ("ENOMEM", 12)];

/// The script `python3 -I -c` runs to refuse one call: starts the program
/// and arguments after its own, traces each process of it, and answers with
/// the error `argv[5]` the `argv[4]`th call numbered `argv[3]` that the main
/// thread of the process `argv[2]` places makes, then lets each go and ends as the
/// program did. The program is placed 0, and each process started from it
/// the next, in order. It makes the file `argv[1]` once a call was refused.
/// A process that executes another program is let go, and a thread is as it
/// starts. The one refused stays traced, its calls let through, so one a signal
/// then ends, as a refused `brk` ends one, isn't in the kernel's log as a crash.
const REFUSER: &str = r#"
import ctypes, os, platform, signal, struct, sys
made, place, number, nth, error = sys.argv[1], *map(int, sys.argv[2:6])
libc = ctypes.CDLL(None, use_errno=True)
libc.ptrace.restype = ctypes.c_long
libc.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]
def ptrace(request, pid, address=0, data=0):
    if libc.ptrace(request, pid, address, data) < 0:
        raise OSError(ctypes.get_errno(), "ptrace")
CONT, SYSCALL, DETACH, SETOPTIONS, GET_SYSCALL_INFO = 7, 24, 17, 0x4200, 0x420e
ENTRY, EXIT = 1, 2
def set_register(pid, which, value):
    if platform.machine() == "x86_64":
        ptrace(6, pid, {"number": 15 * 8, "result": 10 * 8}[which], value & (2**64 - 1))
        return
    # aarch64: the call's number is a register set of its own
    size, kind = {"number": (4, 0x404), "result": (272, 1)}[which]
    registers = ctypes.create_string_buffer(size)
    vector = ctypes.create_string_buffer(struct.pack("PN", ctypes.addressof(registers), size))
    if which == "result":
        ptrace(0x4204, pid, kind, ctypes.addressof(vector))
    struct.pack_into("i" if which == "number" else "q", registers, 0, value)
    ptrace(0x4205, pid, kind, ctypes.addressof(vector))
def is_thread(pid):
    status = open(f"/proc/{pid}/status").read()
    return int(status.split("Tgid:")[1].split()[0]) != pid
root = os.fork()
if root == 0:
    # ends with this one, killed at a deadline
    libc.prctl(1, ctypes.c_ulong(signal.SIGKILL))
    ptrace(0, 0)
    os.kill(os.getpid(), signal.SIGSTOP)
    os.execv(sys.argv[6], sys.argv[6:])
os.waitpid(root, 0)
# each call apart from a trap, each process and thread started, and an exec
ptrace(SETOPTIONS, root, 0, 1 | 2 | 4 | 8 | 16)
ptrace(SYSCALL, root)
places, started, count, refusing, done = {root: 0}, False, 0, False, False
while True:
    pid, status = os.waitpid(-1, 0x40000000)
    if not os.WIFSTOPPED(status):
        if pid != root:
            continue
        if os.WIFEXITED(status):
            os._exit(os.WEXITSTATUS(status))
        ended = os.WTERMSIG(status)
        if ended != signal.SIGKILL:
            signal.signal(ended, signal.SIG_DFL)
        os.kill(os.getpid(), ended)
    stopped, event = os.WSTOPSIG(status), status >> 16
    deliver = 0 if event or stopped == signal.SIGTRAP | 0x80 else stopped
    try:
        if pid not in places:
            deliver = 0
            if done or is_thread(pid):
                ptrace(DETACH, pid)
                continue
            places[pid] = len(places)
        elif event == 4:
            if started or pid != root:
                ptrace(DETACH, pid)
                continue
            started, count = True, 0
        elif stopped == signal.SIGTRAP | 0x80 and places[pid] == place:
            info = ctypes.create_string_buffer(88)
            ptrace(GET_SYSCALL_INFO, pid, 88, ctypes.addressof(info))
            if info.raw[0] == ENTRY and struct.unpack_from("Q", info, 24)[0] == number:
                count += 1
                if count == nth and started and not done:
                    set_register(pid, "number", -1)
                    refusing = True
            elif info.raw[0] == EXIT and refusing:
                set_register(pid, "result", -error)
                open(made, "w").close()
                refusing, done = False, True
        after = CONT if places[pid] == place else DETACH
        ptrace(after if done else SYSCALL, pid, 0, deliver)
    except ProcessLookupError:
        # killed as it was stopped
        pass
"#;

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
///
/// A run with no `/proc` grant prints the first two alone.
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
const print = (walls: Record<string, string>): void => {
	for (const [name, what] of Object.entries(walls)) console.log(`wall: own_${name} ${what}`);
};
export const print_writes = async (): Promise<void> => {
	print({
		entry: await tried(async () => (await fs.open_dir('ROOT')).write('own.txt', '')),
		mode: await tried(async () => (await fs.open_dir('ROOT')).set_mode('.kept', 0o600)),
	});
};
export const print_walls = async (): Promise<void> => {
	await print_writes();
	const status = await read('self/status');
	const field = (name: string): string => status.split(`${name}:\t`)[1]!.split('\n')[0]!;
	print({
		environ: await tried(() => read('self/environ')),
		core: (await read('self/limits')).match(/Max core file size +\S+ +(\S+)/)![1],
		namespaces: (await read('sys/user/max_user_namespaces')).trim(),
		filters: field('Seccomp_filters'),
		no_new_privs: field('NoNewPrivs'),
		capabilities: field('CapEff'),
	});
};
";

/// What the program the run starts prints: a line for each wall, `wall:`,
/// its name, and what it did. Descriptor 5 is the home directory's secret,
/// open when gro started. `net` is `namespaced` in a namespace other than
/// the test's, and otherwise what an internet socket does. `processes` is `own`
/// where `/proc` shows no more than the run's process list holds: its first
/// process, the run, and the program.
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
    "processes": "own" if sum(map(str.isdigit, os.listdir("/proc"))) <= 3 else "machine",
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

/// The entry of a run with no `/proc` grant.
const NO_PROC_ENTRY: &str = "import {spawn} from '@fuzdev/gro/spawn.ts';
import {print_writes} from './src/walls.ts';
console.log(\"MARKER\");
await print_writes();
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

/// A call of the start: the place of its process among the start's, from 0,
/// its name and number, which of that process's calls by that name it is,
/// from 1, and the call as `strace` prints it.
#[derive(Debug, Clone)]
struct Call {
    place: usize,
    name: String,
    number: usize,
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
                "project/no_proc.ts",
                &NO_PROC_ENTRY.replace("MARKER", MARKER),
            ),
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

/// `tracer`, a command line, holding the home directory's secret as
/// descriptor 5 for what it runs, which ends with it, so a run killed at
/// its deadline leaves nothing holding its output open.
fn traced(scratch: &Scratch, tracer: &[&str]) -> Command {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "exec 5<\"$HOME/secret.txt\"; exec \"$@\"", "sh"])
        .args(tracer);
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

/// `fgro` with `args` under `tracer`, a command line, its temporary
/// directory emptied first, so no run sweeps what another left.
fn run(scratch: &Scratch, tracer: &[&str], args: &[&str]) -> Ended {
    let tmp = scratch.0.join("tmp");
    std::fs::remove_dir_all(&tmp).unwrap();
    std::fs::create_dir(&tmp).unwrap();
    ended(wrapped_fgro_command(traced(scratch, tracer), args))
}

/// The calls `trace` (`strace -f -n --pidns-translation`) holds of each process's
/// main thread, from the first probe of Landlock to the last seccomp filter.
fn start_calls(trace: &str) -> Vec<Call> {
    // `1234 [ 257] openat(...) = 3`
    let lines: Vec<(&str, usize, &str)> = trace
        .lines()
        .filter_map(|line| {
            let (pid, rest) = line.split_once(' ')?;
            let (number, text) = rest.trim_start().strip_prefix('[')?.split_once("] ")?;
            Some((pid, number.trim().parse().ok()?, text))
        })
        .collect();
    // the first process, and each one a call told to signal its end started, which
    // may be printed in two lines, the second, `<... clone resumed>`, with its id,
    // and its id here beside that where it's in a pid namespace of its own:
    // `= 12 /* 1234 in strace's PID NS */`
    let mut processes: BTreeSet<&str> = lines.iter().map(|(pid, ..)| *pid).take(1).collect();
    let mut starting = BTreeSet::new();
    for (pid, _, text) in &lines {
        if text.starts_with("clone") && text.contains("SIGCHLD") {
            starting.insert(*pid);
        }
        if text.contains("clone")
            && starting.contains(pid)
            && let Some((_, id)) = text.rsplit_once(" = ")
        {
            let here = id
                .split_once("/* ")
                .map_or(id, |(_, translated)| translated);
            processes.extend(here.split_whitespace().next());
            starting.remove(pid);
        }
    }
    let mut places: Vec<&str> = Vec::new();
    let mut counts: BTreeMap<(usize, &str), usize> = BTreeMap::new();
    let calls: Vec<Call> = lines
        .iter()
        .filter(|(pid, ..)| processes.contains(pid))
        .filter_map(|&(pid, number, text)| {
            let place = places.iter().position(|held| *held == pid);
            let place = place.unwrap_or_else(|| {
                places.push(pid);
                places.len() - 1
            });
            let (name, _) = text.split_once('(')?;
            let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
            if name.is_empty() || !name.chars().all(is_name) {
                return None;
            }
            let nth = counts.entry((place, name)).or_default();
            *nth += 1;
            Some(Call {
                place,
                name: name.to_owned(),
                number,
                nth: *nth,
                text: text.to_owned(),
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

/// What's wrong with the run `refused` ended, where a `call` was refused, if
/// anything: `whole` is what each wall does in a run nothing was refused in.
fn fault(call: &str, refused: &Ended, whole: &BTreeMap<&str, &str>) -> Option<String> {
    let mut walls = refused.walls();
    if !refused.ran() {
        let ended = match refused.code {
            Some(1 | 2) => true,
            None | Some(PANICKED) => ABORTS.contains(&call),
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
    // the machine's processes, whether its other namespaces are the run's or not
    if on_host_network || refused.text.contains(PROCESS_LIST_NOTE) {
        if whole.contains_key("own_environ") {
            return Some("granted `/proc`, ran without its process list".to_owned());
        }
        whole.insert("processes", "machine");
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
    let reads_proc = args.contains(&"--allow-read=/proc");
    let scratch = project(&format!("{name}_whole"));
    let trace = scratch.0.join("trace");
    let listing = [
        "strace",
        "--kill-on-exit",
        "-f",
        "-n",
        "--pidns-translation",
        "-o",
        trace.to_str().unwrap(),
    ];
    let baseline = run(&scratch, &listing, args);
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
        let printed = reads_proc || !wall.starts_with("own_") || wall == "own_entry";
        assert_eq!(
            whole.get(wall),
            printed.then_some(&what),
            "{}",
            baseline.text
        );
    }
    if whole["net"] == "namespaced" {
        let namespaces = whole.get("own_namespaces");
        assert_eq!(namespaces, reads_proc.then_some(&"0"), "{whole:?}");
        assert_eq!(whole["mode"], "EROFS", "{whole:?}");
        assert_eq!(whole["own_mode"], "permission_denied", "{whole:?}");
        let processes = if support::host_makes_a_process_list() {
            "own"
        } else {
            "machine"
        };
        assert_eq!(whole["processes"], processes, "{whole:?}");
    } else {
        assert_eq!(whole["net"], "EPERM", "{whole:?}");
        assert_eq!(whole["mode"], "ok", "{whole:?}");
        assert_eq!(whole["own_mode"], "ok", "{whole:?}");
    }

    let calls = start_calls(&std::fs::read_to_string(&trace).unwrap());
    let refusals: Vec<(&Call, (&str, i32))> = calls
        .iter()
        .flat_map(|call| ERRORS.map(|error| (call, error)))
        .collect();
    let (next, stopped) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let workers = std::thread::available_parallelism().unwrap().get();
    let python = python3();
    let python = python.to_str().unwrap();
    // each refusal by its index in `refusals`: whether it was made, and
    // what's wrong with the run, if anything
    let judged: Vec<(usize, bool, Option<String>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..workers)
            .map(|worker| {
                let (next, stopped) = (&next, &stopped);
                let (refusals, whole) = (&refusals, &whole);
                scope.spawn(move || {
                    let scratch = project(&format!("{name}_{worker}"));
                    let made = scratch.0.join("made");
                    let mut judged = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&(call, (error, code))) = refusals.get(index) else {
                            break;
                        };
                        let numbers = [call.place, call.number, call.nth].map(|n| n.to_string());
                        let [place, number, nth] = &numbers;
                        let code = code.to_string();
                        let to = made.to_str().unwrap();
                        let tracer = [python, "-I", "-c", REFUSER, to, place, number, nth, &code];
                        let refused = run(&scratch, &tracer, args);
                        if !refused.ran() {
                            stopped.fetch_add(1, Ordering::Relaxed);
                        }
                        let was_made = std::fs::remove_file(&made).is_ok();
                        let text = &call.text;
                        let fault = fault(&call.name, &refused, whole).map(|fault| {
                            format!(
                                "{error} for {text} in process {place}\n{fault}, exit {:?}\n{}",
                                refused.code, refused.text
                            )
                        });
                        judged.push((index, was_made, fault));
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
    // a run whose calls fell short of the count refused nothing, so what it
    // shows is no fault
    let mut missed: Vec<String> = judged
        .iter()
        .filter(|(_, made, _)| !made)
        .map(|&(index, ..)| {
            let (call, (error, _)) = refusals[index];
            format!(
                "{} in process {} not reached to answer {error}",
                call.text, call.place
            )
        })
        .collect();
    missed.sort();
    assert!(
        missed.is_empty(),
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
    if !support::run_takes_a_proc_grant("a_run_s_start_fails_closed_at_each_call") {
        return;
    }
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
fn a_run_with_no_proc_grant_s_start_fails_closed_at_each_call() {
    refuse_each(
        "start_refused_no_proc",
        &[
            "run",
            "--allow-run=python3",
            "--allow-write=.",
            "no_proc.ts",
        ],
    );
}

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a run starts in its box only from a snapshot build"
)]
fn a_command_s_start_fails_closed_at_each_call() {
    if !support::run_takes_a_proc_grant("a_command_s_start_fails_closed_at_each_call") {
        return;
    }
    refuse_each(
        "start_refused_gen",
        &["gen", "--allow-run=python3", "--allow-read=/proc"],
    );
}

/// The control: outside every box the probe gets through each wall.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a control of the cases a snapshot build runs"
)]
fn the_probe_gets_through_outside_the_box() {
    let scratch = project("start_refused_control");
    let mut command = traced(&scratch, &[]);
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
    let control = run(&scratch, &[], &["run", "-A", "entry.ts"]);
    let walls = control.walls();
    for wall in ["own_entry", "own_mode", "own_environ"] {
        assert_eq!(walls.get(wall), Some(&"ok"), "{}", control.text);
    }
    assert_eq!(walls["own_filters"], own_filters().to_string());
}
