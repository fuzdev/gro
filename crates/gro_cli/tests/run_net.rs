//! `gro run --allow-net=`, from its command line on: what a run granted a host
//! reaches, what it and its programs don't, the network helper its start starts, what
//! ends the run where that fails, how the two end, the runs that have none, the one
//! refused where the machine makes it no process list, and what a person who types the
//! helper's argument gets. The helper itself, its box, and what a fetch does are
//! `net_helper`'s.
//!
//! A run starts in its box only from a snapshot build, so most of these run from
//! `cargo xtask build --verify` and are ignored in a plain `cargo test`. They need
//! Landlock ABI 6, `python3`, and `prlimit`, for a user who isn't root, and
//! where a process may make namespaces, `unshare`. Every server is on loopback.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::io::Write as _;
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;

use gro_runtime::net_helper::HELPER_ARG;
use gro_runtime::net_helper::testing::first_message;
use gro_runtime::net_testing::site::Site;
use gro_runtime::net_testing::tls_server::{AUTHORITY, Serving};
use gro_sys::helper::{control_pair, send};
use support::{
    DEADLINE, FILTER_ENOSYS, FILTER_EPERM, FirstProcess, GRO_FALLBACK, GRO_TEST_UNBOXED,
    KillOnDrop, NETWORK_NOTE, PROCESS_LIST_NOTE, SYS_LANDLOCK_CREATE_RULESET, Scratch,
    fgro_command, first_process_command, helper_of, helpers_of, host_namespace_probe,
    needs_a_process_list, processes, refusing_a_process_list, refusing_namespaces, runs,
    seccomp_refusing, signal, spawn, stat, wait_bounded, wait_until, wrapped_fgro_command,
};

/// `setsid`, which the helper calls as it starts and the run never does, and
/// `epoll_create1`, which the helper calls before it says anything and the run
/// after it has heard.
#[cfg(target_arch = "x86_64")]
const SYS_SETSID: u32 = 112;
#[cfg(target_arch = "aarch64")]
const SYS_SETSID: u32 = 157;
#[cfg(target_arch = "x86_64")]
const SYS_EPOLL_CREATE1: u32 = 291;
#[cfg(target_arch = "aarch64")]
const SYS_EPOLL_CREATE1: u32 = 20;

/// The signals that stop a process and continue it, by Linux's numbers, `libc`
/// being no dependency of the tests.
const SIGSTOP: i32 = 19;
const SIGCONT: i32 = 18;

/// What a run whose helper didn't start prints, before why.
const NO_HELPER: &str =
    "error: failed to start the gro process that reaches the network for the run: ";

/// A project of programs. `main.mjs` prints what `net.fetch` gives of each of
/// its arguments, or why it gives nothing; `waits.mjs` of its one argument, then
/// again once there's a file `ask`; `idles.mjs` what `net` is, then goes on;
/// `ends.mjs` the same, then ends as its argument says once there's a file `ask`;
/// `plain.mjs`, which imports no `net`, goes on; `top.mjs` lets its fetch's error end
/// the run; `narrowed.mjs` does by a handle narrowed to the hosts its other arguments
/// name; `narrows.mjs` narrows its first argument's handle, the run's own, one narrowed
/// from it, or a child's, to each host its others name, catching what's refused; and
/// `asks.mjs` starts the program its first argument names, if any, then
/// asks for the second and catches it.
fn project(name: &str) -> Scratch {
    Scratch::new(
        name,
        &[
            ("package.json", "{\"name\": \"p\"}\n"),
            (
                "main.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {net} from '@fuzdev/gro/net.ts';
for (const url of args) {
	const said = (error) => error.cause?.message ?? error.message;
	console.log(await net.fetch(url).then((response) => response.text(), said));
}
",
            ),
            (
                "waits.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {fs} from '@fuzdev/gro/fs.ts';
import {net} from '@fuzdev/gro/net.ts';
const said = (error) => error.cause?.message ?? error.message;
const fetched = () => net.fetch(args[0]).then((response) => response.text(), said);
console.log(await fetched());
while (!(await fs.project.exists('ask'))) await new Promise((resolve) => setTimeout(resolve, 5));
console.log(await fetched());
",
            ),
            (
                "idles.mjs",
                "import {net} from '@fuzdev/gro/net.ts';
console.log(typeof net);
setInterval(() => {}, 1000);
",
            ),
            (
                "ends.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {exit} from '@fuzdev/gro/exit.ts';
import {fs} from '@fuzdev/gro/fs.ts';
import {net} from '@fuzdev/gro/net.ts';
console.log(typeof net);
while (!(await fs.project.exists('ask'))) await new Promise((resolve) => setTimeout(resolve, 5));
if (args[0] === 'exit') exit(3);
if (args[0] === 'throw') throw new Error('ended');
",
            ),
            (
                "plain.mjs",
                "console.log('going');\nsetInterval(() => {}, 1000);\n",
            ),
            (
                "top.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {net} from '@fuzdev/gro/net.ts';
await net.fetch(args[0]);
",
            ),
            (
                "narrowed.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {net} from '@fuzdev/gro/net.ts';
const [url, ...hosts] = args;
await net.narrow({hosts}).fetch(url);
",
            ),
            (
                "narrows.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {net} from '@fuzdev/gro/net.ts';
const [whose, ...hosts] = args;
const handle = {
	root: () => net,
	narrowed: () => net.narrow({hosts: ['a.b.test']}),
	child: async () => {
		const {spawn} = await import('@fuzdev/gro/spawn.ts');
		return (await spawn.program('true').start([])).net;
	},
}[whose];
const held = await handle();
for (const host of hosts) {
	try {
		held.narrow({hosts: [host]});
	} catch (error) {
		console.log(error.message);
	}
}
",
            ),
            (
                "asks.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {net} from '@fuzdev/gro/net.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
const [program, url] = args;
if (program) await (await spawn.program(program).start([])).closed;
console.log(await net.fetch(url).then(() => 'ok', (error) => error.message));
",
            ),
        ],
    )
}

/// `command` run in `project`.
fn in_project(mut command: Command, project: &Scratch) -> Command {
    command.current_dir(&project.0);
    command
}

/// The arguments of `flags`, a command word and its grant flags, granted `hosts` too,
/// then `args`.
fn granting<'a>(flags: &[&'a str], hosts: &'a str, args: &[&'a str]) -> Vec<&'a str> {
    [flags, &[hosts], args].concat()
}

/// The flag that grants `hosts`.
fn allow_net(hosts: &str) -> String {
    format!("--allow-net={hosts}")
}

/// The code, stdout, and stderr of `command`, its note on what the machine refused its
/// box left out.
fn ended(command: Command) -> (Option<i32>, String, String) {
    let output = spawn(command, b"");
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr)
            .unwrap()
            .split_inclusive('\n')
            .filter(|line| !line.starts_with(NETWORK_NOTE) && !line.starts_with(PROCESS_LIST_NOTE))
            .collect(),
    )
}

/// A run going on, and the lines it prints.
struct Going {
    run: KillOnDrop,
    lines: Receiver<String>,
}

impl Going {
    fn start(mut command: Command) -> Self {
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut run = KillOnDrop(command.spawn().unwrap());
        let lines = support::lines(run.stdout.take().unwrap());
        Self { run, lines }
    }

    fn hear(&self) -> String {
        let line = self.lines.recv_timeout(DEADLINE).unwrap();
        line.trim_end().to_owned()
    }
}

