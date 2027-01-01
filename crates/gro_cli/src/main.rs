//! `fgro`, as Cargo names the binary, which prints its name and ships as
//! `gro`: Gro on its own JS runtime, beside the Node gro.
//!
//! - `gro run <file> [<args...>]` runs an ES module (JS or TypeScript) from
//!   disk until its event loop drains, every argument after the file the
//!   script's (`cli::RunInvocation`), its entry resolved on the main thread
//!   and the run started in the run's kernel box there, as a command of
//!   Gro's is (`start`), or under `-A` in none; the reference is
//!   `src/docs/run.md`
//! - `gro eval <module> [--driver -] [--export NAME] [--jit] [--timeout MS]
//!   [--graph]` evaluates a module to JSON data in a kernel box and prints
//!   one envelope on stdout; the reference is `src/docs/eval.md`
//! - `gro policy` diffs the project's policy file against what the modules
//!   gro runs from the project reach, then lists it against the host modules
//!   its installed packages' files import, running no JS and writing
//!   nothing, in no box, exit 0 whatever it lists (`policy`, which has its
//!   exit codes); the reference is `src/docs/authority.md` (§Listing it)
//! - `gro trust` trusts on this machine every directory outside the project
//!   that its boxed runs read, and `gro untrust` stops trusting them, each
//!   natively, in no box (`trust`, which has their exit codes); the
//!   reference is `src/docs/box.md`
//! - `gro --version` prints one line naming the version, the commit, the
//!   V8 version, and whether a snapshot is embedded (`version`)
//! - `gro --help` and `gro help` print gro's own help, its commands
//!   and their descriptions
//! - grant flags (`-A`, or any argument starting `--allow-`) before
//!   `eval`, `policy`, `trust`, `untrust`, `--version`, `--help`, `help`,
//!   or an internal subcommand are refused, exit 2, before anything reads
//!   the project, since none takes one (`cli::parse`); before `run`, as in
//!   `gro -A run x.ts`, the command line is a command of Gro's, whose
//!   pre-pass refuses them, exit 2, saying grant flags go after the
//!   command word
//! - `gro <command> [<args...>]`, for every other first argument, a flag,
//!   a path, or `--` among them, but the grant flags refused above, and for
//!   none, runs a command of Gro's (`gro check`, the listing): its
//!   pre-pass (`verb::prepass`) decides on the main thread, before any
//!   thread starts, whether it runs on gro from a generated entry,
//!   held to its closure's grants and the grant flags right after the
//!   command word, or on the project's Node gro (the Gro it installed, or
//!   Gro's own checkout's build), which it execs
//!   after one line saying why (`verb::fallback`), or neither; a run on
//!   gro then starts in the run's kernel box, its steps taken on the
//!   main thread in the order `start`'s module doc writes, or, on a
//!   kernel that can't hold the box, is refused, or under
//!   `GRO_FALLBACK=all` falls back as well; `gro` alone and
//!   `gro -v` alone, planned to run on gro, take the same probe of the
//!   kernel and are then answered natively, running no JS and in no box
//!   (`listing`); the reference is
//!   `src/docs/task.md` (§a command on gro)
//!
//! A run granted hosts starts this binary again as its network helper, told by its
//! first argument and by the message the run leaves on its stdin
//! (`gro_runtime::net_helper`). It's no command: without that message the argument is
//! a command of Gro's that doesn't exist.
//!
//! Every command but `eval` and the steps a command of Gro's or `gro run`
//! takes before its runtime runs on one thread with
//! [`gro_runtime::STACK_SIZE`] reserved, not on the main thread, so a debug
//! build stays inside the stack tsv's TypeScript strip is sized for,
//! whatever the platform's main thread has. `eval` keeps its process at one
//! thread until it is confined; the order of its steps is
//! `eval::confine_eval`'s, and a command of Gro's and `gro run` keep it
//! until the run's box is up.
//!
//! Exit codes, the same for `run` and `eval`: `0` success, `1` a run that
//! fails, `2` a usage error, an entry the resolver refuses included (one
//! that's missing, say), or under `eval` one that isn't a project's own.
//! An entry whose resolution fails reading the tree, on an I/O error or a
//! symlink loop, exits `1`: no change to the command line fixes it. A
//! program under `run` can exit with a code of its own, 0 to 255, by the
//! exit host module (`run::exit_code` has the rules); `gro run` exits `2`
//! too when `GRO_FALLBACK` names no policy, when its project root, found
//! by a `package.json` or a `node_modules` at or above the entry, is or
//! holds the home directory, and when it would run in no kernel box unless
//! `GRO_FALLBACK=all`, and its box adds the codes a command of Gro's box
//! does. A command of Gro's
//! exits as `run` does on gro, its code Gro's; with `2` when its
//! pre-pass refuses it (its grant flags, an `--allow-run-write=` naming a
//! program the command may start by no name or by one two share,
//! `GRO_FALLBACK`'s value, a working directory with no project's
//! `package.json`, a project's `package.json` or installed Gro's that can't
//! be read, a policy file it doesn't take, a fallback the project's files or
//! the host decide unless `GRO_FALLBACK=all`, or a fallback with no
//! installed or built Node gro or no `node` to run it), `1` when it refuses
//! a name that's no builtin, in a project that installs no Gro, when the
//! grants table or the working directory can't be read, or when `node` fails
//! to start; and with the Node gro's code when it falls back. Its box adds its own
//! (`start`'s module doc has them): `2` for what the caller changes
//! (`-A`, a socket on stdio, a project root, the working directory, that
//! is or holds the home directory, a directory a grant flag lists inside the
//! project that leads out of it through a symlink, or through one into a
//! dot-entry or `node_modules` it doesn't name, what the box's plan
//! refuses, an OS temporary directory inside the project or held by a rule
//! a program's box would take, a path planted where the box opens a rule or
//! makes a tool directory), `1` for a command of Gro's on a build with no
//! snapshot and a step of the box that failed. A `SIGINT`, `SIGTERM`, or
//! `SIGHUP` ends any of them by that signal, or as the first process of a
//! container with 128 plus its number (`exit_on_signals_as_process_1`).
//!
//! Features (the binary that ships never enables `phases` or `prices`):
//!
//! - `snapshot` embeds a startup snapshot with the code cache of its
//!   residual web scripts per engine, and the embed of Gro's own library
//!   (`embed`) with its code caches, its modules' and the peer files'
//!   (`make-embed` reads those from `node_modules`: `npm ci` first), all
//!   read from `GRO_SNAPSHOT_DIR`, the commit from
//!   `GRO_COMMIT`, and the version from `GRO_VERSION`; `cargo xtask build`
//!   makes it in two stages, the first running the internal
//!   `fgro make-snapshot <web-scripts> <dir>`, `fgro make-embed <src> <dir>`, and
//!   `fgro make-script-cache <engine> <dir>` for each engine.
//!   Without it, `gro` evaluates the runtime's sources at startup, reading
//!   the web extensions' JS from the build tree, embeds no library but
//!   makes its copy from the build tree's `src/` the first time a run needs
//!   it (`embed::load_embed`), with no code cache, names Cargo's version,
//!   and reads `GRO_TEST_UNBOXED`, a test's way to run `gro run` in no box
//!   (`start`), which no build with the feature reads
//! - `phases` writes a timestamp at each phase boundary to the file
//!   `GRO_PHASES_FILE` names (`gro_runtime::phases`), for
//!   `cargo xtask bench --phases`
//! - `prices` reads `GRO_PRICES_OFF`, eval's defaults and the steps of a
//!   command's box to turn off (`gro_runtime::prices`), for the bench's
//!   prices suites
//!
//! Without their features, `GRO_PHASES_FILE` and `GRO_PRICES_OFF` aren't read.
//!
//! Linux-only, as `gro_runtime` and `gro_sys` are: built for another OS the
//! crate fails to compile.

