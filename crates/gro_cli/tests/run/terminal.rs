//! A terminal's job control over a run, as a shell has it, on a
//! pseudo-terminal (`fixtures/run/terminal/shell.py`): `^Z`, `fg`, and `^C`
//! with a program in the run's process group and one that leads its own, and
//! the terminal's foreground after a program took it: handed back by the
//! program where the run sees the machine's processes, and taken back for the run
//! where it has a process list of its own, in which a program can't.
//! What the cases read of a run from outside it is how the processes the
//! shell started stop and end, the terminal's foreground group, and files
//! the run's processes write or lock, never a pid one of them wrote.

use super::temp_fixtures;
use crate::support::{needs_a_process_list, run_makes_a_process_list, spawn, wrapped_fgro_command};

const SHELL: &str = include_str!("../fixtures/run/terminal/shell.py");
const ANSWERS: &str = include_str!("../fixtures/run/terminal/answers.js");
const ANSWERS_PY: &str = include_str!("../fixtures/run/terminal/answers.py");
const HAND_BACK: &str = include_str!("../fixtures/run/terminal/hand_back.js");
const TAKES_PY: &str = include_str!("../fixtures/run/terminal/takes.py");
const READS_PY: &str = include_str!("../fixtures/run/terminal/reads.py");
const TAKES: &str = include_str!("../fixtures/run/terminal/takes.js");
const SETS_MODES_PY: &str = include_str!("../fixtures/run/terminal/sets_modes.py");
const READS_ITSELF: &str = include_str!("../fixtures/run/terminal/reads_itself.js");
const INHERITS_PY: &str = include_str!("../fixtures/run/terminal/inherits.py");

/// What `shell.py`'s `case` printed of `gro run` on `file`, given the case's name,
/// which writes `out/` as its programs do, and the text the terminal showed.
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
            ("reads_itself.js", READS_ITSELF),
            ("takes.js", TAKES),
            ("sets_modes.py", SETS_MODES_PY),
            ("inherits.py", INHERITS_PY),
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
            case,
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

/// A program that took the terminal's foreground hands it back to the run's
/// group, the job's, where the run sees the machine's processes. In a process list
/// of the run's own the program's call fails, since that group has no id there, and
/// the foreground is the job's again once the program has ended. So the next
/// program that shares the group reads the terminal, where one in the background
/// would be stopped.
#[test]
fn a_program_hands_the_terminal_s_foreground_back_to_the_run() {
    let (seen, shown) = shell_saw("hand_back", "hand_back.js");
    let handed_back = if run_makes_a_process_list() {
        "ESRCH"
    } else {
        "ok"
    };
    assert_eq!(
        seen,
        format!(
            "while taken: another group in the foreground\n\
             taken: ok\n\
             handed back: {handed_back}\n\
             after: going on, the job in the foreground\n\
             the run: exited 0\n\
             read: typed\n"
        ),
        "{shown}"
    );
}

/// The terminal's keys reach the run after such a program with no other started,
/// so nothing reads the terminal: `^Z` stops it, and `^C` ends it.
#[test]
fn the_terminal_s_keys_reach_the_run_after_a_program_took_its_foreground() {
    let (seen, shown) = shell_saw("keys", "takes.js");
    assert_eq!(
        seen,
        "while taken: another group in the foreground\n\
         after: going on, the job in the foreground\n\
         ^Z: stopped by SIGTSTP\n\
         ^C: ended by SIGINT\n",
        "{shown}"
    );
}

/// The next program sets the terminal's modes, which stops one in the background.
#[test]
fn a_program_sets_the_terminal_s_modes_after_one_took_its_foreground() {
    let (seen, shown) = shell_saw("modes", "takes.js");
    assert_eq!(
        seen,
        "while taken: another group in the foreground\n\
         after: going on, the job in the foreground\n\
         the run: exited 0\n\
         set: ok\n",
        "{shown}"
    );
}

/// A program killed at its `timeout_ms` hands nothing back: in a process list of
/// its own the run has the foreground again, and without one it stays with the group
/// that's gone, so the next program that reads the terminal is refused or stopped.
#[test]
fn a_program_killed_with_the_terminal_s_foreground_leaves_it_to_the_run() {
    if !needs_a_process_list("a_program_killed_with_the_terminal_s_foreground_leaves_it_to_the_run")
    {
        return;
    }
    let (seen, shown) = shell_saw("killed", "takes.js");
    assert_eq!(
        seen,
        "while taken: another group in the foreground\n\
         after: going on, the job in the foreground\n\
         the program: timed out\n\
         the run: exited 0\n\
         read: typed\n",
        "{shown}"
    );
}

/// The run's end takes the foreground back from a program that still holds it, which
/// ends with the run's process list, so what the job goes on with reads the
/// terminal.
#[test]
fn a_run_that_ends_leaves_the_terminal_s_foreground_to_its_job() {
    if !needs_a_process_list("a_run_that_ends_leaves_the_terminal_s_foreground_to_its_job") {
        return;
    }
    let (seen, shown) = shell_saw("exits", "takes.js");
    assert_eq!(
        seen,
        "while taken: another group in the foreground\n\
         after: going on, the job in the foreground\n\
         the run: exited 3\n\
         the script: exited 0\n\
         read: typed\n",
        "{shown}"
    );
}

/// A run in the background leaves the foreground to the shell, though a program that
/// shares its streams ends there, and that program holds nothing of the run's above
/// its three streams.
#[test]
fn a_run_in_the_background_leaves_the_terminal_to_the_shell() {
    let (seen, shown) = shell_saw("background", "takes.js");
    assert_eq!(
        seen,
        "after: going on, the shell in the foreground\n\
         inherited: nothing\n\
         SIGINT: ended by SIGINT\n\
         then: the shell in the foreground\n",
        "{shown}"
    );
}

/// A program of a run in the background that took the foreground leaves it to the
/// shell, which held it as the program started, by its own call or, in a process list
/// of the run's own, by the process that waits for the run. A shell that reads a
/// terminal another group holds is told the terminal has ended, and exits.
#[test]
fn a_program_of_a_run_in_the_background_leaves_the_foreground_to_the_shell() {
    let (seen, shown) = shell_saw("background_takes", "takes.js");
    assert_eq!(
        seen,
        "while taken: another group in the foreground\n\
         after: going on, the shell in the foreground\n",
        "{shown}"
    );
}

/// So does one that started in the foreground and took it once the job was stopped
/// and went on in the background.
#[test]
fn a_program_of_a_run_moved_to_the_background_leaves_the_foreground_to_the_shell() {
    let (seen, shown) = shell_saw("moved", "takes.js");
    assert_eq!(
        seen,
        "^Z: stopped by SIGTSTP\n\
         while taken: another group in the foreground\n\
         after: going on, the shell in the foreground\n",
        "{shown}"
    );
}

/// A run that reads the terminal itself is stopped there in the background, as any
/// program is, and reads the line typed once it has the foreground; `^C` ends it
/// with its next read waiting.
#[test]
fn a_run_that_reads_the_terminal_answers_to_job_control() {
    let (seen, shown) = shell_saw("reads_itself", "reads_itself.js");
    assert_eq!(
        seen,
        "in the background: stopped by SIGTTIN\n\
         read: typed\n\
         ^C: ended by SIGINT\n",
        "{shown}"
    );
}