/// The kinds of run granted a host there are in a box: one that starts no program, in
/// the host's network, and one that may, in its own, where the machine makes it a
/// process list. `case` says where it doesn't.
fn boxed(case: &str) -> &'static [&'static [&'static str]] {
    const BOXED: [&[&str]; 2] = [&["run"], &["run", "--allow-run=true"]];
    if needs_a_process_list(case) {
        &BOXED
    } else {
        &BOXED[..1]
    }
}

/// A boxed run fetches from the host it's granted and no other, by one helper, which
/// names itself, and says nothing of the grant where another process could read it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_boxed_run_fetches_by_its_helper() {
    let project = project("run_net_boxed");
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    let hosts = allow_net(&a.host);
    for flags in boxed("a_boxed_run_fetches_by_its_helper") {
        let [ok, other] = [&a, &b].map(|site| format!("{}/ok", site.origin));
        let args = granting(flags, &hosts, &["main.mjs", &ok]);
        assert_eq!(
            ended(in_project(fgro_command(&args), &project)),
            (Some(0), "ok\n".to_owned(), String::new()),
            "{flags:?}"
        );
        let args = granting(flags, &hosts, &["main.mjs", &other]);
        let (code, stdout, _) = ended(in_project(fgro_command(&args), &project));
        assert_eq!(code, Some(1), "{flags:?}");
        assert!(stdout.contains(&b.host) && stdout != "ok\n", "{stdout}");

        let args = granting(flags, &hosts, &["idles.mjs"]);
        let going = Going::start(in_project(fgro_command(&args), &project));
        assert_eq!(going.hear(), "object");
        let helper = helper_of(going.run.id());
        let of = |file: &str| std::fs::read(format!("/proc/{helper}/{file}")).unwrap();
        assert_eq!(of("cmdline"), format!("gro\0{HELPER_ARG}\0").into_bytes());
        assert_eq!(of("comm"), b"gro\n");
    }
}

/// `gro` run with `args` where the kernel lacks what the box takes, and the fallback to
/// no box is allowed.
fn below_the_floor(args: &[&str]) -> Command {
    let filter = seccomp_refusing(SYS_LANDLOCK_CREATE_RULESET, FILTER_ENOSYS);
    let mut command = wrapped_fgro_command(filter, args);
    command
        .env_remove(GRO_TEST_UNBOXED)
        .env(GRO_FALLBACK, "all");
    command
}

/// What a program that names each of `asks` is told, by its last cause, and the code
/// its run ends with, run by `flags` with `grant`.
fn answers(
    project: &Scratch,
    flags: &[&str],
    grant: &str,
    asks: &[&str],
) -> (Option<i32>, Vec<String>) {
    let args = granting(flags, grant, &[&["main.mjs"], asks].concat());
    let (code, stdout, _) = ended(in_project(fgro_command(&args), project));
    (code, stdout.lines().map(str::to_owned).collect())
}

/// A grant holds what it names alone: no other name of the same address, no other
/// port of it, no address by its name, and nothing a granted host's redirect leads to,
/// which alone doesn't fail the run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_grant_reaches_what_it_names_alone() {
    let project = project("run_net_named");
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    let grant = allow_net(&a.host);
    let port = a.host.strip_prefix("127.0.0.1:").unwrap();
    for flags in boxed("a_grant_reaches_what_it_names_alone") {
        for target in [
            "ungranted.test:80".to_owned(),
            format!("localhost:{port}"),
            format!("127.0.0.2:{port}"),
            b.host.clone(),
        ] {
            assert_eq!(
                answers(&project, flags, &grant, &[&format!("http://{target}/ok")]),
                (Some(1), vec![format!("{target} isn't in this net's hosts")]),
                "{flags:?}"
            );
        }
        let redirect = format!("{}/to/302?http%3A%2F%2F{}%2Fok", a.origin, b.host);
        assert_eq!(
            answers(&project, flags, &grant, &[&redirect]),
            (
                Some(0),
                vec![format!(
                    "a redirect leads to {}, which isn't in this net's hosts",
                    b.host
                )]
            ),
            "{flags:?}"
        );
    }
}

/// `*` grants the hosts at public addresses alone: the machine's loopback, by its
/// address and by its name, needs naming, and named beside it is reached.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn the_blanket_grant_leaves_out_the_machine_s_own() {
    let project = project("run_net_blanket");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let by_name = ok.replace("127.0.0.1", "localhost");
    for flags in boxed("the_blanket_grant_leaves_out_the_machine_s_own") {
        for (ask, said) in [
            (&ok, "127.0.0.1 is a loopback address"),
            (&by_name, "localhost is the machine's loopback"),
        ] {
            assert_eq!(
                answers(&project, flags, "--allow-net=*", &[ask]),
                (Some(1), vec![said.to_owned()]),
                "{flags:?}"
            );
        }
        for granted in ["--allow-net=*,127.0.0.1", "--allow-net=127.0.0.1"] {
            assert_eq!(
                answers(&project, flags, granted, &[&ok]),
                (Some(0), vec!["ok".to_owned()]),
                "{flags:?}"
            );
        }
        assert_eq!(
            answers(&project, flags, "--allow-net=*,localhost", &[&by_name]),
            (Some(0), vec!["ok".to_owned()]),
            "{flags:?}"
        );
    }
}

/// A program a run granted a host starts is granted none: it doesn't reach the host by
/// the address the run's own fetch then does. Under `-A` it reaches it, so what it
/// says in the box is the box's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_program_of_a_run_granted_a_host_doesn_t_reach_it() {
    let project = project("run_net_program");
    std::fs::write(
        project.0.join("both.mjs"),
        r"import {args} from '@fuzdev/gro/args.ts';
import {net} from '@fuzdev/gro/net.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
const asks = `
import socket, sys
try:
    socket.create_connection((sys.argv[1], int(sys.argv[2])), 60).close()
    print('reached')
except OSError as error:
    print(type(error).__name__)
`;
console.log((await spawn.program('python3').out(['-I', '-c', asks, ...args])).stdout.trim());
console.log(await (await net.fetch('http://' + args.join(':') + '/ok')).text());
",
    )
    .unwrap();
    let site = Site::start().unwrap();
    let (host, port) = site.host.split_once(':').unwrap();
    let grant = allow_net(&site.host);
    let in_box = ["run", "--allow-run=python3", &grant];
    let boxed = needs_a_process_list("a_program_of_a_run_granted_a_host_doesn_t_reach_it")
        .then_some((&in_box[..], "ConnectionRefusedError"));
    for (flags, program) in boxed.into_iter().chain([(&["run", "-A"][..], "reached")]) {
        let command = [flags, &["both.mjs", host, port]].concat();
        assert_eq!(
            ended(in_project(fgro_command(&command), &project)),
            (Some(0), format!("{program}\nok\n"), String::new()),
            "{flags:?}"
        );
    }
}

/// The hints a run's stderr ends in.
fn hints(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|line| line.starts_with("hint: "))
        .collect()
}

const HINT_HOST: &str = "hint: add --allow-net naming the host to grant what net refused";
const HINT_EVERY: &str = "hint: only a run granted '*' narrows to '*': add --allow-net='*' to \
                          grant what net refused, or narrow to the hosts the run is granted";
const HINT_NAMED: &str = "hint: '*' grants only hosts at public addresses: add --allow-net naming \
                          the host itself to grant what net refused";
const HINT_ADDRESS: &str = "hint: no grant of that name reaches an address that isn't public: \
                            fetch the address itself, under --allow-net naming it";