#[cfg(not(target_os = "linux"))]
compile_error!("gro_cli is Linux-only, as the gro_runtime it embeds is");

mod cli;
mod color;
mod embed;
mod error;
mod eval;
mod harden;
mod listing;
mod policy;
mod print;
mod run;
mod snapshot;
mod start;
mod thread;
mod trust;
mod verb;
mod version;

use std::ffi::OsString;

use gro_runtime::net_helper::{self, HELPER_ARG};
use gro_runtime::{phases, prices};

use crate::cli::{Invocation, Task};
use crate::embed::make_embed;
use crate::error::CliError;
use crate::print::stdout_line;
use crate::snapshot::{make_script_cache, make_snapshot};
use crate::thread::run_on_sized_stack;

/// The caller must change the arguments before re-running.
const EXIT_USAGE: u8 = 2;

/// The program failed.
const EXIT_FAILURE: u8 = 1;

/// A panic, Rust's own exit code for one, restated because the panicking
/// thread is joined rather than unwinding out of `main`. Only a debug build
/// reaches it: the release profile aborts on a panic.
const EXIT_PANIC: u8 = 101;

fn main() {
    phases::start();
    exit_on_signals_as_process_1();
    end(main_code());
}

/// Has a `SIGINT`, `SIGTERM`, or `SIGHUP` end this process with 128 plus the
/// signal's number when it's the first of a pid namespace, as a container's
/// is, for which the kernel drops a signal left at its default action. Any
/// other process is left as it is, ended by that action, until a run's first
/// launch installs the same handler.
///
/// It comes before the arguments are read, so it covers every command; one
/// that arrives while the process is still loading is dropped. A fallback's
/// exec puts the default actions back, so there it's `node` that decides.
fn exit_on_signals_as_process_1() {
    if std::process::id() == 1 {
        // it never fails for these signals, and if it did, a run would ask
        // again at its first launch, and refuse it
        let _ = gro_sys::signal::guard_children_on_signal();
    }
}

