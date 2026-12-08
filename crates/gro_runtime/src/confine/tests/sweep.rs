//! Eval's seccomp filters in the kernel, every call they refuse: the two
//! programs eval's box installs (`seccomp_filters`), handed to `python3`,
//! which installs them in its own process as the box installs them, the
//! killing one first, then makes each call the interpreter reads as
//! refused, so the kernel answers each as the tables say. The calls are
//! generated from the filters: every number of the run's table
//! (`denylist::FAMILIES`, which classifies every `x86_64` number), numbers
//! past its highest, and two x32 ones, each with `0x7fffffff` then `1`s for
//! its arguments, naming no process, descriptor, or mapped address, each
//! made in a child of its own that installs the filters and is ended after
//! ten seconds, so a call the filters fail to refuse acts on nothing outside
//! that child. A killed call ends its child with `SIGSYS`.
//!
//! Eval runs no code but JS, so no program in its box can make a call: this
//! is the filters in the kernel, not the box's own process. A call the
//! allowlist allows isn't made. The calls a kernel may run without
//! consulting any filter ([`UNFILTERED`]) are decided as refused but made
//! apart, under both filters, and held only to failing as the kernel
//! decides: an error, or the child ended by `SIGILL`.
//!
//! The control: the calls both eval's filters and the run's table refuse,
//! and those the killing filter kills, each made with the same arguments in
//! a child of its own outside every filter, where the kernel kills none
//! and answers each as it does, and the calls every kernel has
//! ([`LIVE_CALLS`]) otherwise than `ENOSYS`. A call the kernel lacks answers
//! `ENOSYS` there too, and its row proves only that the call fails.

use std::collections::BTreeMap;
use std::process::Command;

use seccompiler::sock_filter;

use super::bpf::{audit_arch, decide};
use crate::confine::Jit;
use crate::confine::seccomp::denylist::{FAMILIES, UNASSIGNED, UNFILTERED, Verdict};
use crate::confine::seccomp::seccomp_filters;

/// Calls every `x86_64` kernel has, all killed in eval's box, which the
/// control's kernel must answer otherwise than `ENOSYS`, so an attempt
/// that never reaches the kernel fails the control.
const LIVE_CALLS: [libc::c_long; 5] = [
    libc::SYS_execve,
    libc::SYS_execveat,
    libc::SYS_ptrace,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
];

/// Every call's arguments, as a register holds each: `0x7fffffff`, which
/// names no process (`pid_max` is at most 2^22), descriptor, or mapped
/// address, then `1`s.
const ARGS: [u64; 6] = [0x7fff_ffff, 1, 1, 1, 1, 1];