const HINT_REDIRECT: &str = "hint: a redirect led to a host the run isn't granted: add \
                             --allow-net naming it to follow it";
const HINT_CHILD: &str = "hint: localhost here is the machine's: reach a server the run started \
                          through its child's net, like child.net.fetch";
const HINT_GO: &str =
    "hint: grant flags go right after the command word, before any path or other arg";

/// A refusal hints at the flag that would grant it, a caught one's among them, and a
/// server's redirect only when it's what ended the run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_refusal_hints_at_its_grant() {
    let project = project("run_net_hints");
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    let grant = allow_net(&a.host);
    // refused before anything is looked up
    let redirect = format!("{}/to/302?http%3A%2F%2Fa.test%2Fok", a.origin);
    let other = format!("{}/ok", b.origin);
    for flags in boxed("a_refusal_hints_at_its_grant") {
        for (file, grant, url, code, expected) in [
            ("main.mjs", &*grant, &other, 1, &[HINT_HOST, HINT_GO][..]),
            ("top.mjs", &grant, &other, 1, &[HINT_HOST, HINT_GO]),
            (
                "main.mjs",
                "--allow-net=*",
                &other,
                1,
                &[HINT_NAMED, HINT_GO],
            ),
            ("top.mjs", &grant, &redirect, 1, &[HINT_REDIRECT, HINT_GO]),
            ("main.mjs", &grant, &redirect, 0, &[]),
        ] {
            let args = granting(flags, grant, &[file, url]);
            let (ended_by, _, stderr) = ended(in_project(fgro_command(&args), &project));
            assert_eq!(
                (ended_by, hints(&stderr)),
                (Some(code), expected.to_vec()),
                "{flags:?} {file} {grant} {url}: {stderr}"
            );
        }
    }
}

/// A refusal no grant would lift hints at none: a narrowed handle's, whatever the run
/// is granted, and an address that isn't public, or `localhost`, a redirect led to,
/// which naming would let any server reach. The run's own handle, led to the same host
/// a narrowed one is, hints.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_refusal_no_grant_lifts_hints_at_none() {
    let project = project("run_net_no_hint");
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    let [one, both] = [
        allow_net(&a.host),
        allow_net(&[&*a.host, &b.host].join(",")),
    ];
    let blanket = allow_net(&format!("*,{}", a.host));
    let redirect = format!("{}/to/302?http%3A%2F%2F{}%2Fok", a.origin, b.host);
    // refused before anything is looked up
    let [named, public, local, linked] = ["a.test", "8.8.8.8", "localhost:1234", "169.254.169.254"]
        .map(|host| format!("{}/to/302?http%3A%2F%2F{host}%2Fok", a.origin));
    let other = format!("{}/ok", b.origin);
    for flags in boxed("a_refusal_no_grant_lifts_hints_at_none") {
        for (grant, args, expected) in [
            (&both, &["narrowed.mjs", &other, &a.host][..], &[][..]),
            (&both, &["narrowed.mjs", &redirect, &a.host], &[]),
            (&one, &["narrowed.mjs", &named, &a.host], &[]),
            (&one, &["top.mjs", &named], &[HINT_REDIRECT, HINT_GO]),
            (&one, &["top.mjs", &public], &[HINT_REDIRECT, HINT_GO]),
            (&one, &["top.mjs", &redirect], &[]),
            (&one, &["top.mjs", &local], &[]),
            (&one, &["top.mjs", &linked], &[]),
            (&blanket, &["top.mjs", &redirect], &[]),
        ] {
            let args = granting(flags, grant, args);
            let (code, _, stderr) = ended(in_project(fgro_command(&args), &project));
            assert!(stderr.contains("NetError: not_granted: "), "{stderr}");
            assert_eq!(
                (code, hints(&stderr)),
                (Some(1), expected.to_vec()),
                "{args:?}: {stderr}"
            );
        }
    }
}

/// A handle narrowed to `*` reaches nothing local, though the run names it or is
/// granted everything, until it's narrowed to that host too, and a hint is given only
/// where the run naming the host would let the fetch through.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_handle_narrowed_to_a_star_reaches_nothing_local() {
    let project = project("run_net_narrowed_to_a_star");
    let site = Site::start().unwrap();
    let port = site.host.split_once(':').unwrap().1;
    let blanket = "--allow-net=*".to_owned();
    for host in [&*site.host, &format!("localhost:{port}")] {
        let named = allow_net(&format!("*,{host}"));
        let url = format!("http://{host}/ok");
        let in_box = boxed("a_handle_narrowed_to_a_star_reaches_nothing_local");
        let runs = in_box
            .iter()
            .flat_map(|flags| [(*flags, &*named), (*flags, &*blanket)])
            .chain([(&["run"][..], "-A")]);
        for (flags, grant) in runs {
            for (hosts, is_asked) in [
                (&["*"][..], false),
                (&["*", host], true),
                (&[host, "*"], true),
            ] {
                let args = granting(flags, grant, &["narrowed.mjs", &url]);
                let (code, _, stderr) =
                    ended(in_project(fgro_command(&[&args, hosts].concat()), &project));
                let is_reached = is_asked && grant != blanket;
                let hinted: &[&str] = if is_asked && !is_reached {
                    &[HINT_NAMED, HINT_GO]
                } else {
                    &[]
                };
                let why = format!("{flags:?} {grant} {hosts:?} {url}: {stderr}");
                assert_eq!(code, Some(i32::from(!is_reached)), "{why}");
                assert_eq!(hints(&stderr), hinted, "{why}");
                assert_eq!(
                    stderr.contains(&format!("NetError: not_granted: {host}")),
                    !is_reached,
                    "{why}"
                );
            }
        }
    }
}

/// `*` refused by the run's own handle hints at both ways out, beside the hint for a
/// host it lacks and not in its place, and by any other handle, which no grant
/// widens, at none.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_star_the_run_isn_t_granted_hints_at_both_ways_out() {
    let project = project("run_net_star_hint");
    let under = "--allow-net=*.b.test";
    let lists = needs_a_process_list("a_star_the_run_isn_t_granted_hints_at_both_ways_out");
    for (grant, args, refused, expected) in [
        (
            under,
            &["root", "*"][..],
            "not_granted: *\n",
            &[HINT_EVERY, HINT_GO][..],
        ),
        (
            under,
            &["root", "c.test"],
            "not_granted: c.test\n",
            &[HINT_HOST, HINT_GO],
        ),
        (
            under,
            &["root", "*", "c.test"],
            "not_granted: *\nnot_granted: c.test\n",
            &[HINT_EVERY, HINT_HOST, HINT_GO],
        ),
        (under, &["narrowed", "*"], "not_granted: *\n", &[]),
        (under, &["child", "*"], "not_granted: *\n", &[]),
        ("--allow-net=*", &["root", "*"], "", &[]),
        ("--allow-net=*", &["narrowed", "*"], "not_granted: *\n", &[]),
        ("-A", &["root", "*"], "", &[]),
        ("-A", &["narrowed", "*"], "not_granted: *\n", &[]),
        ("-A", &["child", "*"], "not_granted: *\n", &[]),
    ] {
        let flags: &[&str] = match (args[0], grant) {
            ("child", "-A") | ("root" | "narrowed", _) => &["run"],
            _ if lists => &["run", "--allow-run=true"],
            _ => continue,
        };
        let args = [flags, &[grant, "narrows.mjs"], args].concat();
        let (code, stdout, stderr) = ended(in_project(fgro_command(&args), &project));
        assert_eq!(
            (code, &*stdout, hints(&stderr)),
            (
                Some(i32::from(!refused.is_empty())),
                refused,
                expected.to_vec()
            ),
            "{args:?}: {stderr}"
        );
    }
}