/// Ends the process with `code`, after a phases build writes its file and
/// each of stdin, stdout, and stderr made blocking for a child is as it was
/// before (`gro_sys::restore_stdio_nonblocking`): the one step every command
/// exits by, a program's `exit` included, which reaches it from inside its
/// member (`run::exit_now`). Eval's out-of-memory backstop is the exception:
/// it ends the process from V8's out-of-memory callback without reaching
/// this. Nothing a run or an eval made is torn down before it: their
/// runtimes were left as they were for the OS to reclaim, which costs less
/// than tearing them down.
///
/// It takes only a code and reaches no runtime. Console output is written
/// and flushed as it's printed, so nothing is buffered here today; a later
/// host module that buffers stdout or stderr must have it written before
/// the runtime is handed back and before `exit` calls the embedder's
/// step, or keep the buffer where this can reach it.
fn end(code: u8) -> ! {
    phases::finish();
    gro_sys::restore_stdio_nonblocking();
    std::process::exit(i32::from(code))
}

/// [`main`]'s work, returning the exit code.
fn main_code() -> u8 {
    // the network helper of a run, which started it as its box went up; asked for
    // by anyone else, it's a command of Gro's like any other
    if std::env::args_os().nth(1).as_deref() == Some(HELPER_ARG.as_ref())
        && let Some(asked) = net_helper::Asked::of_this_process()
    {
        return net_helper::serve(asked);
    }
    match invocation() {
        // eval's process must keep one thread until it is confined, so it
        // runs here and starts its own
        Ok(Invocation::Eval(args)) => eval::eval(args),
        // its pre-pass and its box's steps run here, before any thread
        // starts, and a fallback execs the Node gro from here
        Ok(Invocation::Verb(args)) => run::verb(&args),
        // its entry and its box's steps here, before any thread starts
        Ok(Invocation::Run(invocation)) => run::run_file(invocation),
        Ok(Invocation::Sized(task)) => run_on_sized_stack(&task),
        Err(error) => error.report(),
    }
}

/// Reads the process's arguments into an [`Invocation`], after a priced
/// build's switches, refused before anything runs when one is unknown
/// (nothing without the `prices` feature).
///
/// # Errors
///
/// Returns a usage error: an unknown switch, an argument that isn't UTF-8,
/// or one [`cli::parse`] refuses.
fn invocation() -> Result<Invocation, CliError> {
    prices::start()?;
    let args = utf8_args(std::env::args_os().skip(1))?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    cli::parse(&args)
}

