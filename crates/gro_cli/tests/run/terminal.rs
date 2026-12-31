//! A terminal's job control over a run, as a shell has it, on a
//! pseudo-terminal (`fixtures/run/terminal/shell.py`): `^Z`, `fg`, and `^C`
//! with a program in the run's process group and one that leads its own, and
//! the terminal's foreground after a program took it and handed it back.
//! What the cases read of a run from outside it is how the processes the
//! shell started stop and end, the terminal's foreground group, and files
//! the run's processes write or lock, never a pid one of them wrote.

use super::temp_fixtures;
use crate::support::{spawn, wrapped_fgro_command};

const SHELL: &str = include_str!("../fixtures/run/terminal/shell.py");
const ANSWERS: &str = include_str!("../fixtures/run/terminal/answers.js");
const ANSWERS_PY: &str = include_str!("../fixtures/run/terminal/answers.py");
const HAND_BACK: &str = include_str!("../fixtures/run/terminal/hand_back.js");
const TAKES_PY: &str = include_str!("../fixtures/run/terminal/takes.py");
const READS_PY: &str = include_str!("../fixtures/run/terminal/reads.py");

/// What `shell.py`'s `case` printed of `gro run` on `file`, which writes
/// `out/` as its programs do, and the text the terminal showed.
fn shell_saw(case: &str, file: &str) -> (String, String) {
    let fixtures = temp_fixtures(
        &format!("terminal_{case}"),
        &[
            ("shell.py", SHELL),
            ("answers.js", ANSWERS),
            ("answers.py", ANSWERS_PY),
            ("hand_back.js", HAND_BACK),
            ("takes.py", TAKES_PY),
            ("reads.py", READS_PY),
            ("out/.keep", ""),
        ],
    );
    let mut shell = std::process::Command::new("python3");
    shell.args(["-I", "shell.py", case]);
    let mut command = wrapped_fgro_command(
        shell,
        &[
            "run",
            "--allow-run=python3",
            "--allow-run-write=python3:out",
            "--allow-write=out",
            file,
        ],
    );
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// `^Z` stops the job for the shell that waits on it: the run and a program
/// that inherits its streams, which share the job's process group, while a
/// captured one, leading its own in the terminal's session, runs on. `fg` has
/// both go on, and `^C` ends the run by `SIGINT` with neither program left.
#[test]
fn a_job_stops_goes_on_and_ends_by_the_terminal_s_keys() {
    let (seen, shown) = shell_saw("alone", "answers.js");
    assert_eq!(
        seen,
        "leading: shared nothing, captured a group\n\
         ^Z: stopped by SIGTSTP\n\
         stopped: run, shared\n\
         fg: run, shared, captured answer\n\
         running: shared, captured\n\
         ^C: ended by SIGINT\n\
         left: none\n",
        "{shown}"
    );
}

/// So it does in a pipeline, whose processes a shell starts in one group:
/// the run and the `cat` it's piped into stop, go on, and end together.
#[test]
fn a_pipeline_stops_goes_on_and_ends_by_the_terminal_s_keys() {
    let (seen, shown) = shell_saw("piped", "answers.js");
    assert_eq!(
        seen,
        "leading: shared nothing, captured a group\n\
         ^Z: stopped by SIGTSTP, stopped by SIGTSTP\n\
         stopped: run, shared\n\
         fg: run, shared, captured answer\n\
         running: shared, captured\n\
         ^C: ended by SIGINT, ended by SIGINT\n\
         left: none\n",
        "{shown}"
    );
}

/// A program that takes the terminal's foreground can hand it back to the
/// run's group, the job's, so the next program that shares the group reads
/// the terminal, where one in the background would be stopped.
#[test]
fn a_program_hands_the_terminal_s_foreground_back_to_the_run() {
    let (seen, shown) = shell_saw("hand_back", "hand_back.js");
    assert_eq!(
        seen,
        "while taken: another group in the foreground\n\
         taken: ok\n\
         handed back: ok\n\
         after: going on, the job in the foreground\n\
         the run: exited 0\n\
         read: typed\n",
        "{shown}"
    );
}