/// What a package's `net` lacked of its entry, `dep`'s.
const HINT_DEP_HOST: &str = "hint: add the host to packages[\"dep\"].net.hosts in the project's \
                             gro.policy.json to grant what net refused package 'dep'";
const HINT_DEP_NAMED: &str = "hint: '*' accepts only hosts at public addresses: add the host \
                              itself to packages[\"dep\"].net.hosts in the project's \
                              gro.policy.json to grant what net refused package 'dep'";
const HINT_DEP_EVERY: &str = "hint: only a package accepted '*' narrows to '*': add '*' to \
                              packages[\"dep\"].net.hosts in the project's gro.policy.json to \
                              grant what net refused package 'dep', or narrow to the hosts it's \
                              accepted";
const HINT_DEP_REDIRECT: &str = "hint: a redirect led to a host package 'dep' isn't accepted: add \
                                 it to packages[\"dep\"].net.hosts in the project's \
                                 gro.policy.json to follow it";
const HINT_DEP_ADDRESS: &str = "hint: no grant of that name reaches an address that isn't public: \
                                have package 'dep' fetch the address itself, and name it both in \
                                packages[\"dep\"].net.hosts in the project's gro.policy.json and \
                                in --allow-net";

/// A project of [`project`]'s with the packages `dep` and `two`, each handing out its
/// own `net`, and a copy of `dep` nested in `two`. `packages.mjs` has each of its
/// arguments but the first, a holder and a URL joined by a `>`, fetched by that
/// holder's `net`, one by one, and prints what each gives; its first is `caught`, or
/// `top` to let the first failure end the run. The holder `narrowed` is `dep`'s
/// narrowed to the URL's host, `star` to `*`, and `apart` to `apart.test`, and the
/// holder `narrow` narrows `dep`'s to what's after the `>`. `started.mjs` starts a
/// program, then is `packages.mjs`.
fn with_packages(name: &str) -> Scratch {
    let project = project(name);
    let write = |path: &str, text: &str| {
        let path = project.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for (path, name) in [
        ("node_modules/dep", "dep"),
        ("node_modules/two", "two"),
        ("node_modules/two/node_modules/dep", "dep"),
    ] {
        write(
            &format!("{path}/package.json"),
            &format!(
                "{{\"name\": \"{name}\", \"type\": \"module\", \"exports\": {{\"./*\": \"./*\"}}}}\n"
            ),
        );
        write(
            &format!("{path}/net.js"),
            "export {net} from '@fuzdev/gro/net.ts';\n",
        );
    }
    write(
        "node_modules/two/nested.js",
        "export {net} from 'dep/net.js';\n",
    );
    write(
        "packages.mjs",
        "import {args} from '@fuzdev/gro/args.ts';
const [how, ...asks] = args;
const load = async (path) => (await import(path)).net;
const holders = {
	project: () => load('@fuzdev/gro/net.ts'),
	dep: () => load('dep/net.js'),
	two: () => load('two/net.js'),
	nested: () => load('two/nested.js'),
	narrowed: async (url) => (await load('dep/net.js')).narrow({hosts: [new URL(url).host]}),
	star: async () => (await load('dep/net.js')).narrow({hosts: ['*']}),
	apart: async () => (await load('dep/net.js')).narrow({hosts: ['apart.test']}),
};
for (const ask of asks) {
	const [holder, url] = ask.split('>');
	const asked =
		holder === 'narrow'
			? load('dep/net.js').then((net) => typeof net.narrow({hosts: [url]}))
			: holders[holder](url).then((net) => net.fetch(url)).then((response) => response.text());
	if (how === 'top') await asked;
	else console.log(await asked.catch((error) => error.kind ?? error.message.split(':')[0]));
}
",
    );
    write(
        "started.mjs",
        "import {spawn} from '@fuzdev/gro/spawn.ts';
await (await spawn.program('true').start([])).closed;
await import('./packages.mjs');
",
    );
    project
}

/// Writes `project`'s policy file, accepting each of `entries`, a package, `net` of
/// its hosts.
fn accept(project: &Scratch, entries: &[(&str, &[&str])]) {
    let entries: Vec<String> = entries
        .iter()
        .map(|(name, hosts)| format!("\"{name}\": {{\"net\": {{\"hosts\": {hosts:?}}}}}"))
        .collect();
    let text = format!("{{\"packages\": {{{}}}}}\n", entries.join(", "));
    std::fs::write(project.0.join("gro.policy.json"), text).unwrap();
}

/// The refusals a run's stderr lists.
fn listed(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|line| line.starts_with("error: net refused"))
        .collect()
}

/// A command of `fgro` with the arguments it's given.
type Started = fn(&[&str]) -> Command;

/// Every way a run granted a host is started: in each box, and in none.
fn each_way(case: &str) -> Vec<(&'static [&'static str], Started)> {
    let mut ways: Vec<(&'static [&'static str], Started)> = Vec::new();
    for flags in boxed(case) {
        ways.push((flags, fgro_command));
    }
    ways.push((&["run"], below_the_floor));
    ways
}

/// A package accepted `net` reaches the hosts that both its entry and the run's grant
/// hold, in a box and in none; each it doesn't is refused naming it, hinting at the side
/// that lacks the host, or at both; and the project's own `net`, another package's, and
/// a nested copy's are each their own.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_package_reaches_what_its_entry_and_the_run_hold() {
    let project = with_packages("run_net_packages");
    let sites = [(); 4].map(|()| Site::start().unwrap());
    let [both, run_only, entry_only, neither] = sites.each_ref().map(|site| &*site.host);
    accept(
        &project,
        &[
            ("dep", &[both, entry_only, "apart.test"]),
            ("two", &[run_only, "*"]),
        ],
    );
    let grant = allow_net(&format!("{both},{run_only},apart.test"));
    let refused = |name: &str, host: &str| {
        format!("error: net refused package '{name}': not_granted: {host}")
    };
    let of = |holder: &str, host: &str| format!("{holder}>http://{host}/ok");
    for (flags, command) in each_way("a_package_reaches_what_its_entry_and_the_run_hold") {
        for (asks, printed, lines, hinted) in [
            (
                vec![
                    of("dep", both),
                    of("narrowed", both),
                    of("two", run_only),
                    of("project", both),
                    of("project", run_only),
                ],
                "ok\nok\nok\nok\nok\n",
                vec![],
                &[][..],
            ),
            (
                vec![of("dep", run_only)],
                "not_granted\n",
                vec![refused("dep", run_only)],
                &[HINT_DEP_HOST],
            ),
            (
                vec![of("dep", entry_only)],
                "not_granted\n",
                vec![refused("dep", entry_only)],
                &[HINT_HOST, HINT_GO],
            ),
            (
                vec![of("dep", neither)],
                "not_granted\n",
                vec![refused("dep", neither)],
                &[HINT_DEP_HOST, HINT_HOST, HINT_GO],
            ),
            // `*` accepts no address that isn't public, whatever the run names
            (
                vec![of("two", both)],
                "not_granted\n",
                vec![format!(
                    "error: net refused package 'two' the address 127.0.0.1, a loopback address: \
                     not_granted: {both}"
                )],
                &[
                    "hint: '*' accepts only hosts at public addresses: add the host itself to \
                   packages[\"two\"].net.hosts in the project's gro.policy.json to grant what \
                   net refused package 'two'",
                ],
            ),
            // a handle the package narrowed is widened by no grant, though both lack it
            (
                vec![of("apart", neither)],
                "not_granted\n",
                vec![refused("dep", neither)],
                &[],
            ),
            (
                vec![of("star", both)],
                "not_granted\n",
                vec!["error: net refused package 'dep': not_granted: *".to_owned()],
                &[HINT_DEP_EVERY, HINT_EVERY, HINT_GO],
            ),
            (
                vec![format!("narrow>{run_only}")],
                "not_granted\n",
                vec![refused("dep", run_only)],
                &[HINT_DEP_HOST],
            ),
        ] {
            let args: Vec<&str> = asks.iter().map(String::as_str).collect();
            let args = granting(
                flags,
                &grant,
                &[&["packages.mjs", "caught"], &args[..]].concat(),
            );
            let (code, stdout, stderr) = ended(in_project(command(&args), &project));
            let why = format!("{flags:?} {asks:?}: {stderr}");
            assert_eq!(code, Some(i32::from(!lines.is_empty())), "{why}");
            assert_eq!(stdout, printed, "{why}");
            assert_eq!(listed(&stderr), lines, "{why}");
            assert_eq!(hints(&stderr), hinted, "{why}");
        }

        // the copy nested in `two` is none the file names
        let asks = [of("nested", both), of("dep", both)];
        let args = ["packages.mjs", "caught", &asks[0], &asks[1]];
        let args = granting(flags, &grant, &args);
        let (code, stdout, stderr) = ended(in_project(command(&args), &project));
        assert_eq!(code, Some(1), "{flags:?}: {stderr}");
        assert_eq!(stdout.lines().last(), Some("ok"), "{stdout}{stderr}");
        assert!(stderr.contains("error: import() refused: "), "{stderr}");
        assert_eq!(hints(&stderr), Vec::<&str>::new(), "{stderr}");
    }
}

