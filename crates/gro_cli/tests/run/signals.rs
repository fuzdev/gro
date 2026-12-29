//! How a `SIGINT`, `SIGTERM`, or `SIGHUP` ends `gro` where it's the first
//! process of a pid namespace, as a container's is, whose default action for
//! each the kernel drops, and that nothing handles one anywhere else until a
//! run starts a child. The cases need unprivileged user namespaces. A
//! command of Gro's is `verb.rs`'s case, and a run's children `spawn.rs`'s.

use std::os::unix::process::ExitStatusExt as _;
use std::process::{Command, Stdio};

use super::temp_fixtures;
use crate::support::{
    self, DEADLINE, ENDING_SIGNALS, FirstProcess, KillOnDrop, first_process_command,
    wrapped_fgro_command,
};

/// Programs that end only by a signal, each printing `ready` first: one
/// that waits, one that never yields, and one with a child.
const PROGRAMS: [(&str, &str); 3] = [
    (
        "waits.js",
        "console.log('ready');\nsetInterval(() => {}, 1000);\n",
    ),
    ("spins.js", "console.log('ready');\nwhile (true);\n"),
    (
        "child.js",
        "import { spawn } from '@fuzdev/gro/spawn.ts';\n\
         await spawn.program('sleep').start(['300'], { stdio: 'ignore' });\n\
         console.log('ready');\n",
    ),
];

/// Each signal ends a run that's the first process with 128 plus its
/// number, whether or not it started a child, and one its JS never yields to.
#[test]
fn a_run_that_is_the_first_process_exits_with_a_signal_s_code() {
    let fixtures = temp_fixtures("signals_first", &PROGRAMS);
    for (file, _) in PROGRAMS {
        for (signal, number) in ENDING_SIGNALS {
            let mut command = first_process_command(None, &["run", "--allow-run=sleep", file]);
            command.current_dir(&fixtures.0);
            let mut run = FirstProcess::start(command);
            assert_eq!(
                run.stdout.recv_timeout(DEADLINE).as_deref(),
                Ok("ready\n"),
                "{file}: {:?}",
                run.stderr.try_iter().collect::<Vec<_>>()
            );
            run.signal(signal);
            let what = format!("{file}: {signal}");
            assert_eq!(run.code(&what), Some(128 + number), "{what}");
        }
    }
}

/// So does each end an eval, printing no envelope: one waiting for its
/// driver, before its box is up or an isolate made, and one whose module
/// never yields.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "`gro eval` runs only from a snapshot build"
)]
fn an_eval_that_is_the_first_process_exits_with_a_signal_s_code() {
    let fixtures = temp_fixtures(
        "signals_first_eval",
        &[(
            "spins.js",
            "console.log('ready');\nwhile (true);\nexport default 1;\n",
        )],
    );
    let timeout = support::long_timeout();
    let spins = ["eval", "--timeout", &timeout, "spins.js"];
    for (what, args) in [
        ("driver", &["eval", "--driver", "-", "spins.js"][..]),
        ("spins", &spins),
    ] {
        for (signal, number) in ENDING_SIGNALS {
            let mut command = first_process_command(None, args);
            command.current_dir(&fixtures.0);
            let mut eval = FirstProcess::start(command);
            if what == "driver" {
                eval.await_handler();
            } else {
                assert_eq!(
                    eval.stderr.recv_timeout(DEADLINE).as_deref(),
                    Ok("ready\n"),
                    "{what}"
                );
            }
            eval.signal(signal);
            let what = format!("{what}: {signal}");
            assert_eq!(eval.code(&what), Some(128 + number), "{what}");
            assert_eq!(eval.stdout.iter().collect::<String>(), "", "{what}");
        }
    }
}

/// A signal the first process inherits ignored, as `nohup` leaves `SIGHUP`,
/// stays ignored, and another ends it.
#[test]
fn a_signal_the_first_process_inherits_ignored_stays_ignored() {
    let fixtures = temp_fixtures("signals_ignored", &PROGRAMS[..1]);
    for (ignored, _) in ENDING_SIGNALS {
        for (signal, number) in ENDING_SIGNALS {
            if signal == ignored {
                continue;
            }
            let mut command = first_process_command(Some(ignored), &["run", "waits.js"]);
            command.current_dir(&fixtures.0);
            let mut run = FirstProcess::start(command);
            assert_eq!(run.stdout.recv_timeout(DEADLINE).as_deref(), Ok("ready\n"));
            // one it handled would end it before the next is sent, or be
            // pending with it
            run.signal(ignored);
            std::thread::sleep(std::time::Duration::from_millis(200));
            run.signal(signal);
            let what = format!("{ignored} ignored, {signal}");
            assert_eq!(run.code(&what), Some(128 + number), "{what}");
        }
    }
}

/// Anywhere else a run that has started no child handles none of them, and
/// dies by each one's default action.
#[test]
fn a_run_that_is_not_the_first_process_handles_no_signal_until_it_starts_a_child() {
    let fixtures = temp_fixtures("signals_other", &PROGRAMS[..1]);
    for (signal, number) in ENDING_SIGNALS {
        let mut env = Command::new("env");
        env.arg("--default-signal=INT,TERM,HUP");
        let mut command = wrapped_fgro_command(env, &["run", "waits.js"]);
        command
            .current_dir(&fixtures.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut run = KillOnDrop(command.spawn().unwrap());
        let stdout = support::lines(run.stdout.take().unwrap());
        assert_eq!(stdout.recv_timeout(DEADLINE).as_deref(), Ok("ready\n"));
        for (name, number) in ENDING_SIGNALS {
            assert!(!support::catches(run.id(), number), "{name}");
        }
        let killed = Command::new("kill")
            .args([format!("-{signal}"), run.id().to_string()])
            .status()
            .unwrap();
        assert!(killed.success(), "{signal}");
        let status = support::wait_bounded(signal, &mut run);
        assert_eq!(status.signal(), Some(number), "{signal}: {status}");
    }
}