/// The program that makes the calls: its first argument the mode, `boxed`
/// (each call in a forked child that arms a ten-second alarm, installs the
/// filters, then calls, the fork made before the filters, which refuse
/// one) or `control` (each call in a forked child, outside every filter);
/// its second the filters, a JSON array of programs, each an array of
/// `[code, jt, jf, k]`; then the call numbers. It prints `<number>
/// <outcome>` for each, `ok` or the error's name, or the signal that ended
/// its child.
const CALLER: &str = r#"
import ctypes, errno, json, os, signal, struct, sys
mode, programs, numbers = sys.argv[1], json.loads(sys.argv[2]), [int(n) for n in sys.argv[3:]]
libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
ulong = ctypes.c_ulong
class Program(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
def install():
    held = []
    assert libc.prctl(38, ulong(1), ulong(0), ulong(0), ulong(0)) == 0
    for program in programs:
        code = b"".join(struct.pack("HBBI", *instruction) for instruction in program)
        buffer = ctypes.create_string_buffer(code)
        held.append(buffer)
        made = Program(len(program), ctypes.cast(buffer, ctypes.c_void_p))
        assert libc.prctl(22, ulong(2), ctypes.byref(made), ulong(0), ulong(0)) == 0
    return held
def call(number):
    result = libc.syscall(ctypes.c_long(number), ctypes.c_long(0x7fffffff), *[ctypes.c_long(1)] * 5)
    if result >= 0:
        return "ok"
    return errno.errorcode.get(ctypes.get_errno(), str(ctypes.get_errno()))
def forked(number):
    read_end, write_end = os.pipe()
    child = os.fork()
    if child == 0:
        os.close(read_end)
        os.write(write_end, call(number).encode())
        os._exit(0)
    os.close(write_end)
    told = os.read(read_end, 64).decode()
    os.close(read_end)
    _, status = os.waitpid(child, 0)
    if os.WIFSIGNALED(status):
        return signal.Signals(os.WTERMSIG(status)).name
    return told
def boxed(number):
    read_end, write_end = os.pipe()
    child = os.fork()
    if child == 0:
        os.close(read_end)
        signal.alarm(10)
        held = install()
        os.write(write_end, call(number).encode())
        os._exit(0)
    os.close(write_end)
    told = os.read(read_end, 64).decode()
    os.close(read_end)
    _, status = os.waitpid(child, 0)
    if os.WIFSIGNALED(status):
        return signal.Signals(os.WTERMSIG(status)).name
    return told
if mode == "control":
    lines = [f"{number} {forked(number)}" for number in numbers]
else:
    lines = [f"{number} {boxed(number)}" for number in numbers]
sys.stdout.write("".join(line + "\n" for line in lines))
"#;

/// `python3` running [`CALLER`] in `mode` with `filters` over `numbers`:
/// its exit status's signal, if one ended it, and each number's outcome.
fn caller(
    mode: &str,
    filters: &[&[sock_filter]],
    numbers: &[u32],
) -> (Option<i32>, BTreeMap<u32, String>) {
    use std::os::unix::process::ExitStatusExt as _;
    let programs: Vec<Vec<[u32; 4]>> = filters
        .iter()
        .map(|filter| {
            filter
                .iter()
                .map(|op| [op.code.into(), op.jt.into(), op.jf.into(), op.k])
                .collect()
        })
        .collect();
    let output = Command::new("python3")
        .args(["-I", "-c", CALLER, mode])
        .arg(serde_json::to_string(&programs).unwrap())
        .args(numbers.iter().map(u32::to_string))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let outcomes = stdout
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(number, outcome)| (number.parse().unwrap(), outcome.to_owned()))
        .collect();
    (output.status.signal(), outcomes)
}

/// Whether `outcome` is how a kernel fails a call of [`UNFILTERED`], with
/// the filters or without them: an error, or its child ended by `SIGILL`.
fn fails_unfiltered(outcome: &str) -> bool {
    outcome == "SIGILL" || outcome.starts_with('E')
}

/// Every number the sweep decides and makes: each of the run's table, its unassigned
/// ones among them, but [`UNFILTERED`], then numbers past its highest, up to
/// the bit that marks an x32 call, and the x32 numbers of `getpid` (39)
/// and `execve` (520), each with that bit.
fn numbers() -> Vec<u32> {
    let mut numbers: Vec<u32> = FAMILIES
        .iter()
        .flat_map(|family| family.calls.iter())
        .map(|call| call.nr)
        .chain(UNASSIGNED)
        .collect();
    numbers.sort_unstable();
    let highest = numbers.last().copied().unwrap_or(0);
    numbers.retain(|nr| !UNFILTERED.contains(nr));
    numbers.extend([
        highest + 1,
        highest + 100,
        0x3fff_ffff,
        0x4000_0000 | 0x27,
        0x4000_0000 | 0x208,
    ]);
    numbers
}

/// The numbers the run's table refuses whatever their arguments.
fn refused_by_the_run() -> Vec<u32> {
    FAMILIES
        .iter()
        .filter(|family| matches!(family.verdict, Verdict::Refuse(_)))
        .flat_map(|family| family.calls.iter().map(|call| call.nr))
        .chain(UNASSIGNED)
        .collect()
}