/// A host at an address that isn't public is a package's only where both its entry and
/// the run's grant name it, whichever of them has a `*` too.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_package_s_local_host_is_named_in_both() {
    let project = with_packages("run_net_packages_local");
    let site = Site::start().unwrap();
    let port = site.host.split_once(':').unwrap().1;
    for host in [&*site.host, &format!("localhost:{port}")] {
        let named = format!("*,{host}");
        let ask = format!("dep>http://{host}/ok");
        let narrowed = format!("narrowed>http://{host}/ok");
        for (entry, grant, ask, expected) in [
            (&["*", host][..], &*named, &ask, None),
            (&["*", host], &named, &narrowed, None),
            (&[host], &named, &ask, None),
            (&["*"], &named, &ask, Some(&[HINT_DEP_NAMED][..])),
            // narrowed to the host by name, so the entry naming it would do
            (&["*"], &named, &narrowed, Some(&[HINT_DEP_NAMED])),
            (&["*", host], "*", &ask, Some(&[HINT_NAMED, HINT_GO])),
            (
                &["*"],
                "*",
                &ask,
                Some(&[HINT_DEP_NAMED, HINT_NAMED, HINT_GO]),
            ),
            (
                &["a.test"],
                "*",
                &ask,
                Some(&[HINT_DEP_HOST, HINT_NAMED, HINT_GO]),
            ),
            // the handle was narrowed to `*` alone, which names it nowhere
            (&["*"], &named, &format!("star>http://{host}/ok"), Some(&[])),
        ] {
            accept(&project, &[("dep", entry)]);
            let grant = allow_net(grant);
            for (flags, command) in each_way("a_package_s_local_host_is_named_in_both") {
                let args = granting(flags, &grant, &["packages.mjs", "caught", ask]);
                let (code, stdout, stderr) = ended(in_project(command(&args), &project));
                let why = format!("{flags:?} {grant} {entry:?} {ask}: {stderr}");
                assert_eq!(code, Some(i32::from(expected.is_some())), "{why}");
                let printed = if expected.is_some() {
                    "not_granted\n"
                } else {
                    "ok\n"
                };
                assert_eq!(stdout, printed, "{why}");
                assert_eq!(hints(&stderr), expected.unwrap_or_default(), "{why}");
            }
        }
    }
}

/// A redirect to a host a package lacks fails nothing it catches, and where it ends the
/// run hints at the side that lacks the host, never one at an address that isn't public;
/// and a name at such an address, in a run whose entry and grant hold it, hints at naming
/// the address in both.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_package_s_redirect_is_held_to_what_it_reaches() {
    let project = with_packages("run_net_packages_redirect");
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    let to = |host: &str| format!("dep>{}/to/302?http%3A%2F%2F{host}%2Fok", a.origin);
    let public = to("a.test");
    let narrowed = public.replacen("dep", "narrowed", 1);
    for (entry, grant, how, ask, code, expected) in [
        (
            &[&*a.host][..],
            format!("{},a.test", a.host),
            "top",
            &public,
            1,
            &[HINT_DEP_REDIRECT][..],
        ),
        (
            &[&a.host, "a.test"],
            a.host.clone(),
            "top",
            &public,
            1,
            &[HINT_REDIRECT, HINT_GO],
        ),
        (
            &[&a.host],
            a.host.clone(),
            "top",
            &public,
            1,
            &[HINT_DEP_REDIRECT, HINT_REDIRECT, HINT_GO],
        ),
        (&[&a.host], a.host.clone(), "caught", &public, 0, &[]),
        // no grant widens a handle the package narrowed
        (&[&a.host], a.host.clone(), "top", &narrowed, 1, &[]),
        (
            &[&a.host],
            format!("{},{}", a.host, b.host),
            "top",
            &to(&b.host),
            1,
            &[],
        ),
        (
            &[&a.host, &b.host],
            format!("{},{}", a.host, b.host),
            "top",
            &to(&b.host),
            0,
            &[],
        ),
    ] {
        accept(&project, &[("dep", entry)]);
        let grant = allow_net(&grant);
        for (flags, command) in each_way("a_package_s_redirect_is_held_to_what_it_reaches") {
            let args = granting(flags, &grant, &["packages.mjs", how, ask]);
            let (ended_by, _, stderr) = ended(in_project(command(&args), &project));
            let why = format!("{flags:?} {grant} {entry:?} {ask}: {stderr}");
            assert_eq!(ended_by, Some(code), "{why}");
            assert_eq!(hints(&stderr), expected, "{why}");
        }
    }

    if host_namespace_probe() != "entered" {
        println!("not run in part: no namespace to put a hosts file in");
        return;
    }
    std::fs::write(project.0.join("hosts"), "10.0.0.5 private.test\n").unwrap();
    accept(&project, &[("dep", &["*.test"])]);
    for (holder, expected) in [
        ("dep", &[HINT_DEP_ADDRESS, HINT_GO][..]),
        // it would have to narrow to the address too
        ("narrowed", &[]),
        ("project", &[HINT_ADDRESS, HINT_GO]),
    ] {
        let mut wrapper = Command::new("unshare");
        wrapper.args(["-rm", "sh", "-c", WITH_HOSTS, "hosts"]);
        let ask = format!("{holder}>http://private.test/");
        let args = ["run", "--allow-net=*", "packages.mjs", "top", &ask];
        let (code, _, stderr) = ended(in_project(wrapped_fgro_command(wrapper, &args), &project));
        assert_eq!(
            (code, hints(&stderr)),
            (Some(1), expected.to_vec()),
            "{holder}: {stderr}"
        );
    }
}