/// `args` as strings, every one checked, the script's after `run`'s file
/// included.
///
/// # Errors
///
/// Returns [`CliError::NotUtf8`] naming the first that isn't UTF-8.
fn utf8_args(args: impl IntoIterator<Item = OsString>) -> Result<Vec<String>, CliError> {
    args.into_iter()
        .map(OsString::into_string)
        .collect::<Result<Vec<String>, OsString>>()
        .map_err(CliError::NotUtf8)
}

/// Runs `task`, returning the exit code and printing a failure to stderr.
fn run(task: &Task) -> u8 {
    let result = match task {
        Task::Version => stdout_line(version::version_line()).map_err(CliError::Stdout),
        Task::Help(text) => stdout_line(text.trim_end()).map_err(CliError::Stdout),
        Task::MakeSnapshot(web_scripts, dir) => make_snapshot(web_scripts, dir),
        Task::MakeEmbed(src, dir) => make_embed(src, dir),
        Task::MakeScriptCache(engine, dir) => make_script_cache(*engine, dir),
        Task::Policy => policy::list_policy(),
        Task::Trust => trust::trust_project_dirs(),
        Task::Untrust => trust::untrust_project_dirs(),
    };
    result.map_or_else(|error| error.report(), |()| 0)
}

#[cfg(test)]
mod tests {
    use gro_runtime::BINARY_NAME;

    use super::*;

    /// The exit code of `gro` with `args`, eval's run as it would be: only
    /// eval's usage errors, which return before it touches the process.
    fn code(args: &[&str]) -> u8 {
        match cli::parse(args) {
            Ok(Invocation::Eval(args)) => eval::eval(args),
            Ok(Invocation::Sized(task)) => run(&task),
            Ok(Invocation::Verb(args)) => panic!("{args:?} is a command of gro's"),
            Ok(Invocation::Run(run)) => panic!("{:?} is a run", run.file),
            Err(error) => error.report(),
        }
    }

    /// Every first argument but gro's own commands, version, help,
    /// and internal subcommands is a command of gro's, and so is none, every
    /// argument kept as written; grant flags before one of those words but
    /// `run` are refused instead.
    #[test]
    fn every_other_first_argument_is_a_command_of_gro_s() {
        let verb = |args: &[&str]| match cli::parse(args) {
            Ok(Invocation::Verb(verb)) => verb,
            _ => panic!("{args:?} is a command of gro's"),
        };
        for args in [
            &[][..],
            &["check", "--allow-read=.", "--", "x"],
            &["-v"],
            &["--unknown"],
            &["--"],
            &["--", "eval", "a.js"],
            &["--allow-env=TOKEN=hunter2", "run", "a.js"],
            &["src/a.task.ts"],
            &["Run"],
            &["-A", "run", "a.js"],
            &["-A", "--", "eval"],
            &["-A", "-v", "eval"],
        ] {
            assert_eq!(verb(args), args, "{args:?}");
        }
        for args in [
            &["run", "a.js"][..],
            &["eval", "a.js"],
            &["policy"],
            &["trust"],
            &["untrust"],
            &["--version"],
            &["--help"],
            &["help"],
            &["make-snapshot", "web", "dir"],
            &["make-embed", "src", "dir"],
            &["make-script-cache", "run", "dir"],
        ] {
            assert!(
                !matches!(cli::parse(args), Ok(Invocation::Verb(_))),
                "{args:?}"
            );
        }
    }

