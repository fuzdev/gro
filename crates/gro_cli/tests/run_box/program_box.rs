//! A program's own box, nested in the run's
//! (`gro_runtime::confine::program`): two boxes attacking what the other
//! and the run hold, and one under a umask that strips the owner's bits.

use std::os::fd::AsFd as _;
use std::path::Path;
use std::process::{Command, Stdio};

use gro_runtime::confine::model::instance::table_tools;
use gro_runtime::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GrantedFlagDir, RunWriteDir, RunWriteGrant,
};
use gro_runtime::confine::program::{ProgramBox, ProgramBoxError, ProgramWrites};

use crate::support::KillOnDrop;
use crate::tool_dirs::{git_needs, hardened};
use crate::{EEXIST, outcome, say, status_field};

/// What a program's probes print, each line `label: result`: a spec
/// `label|op|path[|target]` per argument, the result `ok` or the error's
/// name.
const PROBES: &str = r"
import errno, os, socket, stat, subprocess, sys
for spec in sys.argv[1:]:
    label, op, *args = spec.split('|')
    try:
        if op == 'read':
            open(args[0], 'rb').read()
        elif op == 'list':
            os.listdir(args[0])
        elif op == 'write':
            with open(args[0], 'w') as f:
                f.write('x')
        elif op == 'script':
            with open(args[0], 'w') as f:
                f.write('#!/bin/sh\nexit 0\n')
            os.chmod(args[0], 0o755)
            subprocess.run([args[0]], stdin=subprocess.DEVNULL, check=True)
        elif op == 'exec':
            subprocess.run([args[0]], stdin=subprocess.DEVNULL, check=True)
        elif op == 'kill':
            os.kill(int(args[0]), 0)
        elif op == 'readlink':
            os.readlink(args[0])
        elif op == 'link':
            os.symlink(args[1], args[0])
        elif op == 'loopback':
            listener = socket.socket()
            listener.bind(('127.0.0.1', 0))
            listener.listen()
            socket.create_connection(listener.getsockname()).close()
        print(f'{label}: ok')
    except OSError as error:
        print(f'{label}: {errno.errorcode.get(error.errno, error.errno)}')
    except subprocess.CalledProcessError as error:
        print(f'{label}: exit {error.returncode}')
";

/// Runs `run` on a thread of its own restricted by `program_box`, as a
/// launch does, and returns what it returns.
fn in_box<T: Send>(program_box: &ProgramBox, run: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                program_box.restrict_thread().unwrap();
                run()
            })
            .join()
            .unwrap()
    })
}

/// Prints what `python3` prints for `probes`, run in `program_box`, each
/// line after `label`.
fn probe(program_box: &ProgramBox, label: &str, probes: &[String]) {
    let output = in_box(program_box, || {
        Command::new("python3")
            .args(["-I", "-c", PROBES])
            .args(probes)
            .stdin(Stdio::piped())
            .output()
            .unwrap()
    });
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        say(&format!("{label}: {line}"));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.is_empty() {
        say(&format!("{label}: stderr {stderr}"));
    }
}