/// A child's `net` a package is handed is the project's still: it reaches what the run
/// may, and what it's refused names no package.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_child_s_net_handed_to_a_package_is_the_project_s() {
    if !needs_a_process_list("a_child_s_net_handed_to_a_package_is_the_project_s") {
        return;
    }
    let project = with_packages("run_net_packages_child");
    accept(&project, &[("dep", &["a.test"])]);
    std::fs::write(
        project.0.join("node_modules/dep/uses.js"),
        "export {net} from '@fuzdev/gro/net.ts';
export const use = (handle) => handle.fetch('http://b.test/').catch((error) => error.message);
",
    )
    .unwrap();
    std::fs::write(
        project.0.join("hands.mjs"),
        "import {spawn} from '@fuzdev/gro/spawn.ts';
import {use} from 'dep/uses.js';
const child = await spawn.program('true').start([]);
console.log(await use(child.net));
await child.closed;
",
    )
    .unwrap();
    let args = ["run", "--allow-run=true", "--allow-net=a.test", "hands.mjs"];
    let (code, stdout, stderr) = ended(in_project(fgro_command(&args), &project));
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stdout, "not_granted: b.test:80\n", "{stderr}");
    assert_eq!(
        listed(&stderr),
        ["error: net refused: not_granted: b.test:80"],
        "{stderr}"
    );
    assert_eq!(hints(&stderr), Vec::<&str>::new(), "{stderr}");
}

/// Puts its `$0` in place of the system's hosts file, then is the rest.
const WITH_HOSTS: &str = r#"mount --bind "$0" /etc/hosts && exec "$@""#;

/// A granted name at an address that isn't public is refused, saying what it came to,
/// its hint naming the address as what to fetch, and only where that ended the run and
/// a grant could reach it, which none does for a narrowed handle.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_name_at_a_private_address_hints_at_the_address() {
    if host_namespace_probe() != "entered" {
        println!("not run: no namespace to put a hosts file in");
        return;
    }
    let project = project("run_net_private");
    std::fs::write(project.0.join("hosts"), "10.0.0.5 private.test\n").unwrap();
    for (grant, file, hosts, code, expected) in [
        (
            "--allow-net=private.test",
            "top.mjs",
            &[][..],
            1,
            &[HINT_ADDRESS, HINT_GO][..],
        ),
        ("--allow-net=private.test", "main.mjs", &[], 0, &[]),
        (
            "--allow-net=*.test",
            "top.mjs",
            &[],
            1,
            &[HINT_ADDRESS, HINT_GO],
        ),
        // it would have to narrow to the address too, whatever the run is granted
        (
            "--allow-net=private.test",
            "narrowed.mjs",
            &["private.test"],
            1,
            &[],
        ),
        ("--allow-net=*", "narrowed.mjs", &["*"], 1, &[]),
        // granted everything, it lacks no grant
        ("-A", "narrowed.mjs", &["*"], 1, &[]),
    ] {
        let mut wrapper = Command::new("unshare");
        wrapper.args(["-rm", "sh", "-c", WITH_HOSTS, "hosts"]);
        let args = [&["run", grant, file, "http://private.test/"], hosts].concat();
        let (ended_by, stdout, stderr) =
            ended(in_project(wrapped_fgro_command(wrapper, &args), &project));
        assert_eq!(
            (ended_by, hints(&stderr)),
            (Some(code), expected.to_vec()),
            "{stdout}{stderr}"
        );
        assert!(
            format!("{stdout}{stderr}")
                .contains("private.test resolved to 10.0.0.5, a private address"),
            "{stdout}{stderr}"
        );
    }
}

/// `localhost` refused once the run has started a program hints at the child's `net`
/// too, since that program listens on another loopback; not before one is started, not
/// for another host, and not in no box, where the program listens on the machine's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn localhost_refused_beside_a_child_hints_at_its_net() {
    if !needs_a_process_list("localhost_refused_beside_a_child_hints_at_its_net") {
        return;
    }
    let project = project("run_net_child_hint");
    let flags = ["run", "--allow-run=true"];
    for (program, target, grant, expected) in [
        (
            "true",
            "localhost:1234",
            "--allow-net=a.test",
            &[HINT_CHILD, HINT_HOST, HINT_GO][..],
        ),
        (
            "true",
            "127.0.0.1:1234",
            "--allow-net=*",
            &[HINT_CHILD, HINT_NAMED, HINT_GO],
        ),
        (
            "",
            "localhost:1234",
            "--allow-net=a.test",
            &[HINT_HOST, HINT_GO],
        ),
        (
            "true",
            "b.test",
            "--allow-net=a.test",
            &[HINT_HOST, HINT_GO],
        ),
    ] {
        let url = format!("http://{target}/");
        let args = granting(&flags, grant, &["asks.mjs", program, &url]);
        let (code, _, stderr) = ended(in_project(fgro_command(&args), &project));
        assert_eq!(
            (code, hints(&stderr)),
            (Some(1), expected.to_vec()),
            "{program} {target}: {stderr}"
        );
    }
    let args = [
        "run",
        "--allow-run=true",
        "--allow-net=a.test",
        "asks.mjs",
        "true",
    ];
    let args = [&args[..], &["http://localhost:1234/"]].concat();
    let (code, _, stderr) = ended(in_project(below_the_floor(&args), &project));
    assert_eq!(
        (code, hints(&stderr)),
        (Some(1), vec![HINT_HOST, HINT_GO]),
        "{stderr}"
    );
}

/// `localhost` refused a package once the run has started a program hints at what its
/// entry lacks, then at the child's `net`, by its own handle and by one it narrowed to
/// the host; and before a program is started at the entry alone.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn localhost_refused_a_package_beside_a_child_hints_at_its_net() {
    if !needs_a_process_list("localhost_refused_a_package_beside_a_child_hints_at_its_net") {
        return;
    }
    let project = with_packages("run_net_packages_child_hint");
    for (entry, holder, hint) in [
        ("a.test", "dep", HINT_DEP_HOST),
        ("*", "dep", HINT_DEP_NAMED),
        ("*", "narrowed", HINT_DEP_NAMED),
    ] {
        accept(&project, &[("dep", &[entry])]);
        let ask = format!("{holder}>http://localhost:1234/");
        for (file, expected) in [
            ("started.mjs", &[hint, HINT_CHILD][..]),
            ("packages.mjs", &[hint]),
        ] {
            let grant = "--allow-net=*,localhost:1234";
            let args = ["run", "--allow-run=true", grant, file, "caught", &ask];
            let (code, _, stderr) = ended(in_project(fgro_command(&args), &project));
            assert_eq!(
                (code, hints(&stderr)),
                (Some(1), expected.to_vec()),
                "{entry} {holder} {file}: {stderr}"
            );
        }
    }
}