    /// Grant flags before a word of gro's own but `run` are refused,
    /// the first flag named up to its first `=`, escaped, before anything
    /// reads the project.
    #[test]
    fn a_grant_flag_before_a_word_of_the_binary_s_own_is_refused() {
        for (args, flag, word) in [
            (&["-A", "eval", "a.js"][..], "-A", "eval"),
            (&["-A", "--version"], "-A", "--version"),
            (&["-A", "policy"], "-A", "policy"),
            (&["-A", "trust"], "-A", "trust"),
            (&["-A", "untrust"], "-A", "untrust"),
            (&["--allow-read=.", "policy"], "--allow-read=…", "policy"),
            (&["-A", "help"], "-A", "help"),
            (&["-A", "--help"], "-A", "--help"),
            (
                &["-A", "make-snapshot", "web", "dir"],
                "-A",
                "make-snapshot",
            ),
            (&["-A", "make-embed", "src", "dir"], "-A", "make-embed"),
            (
                &["-A", "make-script-cache", "eval", "dir"],
                "-A",
                "make-script-cache",
            ),
            (
                &["--allow-read=.", "eval", "a.js"],
                "--allow-read=…",
                "eval",
            ),
            (
                &["--allow-env=TOKEN=hunter2", "--version"],
                "--allow-env=…",
                "--version",
            ),
            (&["--allow-temp", "-A", "help"], "--allow-temp", "help"),
            (
                &["--allow-\u{1b}[2J", "eval", "a.js"],
                "--allow-\\u{1b}[2J",
                "eval",
            ),
        ] {
            let error = cli::parse(args)
                .err()
                .unwrap_or_else(|| panic!("{args:?} is refused"));
            assert_eq!(
                (error.to_string(), error.exit_code()),
                (
                    format!(
                        "{flag} comes before the command, and `{BINARY_NAME} {word}` takes no \
                         grant flags"
                    ),
                    EXIT_USAGE
                ),
                "{args:?}"
            );
        }
    }

    #[test]
    fn help_exits_0() {
        assert_eq!(code(&["--help"]), 0);
        assert_eq!(code(&["--version"]), 0);
        assert_eq!(code(&["run", "--help"]), 0);
        assert_eq!(code(&["eval", "--help"]), 0);
        assert_eq!(code(&["policy", "--help"]), 0);
        assert_eq!(code(&["help", "policy"]), 0);
        assert_eq!(code(&["trust", "--help"]), 0);
        assert_eq!(code(&["untrust", "--help"]), 0);
    }

    /// Every spelling argh parses as `eval` runs on the main thread, `--`
    /// before the subcommand included, and nothing else does.
    #[test]
    fn eval_alone_runs_on_the_main_thread() {
        let on_main = |args| matches!(cli::parse(args), Ok(Invocation::Eval(_)));
        for args in [&["eval", "a.js"][..], &["eval", "--jit", "a.js"]] {
            assert!(on_main(args), "{args:?}");
        }
        for args in [
            &["run", "a.js"][..],
            &["--version"],
            &["eval"],
            &["eval", "--help"],
            &["--version", "eval", "a.js"],
            &["make-snapshot", "eval"],
            &["make-embed", "eval", "a.js"],
            &["--", "eval", "a.js"],
            &[],
        ] {
            assert!(!on_main(args), "{args:?}");
        }
    }

    #[test]
    fn usage_error_exits_2() {
        assert_eq!(code(&["--version", "--unknown"]), EXIT_USAGE);
        assert_eq!(code(&["--help", "positional"]), EXIT_USAGE);
        assert_eq!(code(&["run"]), EXIT_USAGE);
        assert_eq!(code(&["run", "--"]), EXIT_USAGE);
        assert_eq!(code(&["run", "--x", "a.js"]), EXIT_USAGE);
        assert_eq!(code(&["run", "-", "a.js"]), EXIT_USAGE);
        assert_eq!(code(&["run", "--allow-env", "a.js"]), EXIT_USAGE);
        assert_eq!(code(&["run", "--allow-env=A=1", "a.js"]), EXIT_USAGE);
        assert_eq!(code(&["--version", "run", "a.js"]), EXIT_USAGE);
        assert_eq!(code(&["make-snapshot"]), EXIT_USAGE);
        assert_eq!(code(&["make-snapshot", "web"]), EXIT_USAGE);
        assert_eq!(code(&["make-snapshot", "web", "a", "b"]), EXIT_USAGE);
        assert_eq!(code(&["make-snapshot", "web", "--help"]), EXIT_USAGE);
        assert_eq!(code(&["make-snapshot", "-x", "dir"]), EXIT_USAGE);
        assert_eq!(code(&["make-embed"]), EXIT_USAGE);
        assert_eq!(code(&["make-embed", "src"]), EXIT_USAGE);
        assert_eq!(code(&["make-embed", "src", "a", "b"]), EXIT_USAGE);
        assert_eq!(code(&["make-embed", "src", "--help"]), EXIT_USAGE);
        assert_eq!(code(&["make-embed", "-x", "dir"]), EXIT_USAGE);
        assert_eq!(code(&["eval"]), EXIT_USAGE);
        assert_eq!(code(&["eval", "a.js", "b.js"]), EXIT_USAGE);
        assert_eq!(code(&["eval", "a.js", "--driver", "d.js"]), EXIT_USAGE);
        assert_eq!(
            code(&["eval", "a.js", "--driver", "-", "--export", "x"]),
            EXIT_USAGE
        );
        assert_eq!(code(&["eval", "a.js", "--timeout", "0"]), EXIT_USAGE);
        assert_eq!(code(&["eval", "a.js", "--timeout", "-1"]), EXIT_USAGE);
        assert_eq!(code(&["eval", "a.js", "--timeout", "1s"]), EXIT_USAGE);
        assert_eq!(code(&["eval", "a.js", "--unknown"]), EXIT_USAGE);
        assert_eq!(code(&["policy", "x"]), EXIT_USAGE);
        assert_eq!(code(&["policy", "--x"]), EXIT_USAGE);
        assert_eq!(code(&["policy", "-A"]), EXIT_USAGE);
        assert_eq!(code(&["policy", "--allow-read=."]), EXIT_USAGE);
        assert_eq!(code(&["policy", "--", "x"]), EXIT_USAGE);
        assert_eq!(code(&["trust", "x"]), EXIT_USAGE);
        assert_eq!(code(&["untrust", "--x"]), EXIT_USAGE);
        // the policy file is edited, so `policy` takes no command
        assert_eq!(code(&["policy", "accept"]), EXIT_USAGE);
    }