/// Every call eval's filters refuse, in either engine's box, fails in the
/// kernel as the interpreter reads the filters: `ENOSYS` from the
/// allowlist, the process ended by `SIGSYS` for one the killing filter
/// kills; outside every filter the kernel answers them otherwise. Each call
/// a kernel may run past every filter fails in either box too, as the
/// kernel decides.
#[test]
fn the_kernel_refuses_every_call_eval_refuses() {
    const ENOSYS: u32 = libc::SECCOMP_RET_ERRNO | libc::ENOSYS.unsigned_abs();
    const KILL: u32 = libc::SECCOMP_RET_KILL_PROCESS;
    const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;
    let arch = audit_arch();
    let mut controlled = Vec::new();
    for jit in [Jit::Off, Jit::On] {
        let [killing, allowing] = seccomp_filters(jit).unwrap();
        let filters: [&[sock_filter]; 2] = [&killing, &allowing];
        let (mut refused, mut killed) = (Vec::new(), Vec::new());
        for nr in numbers() {
            let call = libc::c_long::from(nr);
            match (
                decide(&killing, arch, call, ARGS),
                decide(&allowing, arch, call, ARGS),
            ) {
                (KILL, _) => killed.push(nr),
                (ALLOW, ENOSYS) => refused.push(nr),
                (ALLOW, ALLOW) => {}
                other => panic!("{jit:?}: {nr} decided {other:x?}"),
            }
        }
        for nr in UNFILTERED {
            let call = libc::c_long::from(nr);
            assert_eq!(
                (
                    decide(&killing, arch, call, ARGS),
                    decide(&allowing, arch, call, ARGS)
                ),
                (ALLOW, ENOSYS),
                "{jit:?}: {nr}"
            );
        }
        assert!(!refused.is_empty() && !killed.is_empty(), "{jit:?}");
        let made: Vec<u32> = refused.iter().chain(&killed).copied().collect();
        let (signal, outcomes) = caller("boxed", &filters, &made);
        assert_eq!(signal, None, "{jit:?}: {outcomes:?}");
        let expected: BTreeMap<u32, String> = refused
            .iter()
            .map(|nr| (*nr, "ENOSYS".to_owned()))
            .chain(killed.iter().map(|nr| (*nr, "SIGSYS".to_owned())))
            .collect();
        assert_eq!(outcomes, expected, "{jit:?}");
        let (signal, outcomes) = caller("boxed", &filters, &UNFILTERED);
        assert_eq!(signal, None, "{jit:?}: {outcomes:?}");
        assert_eq!(
            outcomes.keys().copied().collect::<Vec<_>>(),
            UNFILTERED,
            "{jit:?}: {outcomes:?}"
        );
        assert!(
            outcomes.values().all(|outcome| fails_unfiltered(outcome)),
            "{jit:?}, the calls a kernel may run past every filter: {outcomes:?}"
        );
        let run_refuses = refused_by_the_run();
        controlled.extend(
            refused
                .into_iter()
                .filter(|nr| run_refuses.contains(nr))
                .chain(killed),
        );
    }
    controlled.sort_unstable();
    controlled.dedup();
    let (signal, outcomes) = caller("control", &[], &controlled);
    assert_eq!(signal, None, "{outcomes:?}");
    assert_eq!(
        outcomes.keys().copied().collect::<Vec<_>>(),
        controlled,
        "{outcomes:?}"
    );
    let failed: Vec<(&u32, &String)> = outcomes
        .iter()
        .filter(|(_, outcome)| {
            outcome.starts_with("SIG") || !(outcome.starts_with('E') || *outcome == "ok")
        })
        .collect();
    assert!(failed.is_empty(), "outside every filter: {failed:?}");
    for call in LIVE_CALLS {
        let nr = u32::try_from(call).unwrap();
        let outcome = outcomes.get(&nr).map(String::as_str);
        assert!(
            outcome.is_some_and(|outcome| outcome != "ENOSYS"),
            "outside every filter, {nr}: {outcome:?}"
        );
    }
}