/// `localhost` granted, with nothing listening on the machine's loopback, says whose
/// loopback it tried in a run whose programs have their own, and in no other.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn nothing_on_localhost_says_whose_loopback_it_was() {
    let project = project("run_net_unheard");
    std::fs::write(
        project.0.join("main.mjs"),
        "import {args} from '@fuzdev/gro/args.ts';
import {net} from '@fuzdev/gro/net.ts';
const {cause} = await net.fetch(args[0]).catch((error) => error);
console.log(`${cause.code} ${cause.message}`);
",
    )
    .unwrap();
    let unheard = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = unheard.local_addr().unwrap().port();
    drop(unheard);
    let host = format!("localhost:{port}");
    let grant = allow_net(&host);
    let url = format!("http://{host}/");
    let runs: &[&[&str]] = &[&["run"], &["run", "-A", "--allow-run=true"]];
    let own = needs_a_process_list("nothing_on_localhost_says_whose_loopback_it_was")
        .then_some(&["run", "--allow-run=true"][..]);
    for (flags, whose) in runs
        .iter()
        .map(|flags| (*flags, ""))
        .chain(own.map(|flags| (flags, ", on the machine's loopback, not the run's own")))
    {
        let (code, said) = answers(&project, flags, &grant, &[&url]);
        assert_eq!(code, Some(0), "{flags:?}: {said:?}");
        assert_eq!(
            said,
            [format!(
                "ECONNREFUSED failed to connect to {host} at 127.0.0.1: Connection refused (os \
                 error 111){whose}"
            )],
            "{flags:?}"
        );
    }
}

/// Puts its `$0` in place of the system's bundle of authorities, then is the rest.
const WITH_BUNDLE: &str = r#"
set -e
mount --bind "$0" "$(readlink -f /etc/ssl/certs/ca-certificates.crt)"
exec "$@"
"#;

/// A run reaches the host it's granted by `https:` too, in its box by its helper and
/// in none by its own process, trusting the authorities the machine does.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_fetches_by_https() {
    let bundle = std::path::Path::new("/etc/ssl/certs/ca-certificates.crt");
    if host_namespace_probe() != "entered" || !bundle.exists() {
        println!("not run: no bundle to put one in place of");
        return;
    }
    let project = project("run_net_https");
    let site = Site::start_tls(Serving::default()).unwrap();
    let ok = format!("{}/ok", site.origin);
    assert!(ok.starts_with("https://"));
    let hosts = allow_net(&site.host);
    let boxed = boxed("a_run_fetches_by_https");
    for flags in [boxed, &[&["run", "-A"]]].concat() {
        let args = match flags {
            ["run", "-A"] => [flags, &["main.mjs", &ok]].concat(),
            _ => granting(flags, &hosts, &["main.mjs", &ok]),
        };
        let mut trusting = Command::new("unshare");
        trusting.args(["-rm", "sh", "-c", WITH_BUNDLE, AUTHORITY]);
        assert_eq!(
            ended(in_project(wrapped_fgro_command(trusting, &args), &project)),
            (Some(0), "ok\n".to_owned(), String::new()),
            "{flags:?}"
        );
        let (_, stdout, _) = ended(in_project(fgro_command(&args), &project));
        assert!(stdout.contains("isn't from an authority"), "{stdout}");
    }
}

/// A run granted no host starts no process.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_granted_no_host_has_no_helper() {
    let project = project("run_net_none");
    for flags in [&["run"][..], &["run", "--allow-run=true"]] {
        let command = fgro_command(&[flags, &["plain.mjs"]].concat());
        let going = Going::start(in_project(command, &project));
        assert_eq!(going.hear(), "going");
        assert_eq!(helpers_of(going.run.id()), [0; 0], "{flags:?}");
    }
}

/// A run in no box, under `-A` or where the box can't go up, fetches by its own
/// process, with no helper.
#[test]
fn a_run_in_no_box_has_no_helper() {
    let project = project("run_net_unboxed");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    for how in ["-A", "all"] {
        let hosts = allow_net(&site.host);
        let command = |args: &[&str]| match how {
            "-A" => fgro_command(&[&["run", "-A"], args].concat()),
            _ => below_the_floor(&granting(&["run"], &hosts, args)),
        };
        let (code, stdout, stderr) = ended(in_project(command(&["main.mjs", &ok]), &project));
        assert_eq!((code, &*stdout), (Some(0), "ok\n"), "{how}: {stderr}");
        assert_eq!(stderr.is_empty(), how == "-A", "{stderr}");
        let going = Going::start(in_project(command(&["idles.mjs"]), &project));
        assert_eq!(going.hear(), "object", "{how}");
        assert_eq!(helpers_of(going.run.id()), [0; 0], "{how}");
    }
}

/// Where the kernel refuses a run its namespaces, or a process list alone, one that
/// starts no program has its helper all the same, and one that may start one is
/// refused, before any of its code, its programs able to read the machine's processes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_host_beside_a_program_needs_a_process_list() {
    let project = project("run_net_no_list");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let hosts = allow_net(&site.host);
    std::fs::create_dir(project.0.join("bin")).unwrap();
    for refusing in [refusing_namespaces, refusing_a_process_list] {
        let run = |flags: &[&str]| {
            let args = [flags, &["main.mjs", &ok]].concat();
            ended(in_project(
                wrapped_fgro_command(refusing(), &args),
                &project,
            ))
        };
        let fetched = (Some(0), "ok\n".to_owned(), String::new());
        assert_eq!(run(&["run", &hosts]), fetched);
        assert_eq!(run(&["run", "-A", "--allow-run=true"]), fetched);
        for program in ["--allow-run=true", "--allow-run-in=bin"] {
            let (code, stdout, stderr) = run(&["run", &hosts, program]);
            assert_eq!((code, &*stdout), (Some(2), ""), "{program}: {stderr}");
            // the cause is the filter's, or the machine's own where it's told before
            let refusal = stderr.strip_prefix(
                "error: --allow-net beside a grant of a program needs a process list of the \
                 run's own, and this machine refuses one (",
            );
            assert!(
                refusal.is_some_and(|refusal| refusal.ends_with(
                    "): those programs could read the command line of every process you can \
                     see, for the run to send. Drop one of the two grants, split the work into \
                     two runs, have this machine allow the list, or pass -A, which runs it in no \
                     box\n"
                ) && refusal.lines().count() == 1),
                "{program}: {stderr}"
            );
            // neither alone is refused
            let (code, _, stderr) = run(&["run", program]);
            assert_eq!(code, Some(1), "{stderr}");
            assert!(!stderr.contains("needs a process list"), "{stderr}");
        }
    }
}

/// A helper that can't be started, one that can't get ready, and one that ends with
/// nothing said each end the run before any of its code, with 1 and why.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_whose_helper_fails_doesn_t_start() {
    let project = project("run_net_fails");
    for flags in boxed("a_run_whose_helper_fails_doesn_t_start") {
        for (wrapper, why) in [
            (
                seccomp_refusing(SYS_SETSID, FILTER_EPERM),
                "it can't leave the terminal: Operation not permitted (os error 1)",
            ),
            (
                seccomp_refusing(SYS_EPOLL_CREATE1, FILTER_EPERM),
                "it ended as it started",
            ),
            (
                {
                    let mut command = Command::new("prlimit");
                    command.arg("--nproc=1");
                    command
                },
                "Resource temporarily unavailable (os error 11)",
            ),
        ] {
            let args = granting(flags, "--allow-net=localhost", &["idles.mjs"]);
            let command = wrapped_fgro_command(wrapper, &args);
            assert_eq!(
                ended(in_project(command, &project)),
                (Some(1), String::new(), format!("{NO_HELPER}{why}\n")),
                "{flags:?}"
            );
        }
    }
}

/// A run whose helper is killed has its fetches fail, and goes on to its end.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_goes_on_without_its_helper() {
    let project = project("run_net_helper_killed");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let command = fgro_command(&["run", &allow_net(&site.host), "waits.mjs", &ok]);
    let mut going = Going::start(in_project(command, &project));
    assert_eq!(going.hear(), "ok");
    let helper = helper_of(going.run.id());
    signal("-KILL", helper);
    wait_until("the helper wasn't killed", || !runs(helper));
    std::fs::write(project.0.join("ask"), "").unwrap();
    assert_eq!(
        going.hear(),
        "the process that reaches the network for the run ended, so net.fetch connects no more"
    );
    assert_eq!(wait_bounded("the run", &mut going.run).code(), Some(0));
}