    /// The messages the parse's usage errors print, labeled or as written.
    #[test]
    fn usage_errors_print_their_messages() {
        let message = |args| {
            let error = cli::parse(args).err().unwrap_or_else(|| panic!("{args:?}"));
            (error.to_string(), error.exit_code())
        };
        assert_eq!(
            message(&["make-snapshot"]),
            (
                format!("usage: {BINARY_NAME} make-snapshot <web-scripts> <dir>"),
                EXIT_USAGE
            )
        );
        assert_eq!(
            message(&["make-snapshot", "-x", "dir"]),
            (
                format!(
                    "usage: {BINARY_NAME} make-snapshot <web-scripts> <dir> (it takes no flags)"
                ),
                EXIT_USAGE
            )
        );
        assert_eq!(
            message(&["make-embed", "src"]),
            (
                format!("usage: {BINARY_NAME} make-embed <src> <dir>"),
                EXIT_USAGE
            )
        );
        assert_eq!(
            message(&["make-embed", "src", "--help"]),
            (
                format!("usage: {BINARY_NAME} make-embed <src> <dir> (it takes no flags)"),
                EXIT_USAGE
            )
        );
        // a driver path is refused before an export is, in either order
        for args in [
            &["eval", "a.js", "--driver", "d.js", "--export", "x"][..],
            &["eval", "a.js", "--export", "x", "--driver", "d.js"],
        ] {
            assert_eq!(
                message(args),
                (
                    "--driver takes `-`, to read the driver from stdin, not \"d.js\": a driver \
                     from a file isn't supported yet"
                        .to_owned(),
                    EXIT_USAGE
                ),
                "{args:?}"
            );
        }
        assert_eq!(
            message(&["run", "--allow-watch=.", "a.js"]),
            (
                format!(
                    "unknown option \"--allow-watch=…\" before the file: the script's arguments \
                     go after it\nRun {BINARY_NAME} run --help for more information."
                ),
                EXIT_USAGE
            )
        );
        // an argument a usage error names is cut at its first `=`, which can
        // start a value, and escaped, whether `run` or argh refused it
        for args in [
            &["run", "--allow_env=TOKEN=hunter2", "a.js"][..],
            &["run", "-A=hunter2", "a.js"],
            &["run", "-\u{1b}[2J=hunter2", "a.js"],
            &["--version", "--allow-env=TOKEN=hunter2", "run", "a.js"],
            &["--version", "--\u{1b}[2J=hunter2", "run", "a.js"],
            &["eval", "a.js", "--x=hunter2"],
            // an argument that's part of another, which argh refuses
            &["eval", "--export", "=", "a.js", "TOKEN=hunter2"],
            &["eval", "--export", "x=", "a.js", "x=\u{1b}[2Jhunter2"],
            // one whose text is what the other prints as
            &["eval", "--export", "x=…", "a.js", "x=hunter2"],
        ] {
            let (text, code) = message(args);
            assert_eq!(code, EXIT_USAGE, "{args:?}");
            assert!(!text.contains("hunter2"), "{args:?}: {text}");
            assert!(!text.contains('\u{1b}'), "{args:?}: {text}");
            assert!(text.contains("=…"), "{args:?}: {text}");
        }
        assert_eq!(
            message(&["run", "-\u{1b}[2J", "a.js"]).0,
            format!(
                "unknown option \"-\\u{{1b}}[2J\" before the file: the script's arguments go \
                 after it\nRun {BINARY_NAME} run --help for more information."
            )
        );
        assert_eq!(
            message(&["run", "--allow-env", "a.js"]),
            (
                format!(
                    "--allow-env takes the names it grants, as --allow-env=A,B\nRun \
                     {BINARY_NAME} run --help for more information."
                ),
                EXIT_USAGE
            )
        );
        assert_eq!(
            message(&["run", "--allow-temp=secret", "a.js"]),
            (
                format!(
                    "--allow-temp takes no value: it grants fresh directories under the OS's \
                     temporary directory, as --allow-temp\nRun {BINARY_NAME} run --help for \
                     more information."
                ),
                EXIT_USAGE
            )
        );
        assert_eq!(
            message(&["run"]),
            (
                format!(
                    "a file to run is required\nRun {BINARY_NAME} run --help for more information."
                ),
                EXIT_USAGE
            )
        );
        assert_eq!(
            message(&["--version", "run", "a.js"]),
            ("--version takes no subcommand".to_owned(), EXIT_USAGE)
        );
        // `policy` and `trust` take no flags or arguments, each named as
        // argh's refusals are
        for (args, shown) in [
            (
                &["policy", "--allow-env=TOKEN=hunter2"][..],
                "policy --allow-env=…",
            ),
            (&["trust", "x"], "trust x"),
            (&["policy", "-\u{1b}[2J"], "policy -\\u{1b}[2J"),
        ] {
            assert_eq!(
                message(args),
                (
                    format!(
                        "invalid arguments to {BINARY_NAME} {word}: {shown}\nRun {BINARY_NAME} \
                         {word} --help for more information.",
                        word = args[0]
                    ),
                    EXIT_USAGE
                ),
                "{args:?}"
            );
        }
    }