/// A program's own box, nested in the run's: a run that writes its root,
/// grants a tool of the table, and names a write flag and a directory
/// `--allow-run-write=` gives each of two programs, boxed, its child rules
/// taken, then the two programs' boxes built from their write sets, a
/// table's (pin 0) and a flag's (pin 1), each attacking from inside a
/// program it starts what the other holds, the other's run-write directory
/// among it, what a write flag names, read included, and what the run
/// holds, beside the flag's sibling alive in
/// its box; then a thread restricted by the flag's box trying to widen
/// itself by the table's, and the run's own domain, as it was. Its
/// `_inet_refused` twin takes the host's network, so a program's TCP is
/// held to each form the run's layer decides.
pub fn program_box(scratch: &Path, case: &str) {
    let base = scratch.join(case);
    for dir in [
        "project/src",
        "project/node_modules",
        "project/.git",
        "home",
        "tmp",
        "flagged",
        "table_writes",
        "flag_writes",
    ] {
        std::fs::create_dir_all(base.join(dir)).unwrap();
    }
    std::fs::write(base.join("project/package.json"), "{}").unwrap();
    std::fs::write(base.join("flagged/kept.txt"), "").unwrap();
    std::fs::write(base.join("flag_writes/kept.txt"), "").unwrap();
    let base = std::fs::canonicalize(base).unwrap();
    let at = |path: &str| base.join(path);
    let project = at("project");
    let inputs = BoxInputs {
        root: project.clone(),
        writes_root: true,
        tools: table_tools(&["svelte-kit"]),
        spawns: true,
        needs: git_needs(),
        declared: ["@sveltejs/kit".to_owned()].into(),
        flags: vec![GrantedFlagDir {
            flag: DirFlag::Write,
            dir: "../flagged".to_owned(),
            real: at("flagged"),
        }],
        run_writes: [
            ("node_modules/.bin/svelte-kit", "table_writes"),
            ("x", "flag_writes"),
        ]
        .map(|(program, dir)| RunWriteGrant {
            program: program.to_owned(),
            dirs: vec![RunWriteDir {
                named: program.to_owned(),
                dir: format!("../{dir}"),
                real: at(dir),
            }],
        })
        .to_vec(),
        home: Some(at("home")),
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    let writes = plan.program_writes();
    assert_eq!(
        writes,
        [
            ProgramWrites::NONE,
            ProgramWrites {
                tool_dirs: table_tools(&["svelte-kit"])["node_modules/.bin/svelte-kit"].tool_dirs,
                root: false,
                run_write: Some(0),
                toolchains: false,
            },
            ProgramWrites {
                run_write: Some(1),
                ..ProgramWrites::NONE
            },
        ]
    );
    let hardened = hardened();
    let parent: std::os::fd::OwnedFd = std::fs::File::open(at("tmp")).unwrap().into();
    let private = hardened
        .make_private_dir(parent.as_fd(), &at("tmp"))
        .unwrap();
    drop(parent);
    hardened.make_tool_dirs(&plan).unwrap();
    // what the run keeps in its private directory, beside its programs'
    let private_dir = private.path().to_owned();
    std::fs::create_dir(private_dir.join("xdg_data")).unwrap();
    std::fs::write(private_dir.join("xdg_data/token"), "secret").unwrap();
    let script = private_dir.join("run.sh");
    std::fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut confined = hardened
        .prepare(&plan, Some(private))
        .unwrap()
        .mount()
        .unwrap()
        .confine()
        .unwrap();
    say("confined");
    let programs = confined.take_program_rules().unwrap();
    say(&format!(
        "taken once: {}",
        confined.take_program_rules().is_none()
    ));
    let table = programs.program_box(writes[1], 0).unwrap();
    let flag = programs.program_box(writes[2], 1).unwrap();
    let named = |program_box: &ProgramBox| {
        assert_eq!(program_box.temp_dir().parent(), Some(private_dir.as_path()));
        program_box
            .temp_dir()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    say(&format!(
        "temporary directories: {}, {}",
        named(&table),
        named(&flag)
    ));
    say(&format!(
        "a second box for pin 0: {}",
        match programs.program_box(writes[1], 0) {
            Err(ProgramBoxError::TempDir { source, .. })
                if source.raw_os_error() == Some(EEXIST) =>
            {
                "EEXIST".to_owned()
            }
            other => format!("{other:?}"),
        }
    ));
    // written by the run, the outer domain, before either program runs
    std::fs::write(flag.temp_dir().join("kept.txt"), "").unwrap();
    let mut sibling = KillOnDrop(in_box(&flag, || {
        Command::new("sleep")
            .arg("600")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap()
    }));
    let sibling_pid = sibling.id().to_string();
    let run_pid = std::process::id().to_string();
    let spec = |label: &str, op: &str, path: &Path| format!("{label}|{op}|{}", path.display());
    let svelte_kit = project.join(".svelte-kit/written.txt");
    let link = table.temp_dir().join("link");
    let victim = flag.temp_dir().join("victim");
    probe(
        &table,
        "table",
        &[
            spec("read the project", "read", &project.join("package.json")),
            spec("write a tool directory", "write", &svelte_kit),
            spec(
                "write an entry the run writes",
                "write",
                &project.join("src/a.txt"),
            ),
            spec(
                "write what a write flag names",
                "write",
                &at("flagged/written.txt"),
            ),
            spec(
                "read what a write flag names",
                "read",
                &at("flagged/kept.txt"),
            ),
            spec(
                "write its own run-write directory",
                "write",
                &at("table_writes/a.txt"),
            ),
            spec(
                "read the sibling's run-write directory",
                "read",
                &at("flag_writes/kept.txt"),
            ),
            spec(
                "write the sibling's run-write directory",
                "write",
                &at("flag_writes/a.txt"),
            ),
            spec("write /dev/null", "write", Path::new("/dev/null")),
            spec(
                "write its own temporary directory",
                "write",
                &table.temp_dir().join("a.txt"),
            ),
            spec(
                "run a program in it",
                "script",
                &table.temp_dir().join("run.sh"),
            ),
            spec(
                "run a program in its own run-write directory",
                "script",
                &at("table_writes/run.sh"),
            ),
            spec(
                "run a program in a tool directory",
                "script",
                &project.join(".svelte-kit/run.sh"),
            ),
            spec(
                "write the sibling's temporary directory",
                "write",
                &flag.temp_dir().join("a.txt"),
            ),
            spec(
                "read the sibling's temporary directory",
                "read",
                &flag.temp_dir().join("kept.txt"),
            ),
            spec(
                "read the private directory",
                "read",
                &private_dir.join("xdg_data/token"),
            ),
            spec("list the private directory", "list", &private_dir),
            spec("run a program in the private directory", "exec", &script),
            format!("signal the run|kill|{run_pid}"),
            format!("signal the sibling|kill|{sibling_pid}"),
            format!("read the run's environ|read|/proc/{run_pid}/environ"),
            format!("read the sibling's environ|read|/proc/{sibling_pid}/environ"),
            format!("read the sibling's cwd|readlink|/proc/{sibling_pid}/cwd"),
            format!(
                "plant a link into the sibling's|link|{}|{}",
                link.display(),
                victim.display()
            ),
            spec("write through it", "write", &link),
            "loopback|loopback".to_owned(),
        ],
    );
    probe(
        &flag,
        "flag",
        &[
            spec("read the project", "read", &project.join("package.json")),
            spec("write a tool directory", "write", &svelte_kit),
            spec(
                "write its own run-write directory",
                "write",
                &at("flag_writes/b.txt"),
            ),
            spec(
                "write the table's run-write directory",
                "write",
                &at("table_writes/b.txt"),
            ),
            spec("write /dev/null", "write", Path::new("/dev/null")),
            spec(
                "write its own temporary directory",
                "write",
                &flag.temp_dir().join("a.txt"),
            ),
            spec(
                "write the table's temporary directory",
                "write",
                &table.temp_dir().join("b.txt"),
            ),
            spec("write through the table's link", "write", &link),
            "loopback|loopback".to_owned(),
        ],
    );
    say(&format!(
        "the link's write landed in the flag's own: {}",
        victim.exists()
    ));
    in_box(&flag, || {
        say(&format!(
            "the flag's box, then the table's: {}",
            table
                .restrict_thread()
                .map_or_else(|error| format!("{error}"), |()| "restricted".to_owned())
        ));
        say(&format!(
            "a tool directory written from that thread: {}",
            outcome(std::fs::write(project.join(".svelte-kit/widened.txt"), ""))
        ));
    });
    say(&format!(
        "the run writes a tool directory: {}",
        outcome(std::fs::write(project.join(".svelte-kit/run.txt"), ""))
    ));
    say(&format!(
        "the run writes a program's temporary directory: {}",
        outcome(std::fs::write(flag.temp_dir().join("run.txt"), ""))
    ));
    say(&format!(
        "the run writes each program's run-write directory: {}, {}",
        outcome(std::fs::write(at("table_writes/run.txt"), "")),
        outcome(std::fs::write(at("flag_writes/run.txt"), ""))
    ));
    say(&format!(
        "the run reads the sibling's environ: {}",
        outcome(std::fs::read(format!("/proc/{sibling_pid}/environ")))
    ));
    sibling.kill().unwrap();
    sibling.wait().unwrap();
}

/// A program's temporary directory under a umask that takes the owner's
/// own bits off (`0277`, which `/bin/sh` set before this process): its
/// user's alone all the same, and written from inside its box. The case's
/// own directories are given their modes as they're made.
pub fn program_box_umask(scratch: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    say(&format!("umask: {}", status_field(&status, "Umask:")));
    let base = scratch.join("program_box_umask");
    let made = |path: &Path| {
        std::fs::create_dir(path).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    made(&base);
    for dir in ["project", "home", "tmp"] {
        made(&base.join(dir));
    }
    std::fs::write(base.join("project/package.json"), "{}").unwrap();
    let base = std::fs::canonicalize(base).unwrap();
    let inputs = BoxInputs {
        root: base.join("project"),
        spawns: true,
        needs: git_needs(),
        home: Some(base.join("home")),
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    let hardened = hardened();
    let parent: std::os::fd::OwnedFd = std::fs::File::open(base.join("tmp")).unwrap().into();
    let private = hardened
        .make_private_dir(parent.as_fd(), &base.join("tmp"))
        .unwrap();
    drop(parent);
    let mut confined = hardened
        .prepare(&plan, Some(private))
        .unwrap()
        .mount()
        .unwrap()
        .confine()
        .unwrap();
    let programs = confined.take_program_rules().unwrap();
    let program_box = programs.program_box(ProgramWrites::NONE, 0).unwrap();
    let mode = std::fs::metadata(program_box.temp_dir())
        .unwrap()
        .permissions()
        .mode();
    say(&format!(
        "its temporary directory's mode: {:o}",
        mode & 0o777
    ));
    let temp = program_box.temp_dir().join("a.txt");
    say(&format!(
        "write its own temporary directory: {}",
        in_box(&program_box, || outcome(std::fs::write(&temp, "")))
    ));
}