/// The helper ends with its run, killed or done.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn the_helper_ends_with_its_run() {
    let project = project("run_net_run_killed");
    for flags in boxed("the_helper_ends_with_its_run") {
        for sent in ["-KILL", "-INT", "-TERM"] {
            let args = granting(flags, "--allow-net=localhost", &["idles.mjs"]);
            let mut going = Going::start(in_project(fgro_command(&args), &project));
            assert_eq!(going.hear(), "object");
            let helper = helper_of(going.run.id());
            signal(sent, going.run.id());
            wait_bounded("the run", &mut going.run);
            wait_until("the helper outlived the run", || !runs(helper));
        }
        for (how, code) in [("done", 0), ("exit", 3), ("throw", 1)] {
            let args = granting(flags, "--allow-net=localhost", &["ends.mjs", how]);
            let mut command = in_project(fgro_command(&args), &project);
            command.stderr(Stdio::null());
            let mut going = Going::start(command);
            assert_eq!(going.hear(), "object");
            let helper = helper_of(going.run.id());
            let ask = project.0.join("ask");
            std::fs::write(&ask, "").unwrap();
            let status = wait_bounded("the run", &mut going.run);
            assert_eq!(status.code(), Some(code), "{how}");
            wait_until("the helper outlived the run", || !runs(helper));
            std::fs::remove_file(ask).unwrap();
        }
    }
}

/// A run stopped and continued, as `^Z` and `fg` do, every process of its group,
/// fetches on; its helper, in a session of its own, never stops.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_stopped_and_continued_keeps_its_helper() {
    let project = project("run_net_stopped");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let ask = project.0.join("ask");
    let hosts = allow_net(&site.host);
    for flags in boxed("a_run_stopped_and_continued_keeps_its_helper") {
        let mut command = fgro_command(&granting(flags, &hosts, &["waits.mjs", &ok]));
        // the run's group is its own, as a shell's job's is
        command.process_group(0);
        let mut going = Going::start(in_project(command, &project));
        assert_eq!(going.hear(), "ok");
        let (run, helper) = (going.run.id(), helper_of(going.run.id()));
        // a terminal's `^Z` goes to a whole group, each process the run is made of
        let group = run.to_string();
        let members = || processes(|pid, _| stat(pid).is_some_and(|stat| stat[2] == group));
        assert!(!members().contains(&helper), "{flags:?}");
        gro_sys::signal_process_group(run, SIGSTOP).unwrap();
        wait_until("the run wasn't stopped", || {
            let members = members();
            let is_stopped = |pid: &u32| stat(*pid).is_some_and(|stat| stat[0] == "T");
            members.contains(&run) && members.iter().all(is_stopped)
        });
        assert_ne!(stat(helper).unwrap()[0], "T", "{flags:?}");
        std::fs::write(&ask, "").unwrap();
        gro_sys::signal_process_group(run, SIGCONT).unwrap();
        assert_eq!(going.hear(), "ok", "{flags:?}");
        assert_eq!(wait_bounded("the run", &mut going.run).code(), Some(0));
        std::fs::remove_file(&ask).unwrap();
    }
}

/// A run started with any of its standard streams closed has its helper.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_with_closed_stdio_has_its_helper() {
    let project = project("run_net_closed");
    for closed in ["<&-", ">&-", "2>&-", "<&- >&- 2>&-"] {
        let site = Site::start().unwrap();
        let ok = format!("{}/ok", site.origin);
        let mut shell = Command::new("sh");
        shell.args(["-c", &format!("exec \"$0\" \"$@\" {closed}")]);
        let hosts = allow_net(&site.host);
        let command = wrapped_fgro_command(shell, &["run", &hosts, "main.mjs", &ok]);
        let (code, _, stderr) = ended(in_project(command, &project));
        assert_eq!((code, &*stderr), (Some(0), ""), "{closed}");
        // what reached the server, which a closed stdout can't say
        let mut asked = std::net::TcpStream::connect(&site.host).unwrap();
        write!(asked, "GET /seen HTTP/1.1\r\nHost: a\r\n\r\n").unwrap();
        let mut seen = String::new();
        std::io::Read::read_to_string(&mut asked, &mut seen).unwrap();
        assert!(seen.contains("/ok"), "{closed}: {seen}");
    }
}

/// A run that's the first process of its pid namespace, as a container's is, has its
/// helper, and each signal that ends the run ends both.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_that_is_the_first_process_has_its_helper() {
    if host_namespace_probe() != "entered" {
        println!("not run: no namespace to be first in");
        return;
    }
    let project = project("run_net_first");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let hosts = allow_net(&site.host);
    let command = first_process_command(None, &["run", &hosts, "waits.mjs", &ok]);
    let mut run = FirstProcess::start(in_project(command, &project));
    let said = run.stdout.recv_timeout(DEADLINE).unwrap();
    assert_eq!(said, "ok\n");
    let helper = helper_of(run.pid);
    run.signal("TERM");
    assert_eq!(run.code("the run"), Some(128 + 15));
    wait_until("the helper outlived the run", || !runs(helper));
}

/// The helper's argument with no run's message on stdin is a command of Gro's that
/// doesn't exist, whatever stdin is, answered as at once and as any other is.
#[test]
fn the_helper_s_argument_typed_by_hand_is_an_unknown_command() {
    let project = project("run_net_typed");
    let typed = |word: &str, stdin: Stdio| {
        let mut command = fgro_command(&[word]);
        command
            .current_dir(&project.0)
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut typed = KillOnDrop(command.spawn().unwrap());
        let stdout = support::drain(typed.stdout.take().unwrap());
        let stderr = support::drain(typed.stderr.take().unwrap());
        let code = wait_bounded(word, &mut typed).code();
        let text = |read: std::thread::JoinHandle<Vec<u8>>| {
            String::from_utf8(read.join().unwrap()).unwrap()
        };
        (code, text(stdout), text(stderr))
    };
    let other = typed("net-helpex", Stdio::null());
    let expected = (
        other.0,
        other.1.replace("net-helpex", HELPER_ARG),
        other.2.replace("net-helpex", HELPER_ARG),
    );
    assert_ne!(expected.0, Some(0));
    assert_eq!(typed(HELPER_ARG, Stdio::null()), expected);
    // held open and silent, as a program that starts it by a socket would
    let (held, stream) = UnixStream::pair().unwrap();
    let same = stream.try_clone().unwrap();
    assert_eq!(typed(HELPER_ARG, OwnedFd::from(stream).into()), expected);
    // no stream is a pair a run made, whatever is written there
    (&held).write_all(&first_message(&["localhost"])).unwrap();
    assert_eq!(typed(HELPER_ARG, OwnedFd::from(same).into()), expected);
    let (_held, silent) = control_pair().unwrap();
    assert_eq!(typed(HELPER_ARG, silent.into()), expected);
    let (held, spoken) = control_pair().unwrap();
    send(held.as_fd(), b"gro net-helper").unwrap();
    assert_eq!(typed(HELPER_ARG, spoken.into()), expected);
    // nor is any other command a helper, whatever a run's message on its stdin says
    let (held, asked) = control_pair().unwrap();
    send(held.as_fd(), &first_message(&["localhost"])).unwrap();
    assert_eq!(typed("net-helpex", asked.into()), other);
}