    /// An argument that isn't UTF-8 is refused wherever it comes, a script's
    /// after the file included, and the rest pass as they are.
    #[test]
    fn a_non_utf8_argument_is_refused() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let args = |tail: &[&[u8]]| {
            ["run", "a.js"]
                .iter()
                .map(OsString::from)
                .chain(tail.iter().map(|arg| OsStr::from_bytes(arg).to_owned()))
                .collect::<Vec<_>>()
        };
        for tail in [&[b"\xff".as_slice()][..], &[b"x", b"--", b"a\xffb"]] {
            let error = utf8_args(args(tail)).expect_err("refused");
            assert!(matches!(error, CliError::NotUtf8(_)), "{error}");
            assert_eq!(error.exit_code(), EXIT_USAGE);
        }
        // named up to its first `=`, escaped, so a value that follows isn't printed
        let error = utf8_args(args(&[b"--allow-env=TOKEN=hunter2\xff"])).expect_err("refused");
        assert_eq!(
            error.to_string(),
            "an argument is not valid UTF-8: --allow-env=…"
        );
        let error = utf8_args(args(&[b"\x1b[2J\xff"])).expect_err("refused");
        assert_eq!(
            error.to_string(),
            "an argument is not valid UTF-8: \\u{1b}[2J\u{fffd}"
        );
        assert_eq!(
            utf8_args(args(&[b"", b"--", "\u{e9}".as_bytes()])).ok(),
            Some(
                ["run", "a.js", "", "--", "\u{e9}"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
    }
}
