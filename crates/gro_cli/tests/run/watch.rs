//! `@fuzdev/gro/watch.ts` past what a differential case can hold: what the
//! kernel drops, names that aren't UTF-8, an entry replaced by another, the
//! ways the watched directory goes, its limits, how a run with a watch ends,
//! and seeded changes whose events must leave a program right about the tree.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::support::{
    DEADLINE, KillOnDrop, Scratch, fgro_command, lines, require_modes_bind, says_not_run, set_mode,
    signal, spawn, wait_bounded, wrapped_fgro_command,
};
use crate::{run_in, run_with, temp_fixtures};

/// The imports of each script here, the directory most watch, and how each
/// prints an event, an error, and what a watch's iteration gave to its end.
const PRELUDE: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { watch } from '@fuzdev/gro/watch.ts';
const dir = fs.project.dir('w');
const shown = ({ kind, path, is_directory, error }) =>
\t`${kind} ${path}${is_directory ? '/' : ''}${error ? why(error) : ''}`;
const why = ({ kind, path, cause }) =>
\t` (${kind} of ${path.replace(dir.path, '{w}')}: ${cause.message})`;
const failure = (error) =>
\tconsole.log(`${error.name} ${error.kind ?? error.message}: ${error.cause?.message ?? ''}`);
const tell = async (watcher) => {
\tconsole.log('ready');
\ttry {
\t\tfor await (const event of watcher) console.log(shown(event));
\t\tconsole.log('done');
\t} catch (error) {
\t\tfailure(error);
\t}
};
";

/// Prints each event of a recursive watch of `w`.
const TELLS: &str = "await tell(await watch.dir(dir.readonly(), { recursive: true }));\n";

/// A project whose `main.js` is [`PRELUDE`] then `body`, with the empty
/// directory `w`.
fn project(name: &str, body: &str) -> Scratch {
    let project = temp_fixtures(name, &[("main.js", &format!("{PRELUDE}{body}"))]);
    fs::create_dir(project.0.join("w")).unwrap();
    project
}

/// A run of `main.js` whose lines are read as it prints them.
struct Watching {
    child: KillOnDrop,
    lines: Receiver<String>,
    /// The watched directory, `w`.
    dir: PathBuf,
}

impl Watching {
    /// `main.js` of `project` under `command`, past its `ready`.
    fn of(project: &Scratch, mut command: Command) -> Self {
        command
            .current_dir(&project.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = KillOnDrop(command.spawn().unwrap());
        let lines = lines(child.stdout.take().unwrap());
        let watching = Self {
            child,
            lines,
            dir: project.0.join("w"),
        };
        assert_eq!(watching.line(), "ready");
        watching
    }

    fn start(project: &Scratch) -> Self {
        Self::of(project, fgro_command(&["run", "main.js"]))
    }

    /// The next line it prints.
    fn line(&self) -> String {
        let line = self.lines.recv_timeout(DEADLINE).unwrap();
        line.trim_end_matches('\n').to_owned()
    }

    /// Holds it to the lines it prints next, an `update` beside none of them
    /// left out: how many a write brings is the kernel's.
    fn tells(&self, expected: &[&str]) {
        for expected in expected {
            let line = loop {
                let line = self.line();
                if line == *expected || !line.starts_with("update ") {
                    break line;
                }
            };
            assert_eq!(line, *expected);
        }
    }

    /// Holds it to telling nothing of what was done before this, by an entry made
    /// now.
    fn told_nothing(&self, mark: &str) {
        fs::write(self.dir.join(mark), "").unwrap();
        self.tells(&[&format!("add {mark}")]);
    }

    fn write(&self, path: &str) {
        fs::write(self.dir.join(path), "x").unwrap();
    }

    fn mkdir(&self, path: &str) {
        fs::create_dir(self.dir.join(path)).unwrap();
    }

    /// How it exits.
    fn ends(mut self) -> ExitStatus {
        wait_bounded("the run", &mut self.child)
    }
}

/// An entry replaced by one of another type is the one's `delete` and the
/// other's `add`, and a directory so made is watched: a file by a directory, a
/// directory by a file and by a symlink, which is never watched through.
#[test]
fn an_entry_replaced_by_another_type_is_both() {
    let project = project("watch_replaced", TELLS);
    let outside = project.0.join("outside");
    fs::create_dir(&outside).unwrap();
    let watching = Watching::start(&project);
    let at = |path: &str| watching.dir.join(path);
    watching.write("a");
    watching.tells(&["add a"]);
    fs::remove_file(at("a")).unwrap();
    watching.mkdir("a");
    watching.write("a/b");
    watching.tells(&["delete a", "add a/", "add a/b"]);
    fs::remove_dir_all(at("a")).unwrap();
    symlink(&outside, at("a")).unwrap();
    // its entry's own `delete` came first, the directory being watched
    watching.tells(&["delete a/b", "delete a/", "add a"]);
    fs::write(outside.join("unseen"), "").unwrap();
    watching.told_nothing("mark_1");
    // at once, by a rename over it
    watching.write("file");
    watching.mkdir("empty");
    watching.tells(&["add file", "add empty/"]);
    fs::create_dir(project.0.join("other")).unwrap();
    fs::write(project.0.join("other/inside"), "").unwrap();
    fs::rename(project.0.join("other"), at("empty")).unwrap();
    watching.tells(&["delete empty/", "add empty/", "add empty/inside"]);
    fs::rename(at("file"), at("empty/inside")).unwrap();
    watching.tells(&["delete file", "update empty/inside"]);
}

/// A directory removed and another made at once at its path, which a
/// filesystem can give the same inode, is the first's `delete` and the
/// second's `add`, and it's the second that's watched from there.
#[test]
fn a_directory_made_again_at_its_path_is_watched_again() {
    let project = project("watch_again", TELLS);
    let watching = Watching::start(&project);
    watching.mkdir("d");
    watching.tells(&["add d/"]);
    for round in 0..20 {
        fs::remove_dir(watching.dir.join("d")).unwrap();
        watching.mkdir("d");
        watching.tells(&["delete d/", "add d/"]);
        let file = format!("d/{round}");
        watching.write(&file);
        watching.tells(&[&format!("add {file}")]);
        fs::remove_file(watching.dir.join(&file)).unwrap();
        watching.tells(&[&format!("delete {file}")]);
    }
}

/// One directory's events come in the order they happened, each name as it is,
/// a `\` and a line break among its characters.
#[test]
fn a_directory_s_events_come_in_order() {
    let body = "const watcher = await watch.dir(dir, { recursive: true });
console.log('ready');
const told = [];
for await (const event of watcher) {
\tif (event.kind !== 'update') told.push(shown(event));
\tif (event.path === 'z') break;
}
console.log(JSON.stringify(told));
";
    let project = project("watch_order", body);
    let watching = Watching::start(&project);
    let mut expected = Vec::new();
    for name in ["b", "a\\b", "a", "new\nline", "\u{e9}"] {
        watching.write(name);
        expected.push(format!("add {name}"));
    }
    for (from, to) in [("a", "c"), ("a\\b", "a")] {
        fs::rename(watching.dir.join(from), watching.dir.join(to)).unwrap();
        expected.extend([format!("delete {from}"), format!("add {to}")]);
    }
    fs::remove_file(watching.dir.join("b")).unwrap();
    expected.push("delete b".to_owned());
    watching.mkdir("s\\t");
    expected.push("add s\\t/".to_owned());
    watching.write("z");
    expected.push("add z".to_owned());
    let told: Vec<String> = serde_json::from_str(&watching.line()).unwrap();
    assert_eq!(told, expected);
}

/// A name that isn't UTF-8 is a `rescan` of the directory holding it, one there
/// at the start said only of a directory. A recursive watch doesn't watch one so
/// named, and its `rescan` says so.
#[test]
fn a_name_that_isn_t_utf_8_is_a_rescan() {
    let project = project("watch_unnamed", TELLS);
    let unnamed = |path: &str| {
        let mut bytes = project.0.join("w").join(path).into_os_string();
        bytes.push(OsStr::from_bytes(b"\xff"));
        PathBuf::from(bytes)
    };
    fs::create_dir(project.0.join("w/held")).unwrap();
    fs::write(unnamed("file_"), "").unwrap();
    fs::create_dir(unnamed("held/")).unwrap();
    let watching = Watching::start(&project);
    let why = |holder: &str, name: &str| {
        format!(
            "rescan {holder} (io_error of {{w}}/{holder}: it holds a directory named {name}, \
             which isn't UTF-8 and so isn't watched)"
        )
    };
    assert_eq!(watching.line(), why("held", r"\xff"));
    fs::write(unnamed("held/").join("unseen"), "").unwrap();
    watching.told_nothing("mark");
    watching.mkdir("d");
    watching.tells(&["add d/"]);
    fs::write(unnamed("d/"), "").unwrap();
    watching.tells(&["rescan d"]);
    // a directory moved in with one inside
    let other = project.0.join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join(OsStr::from_bytes(b"\xfe")), "").unwrap();
    fs::rename(&other, watching.dir.join("in")).unwrap();
    // `d`'s own, one `rescan` for each of its changes, may still be told
    let line = loop {
        let line = watching.line();
        if line != "rescan d" {
            break line;
        }
    };
    assert_eq!(line, "add in/");
    watching.tells(&["rescan in"]);
    // one made, then removed, which leaves nothing unwatched
    watching.mkdir("e");
    // watched by now, so it's told once
    watching.tells(&["add e/"]);
    fs::create_dir(unnamed("e/made_")).unwrap();
    watching.tells(&[&why("e", r"made_\xff")]);
    fs::remove_dir(unnamed("e/made_")).unwrap();
    watching.tells(&["rescan e"]);
    // a watch of one directory has none of those beneath to miss
    let flat = self::project("watch_unnamed_flat", "await tell(await watch.dir(dir));\n");
    let watching = Watching::start(&flat);
    fs::create_dir(flat.0.join("w").join(OsStr::from_bytes(b"\xff"))).unwrap();
    assert_eq!(watching.line(), "rescan ");
}

/// What the watched directory's going is, each by what happens to it: removed,
/// moved, a directory holding it moved, replaced by another directory, by a
/// rename over it or not, or by a symlink. The iteration throws `not_found`
/// once, past what it held, and the run ends.
#[test]
fn a_watched_directory_gone_ends_the_watch() {
    type Going = fn(&Path);
    let goings: [(&str, Going); 7] = [
        ("removed", |at| {
            fs::remove_dir(at.join("up/root")).unwrap();
        }),
        ("moved", |at| {
            fs::rename(at.join("up/root"), at.join("root")).unwrap();
        }),
        ("holder_moved", |at| {
            fs::rename(at.join("up"), at.join("down")).unwrap();
        }),
        ("holder_removed", |at| {
            fs::remove_dir_all(at.join("up")).unwrap();
        }),
        ("remade", |at| {
            fs::remove_dir(at.join("up/root")).unwrap();
            fs::create_dir(at.join("up/root")).unwrap();
        }),
        ("renamed_over", |at| {
            fs::create_dir(at.join("other")).unwrap();
            fs::rename(at.join("other"), at.join("up/root")).unwrap();
        }),
        ("linked", |at| {
            fs::rename(at.join("up/root"), at.join("root")).unwrap();
            symlink("../root", at.join("up/root")).unwrap();
        }),
    ];
    let body = "const watcher = await watch.dir(dir.dir('up/root'));
const iterator = watcher[Symbol.asyncIterator]();
console.log('ready');
for (;;) {
\ttry {
\t\tconst { done, value } = await iterator.next();
\t\tif (done) break;
\t\tconsole.log(shown(value));
\t} catch (error) {
\t\tfailure(error);
\t}
}
console.log('done');
";
    for (name, go) in goings {
        let project = project(&format!("watch_gone_{name}"), body);
        let at = project.0.join("w");
        fs::create_dir_all(at.join("up/root")).unwrap();
        let watching = Watching::start(&project);
        // a neighbor's going says nothing of it
        fs::create_dir(at.join("up/beside")).unwrap();
        fs::remove_dir(at.join("up/beside")).unwrap();
        fs::write(at.join("up/root/a"), "").unwrap();
        fs::remove_file(at.join("up/root/a")).unwrap();
        watching.tells(&["add a", "delete a"]);
        go(&at);
        let gone = format!(
            "FsError not_found: the watched {} is gone",
            fs::canonicalize(&project.0)
                .unwrap()
                .join("w/up/root")
                .display()
        );
        assert_eq!(watching.line(), gone, "{name}");
        assert_eq!(watching.line(), "done", "{name}");
        assert_eq!(watching.ends().code(), Some(0), "{name}");
    }
}

/// A directory that can't be read, at the start or later, is a `rescan` of it
/// while its siblings' changes are still told.
#[test]
fn a_directory_that_can_t_be_read_is_a_rescan() {
    require_modes_bind("watch_locked");
    let project = project("watch_locked", TELLS);
    let locked = project.0.join("w/locked");
    fs::create_dir(&locked).unwrap();
    set_mode(&locked, 0o000);
    let later = project.0.join("later");
    fs::create_dir(&later).unwrap();
    // one that can't be written can't be moved
    set_mode(&later, 0o300);
    let watching = Watching::start(&project);
    assert_eq!(
        watching.line(),
        "rescan locked (permission_denied of {w}/locked: Permission denied (os error 13))"
    );
    watching.told_nothing("beside");
    fs::rename(&later, watching.dir.join("later")).unwrap();
    watching.tells(&[
        "add later/",
        "rescan later (permission_denied of {w}/later: Permission denied (os error 13))",
    ]);
    watching.told_nothing("beside_too");
    for dir in [&locked, &watching.dir.join("later")] {
        set_mode(dir, 0o755);
    }
}

/// The kernel's queue overflowing, as it does for a program too busy to read
/// it, is one `rescan` of everything, and a directory made in what was lost
/// is watched after it.
#[test]
fn what_the_kernel_drops_is_one_rescan() {
    let body = "const watcher = await watch.dir(dir, { recursive: true, max_pending: 2 ** 40 });
console.log('ready');
// holds the event loop, so nothing reads the queue
while (!fs.project.exists_sync('filled'));
await tell(watcher);
";
    let project = project("watch_overflow", body);
    let watching = Watching::start(&project);
    let held: usize = fs::read_to_string("/proc/sys/fs/inotify/max_queued_events")
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // two events a round, none the same as the last, which the kernel would merge
    for _ in 0..=held / 2 {
        watching.write("a");
        fs::remove_file(watching.dir.join("a")).unwrap();
    }
    watching.mkdir("lost");
    fs::write(project.0.join("filled"), "").unwrap();
    assert_eq!(watching.line(), "ready");
    let mut rescans = 0;
    loop {
        let line = watching.line();
        if line == "rescan " {
            rescans += 1;
            break;
        }
        assert!(
            ["add a", "delete a", "update a"].contains(&&*line),
            "{line}"
        );
    }
    watching.write("lost/found");
    watching.tells(&["add lost/found"]);
    assert_eq!(rescans, 1);
}

/// What a program hasn't read stays in bounds: a file's writes are few
/// `update`s, and past `max_pending` all is one `rescan`, with what comes
/// after it told once it's read.
#[test]
fn unread_events_merge_and_overflow_to_a_rescan() {
    let body = "const dir = await fs.open_dir(fs.project.path + '/w');
await dir.write('a', '');
const next = async (iterator) => shown((await iterator.next()).value);
{
\tawait using watcher = await watch.dir(dir);
\tconst iterator = watcher[Symbol.asyncIterator]();
\tfor (let i = 0; i < 100; i++) await dir.write('a', String(i));
\tawait dir.write('b', '');
\tlet updates = 0;
\twhile ((await next(iterator)) === 'update a') updates++;
\tconsole.log(updates > 0 && updates < 5);
}
{
\tawait using watcher = await watch.dir(dir, { max_pending: 3 });
\tconst iterator = watcher[Symbol.asyncIterator]();
\tfor (let i = 0; i < 10; i++) await dir.mkdir(`d${i}`);
\tlet last;
\tlet read = 0;
\tdo {
\t\tlast = await next(iterator);
\t\tread++;
\t} while (last !== 'rescan ');
\tawait dir.mkdir('after');
\tconsole.log(read <= 2, await next(iterator));
}
";
    let prelude = PRELUDE.replace("const dir = fs.project.dir('w');\n", "");
    let project = temp_fixtures(
        "watch_unread",
        &[("main.js", &format!("{prelude}{body}")), ("w/.keep", "")],
    );
    let run = run_with(&project, &["--allow-write=w"], "main.js", &[]);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "true\ntrue add after/\n", "")
    );
}

/// Once `close()` has settled the kernel's queue is gone, so a program can
/// open and close more watches than the user may have at once, by each way a
/// watch ends.
#[test]
fn a_closed_watch_leaves_nothing() {
    let body = "const { args } = await import('@fuzdev/gro/args.ts');
for (let i = 0; i < Number(args[0]); i++) {
\tconst watcher = await watch.dir(dir, { recursive: true });
\tconst iterator = watcher[Symbol.asyncIterator]();
\tif (i % 3 === 0) await watcher.close();
\telse if (i % 3 === 1) await iterator.return();
\telse {
\t\titerator.next();
\t\tawait watcher[Symbol.asyncDispose]();
\t}
}
console.log('opened');
";
    let project = project("watch_closed", body);
    let most: usize = fs::read_to_string("/proc/sys/fs/inotify/max_user_instances")
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // a host can set it past any count of these worth opening
    let count = (most + 20).min(2000).to_string();
    let mut command = fgro_command(&["run", "main.js", &count]);
    command.current_dir(&project.0);
    let output = spawn(command, b"");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "opened\n",
        "{output:?}"
    );
    assert_eq!(output.status.code(), Some(0));
}

/// Past the kernel's limits on a user, in a namespace with limits of its own:
/// with too few watches a directory beneath is a `rescan` and the watched one
/// rejects, and with no more instances `watch.dir` rejects, each naming the
/// OS's reason.
#[test]
fn the_kernel_s_limits_are_a_rescan_or_a_rejection() {
    let body = "await tell(await watch.dir(dir, { recursive: true }).catch((error) => {
\tconsole.log('ready');
\tfailure(error);
\treturn [];
}));
";
    let project = project("watch_limits", body);
    for beneath in ["w/a", "w/b", "w/c", "w/d"] {
        fs::create_dir(project.0.join(beneath)).unwrap();
    }
    let limited = |limit: &str| {
        let mut wrapper = Command::new("unshare");
        wrapper.args([
            "-Ur",
            "sh",
            "-c",
            &format!("echo {limit} && exec \"$@\""),
            "sh",
        ]);
        wrapper
    };
    let probe = limited("0 > /proc/sys/user/max_inotify_watches")
        .arg("true")
        .output()
        .unwrap();
    if !probe.status.success() {
        says_not_run("watch_limits", "a process can't make a user namespace here");
        return;
    }
    let lines = |limit: &str| {
        // `-A`, since a box needs more namespaces than this one may make
        let command = wrapped_fgro_command(limited(limit), &["run", "-A", "main.js"]);
        let watching = Watching::of(&project, command);
        (watching.line(), watching)
    };
    let (line, _) = lines("0 > /proc/sys/user/max_inotify_instances");
    assert_eq!(
        line,
        "FsError io_error: the user's limit of inotify instances, \
         `fs.inotify.max_user_instances`, is reached"
    );
    let (line, _) = lines("0 > /proc/sys/user/max_inotify_watches");
    assert_eq!(
        line,
        "FsError io_error: the user's limit of inotify watches, \
         `fs.inotify.max_user_watches`, is reached"
    );
    // `w`, the two that hold it, and two of the four beneath
    let (line, watching) = lines("5 > /proc/sys/user/max_inotify_watches");
    let mut rescans = vec![line, watching.line()];
    rescans.sort();
    rescans.dedup();
    assert_eq!(rescans.len(), 2, "{rescans:?}");
    assert!(
        rescans.iter().all(|line| {
            line.starts_with("rescan ")
                && line.ends_with(
                    ": the user's limit of inotify watches, \
                     `fs.inotify.max_user_watches`, is reached)",
                )
        }),
        "{rescans:?}"
    );
    watching.told_nothing("mark");
}

/// A wrapper running its command in `project` in namespaces of its own, once
/// `mounts` ran there, a shell's commands. None where a process can't make them.
fn mounting(case: &str, project: &Scratch, mounts: &str) -> Option<Command> {
    let wrapper = |mounts: &str| {
        let mut wrapper = Command::new("unshare");
        wrapper.current_dir(&project.0).args([
            "-Urm",
            "sh",
            "-c",
            &format!("{mounts} && exec \"$@\""),
            "sh",
        ]);
        wrapper
    };
    let probe = wrapper("mount -t tmpfs none w").arg("true").output();
    if probe.unwrap().status.success() {
        return Some(wrapper(mounts));
    }
    says_not_run(case, "a process can't mount in a user namespace here");
    None
}

/// A filesystem unmounted from beneath is a `rescan` of where it was, and the
/// directory it covered is watched from then on.
#[test]
fn a_directory_unmounted_is_a_rescan() {
    let project = project("watch_unmounted", TELLS);
    fs::create_dir(project.0.join("w/on")).unwrap();
    let go = project.0.join("go");
    assert!(Command::new("mkfifo").arg(&go).status().unwrap().success());
    // unmounted once the fifo is written
    let mounts = "mount -t tmpfs none w/on && { { read -r _ < go; umount w/on; } & }";
    let Some(wrapper) = mounting("watch_unmounted", &project, mounts) else {
        return;
    };
    let command = wrapped_fgro_command(wrapper, &["run", "-A", "main.js"]);
    let watching = Watching::of(&project, command);
    fs::write(&go, "\n").unwrap();
    assert_eq!(watching.line(), "rescan on");
    fs::create_dir(project.0.join("w/on/after")).unwrap();
    assert_eq!(watching.line(), "add on/after/");
}

/// The watched directory mounted beneath itself is a `rescan` there, and its
/// entries keep their own paths.
#[test]
fn a_directory_mounted_beneath_itself_is_a_rescan() {
    let project = project("watch_mounted", TELLS);
    fs::create_dir(project.0.join("w/on")).unwrap();
    let Some(wrapper) = mounting("watch_mounted", &project, "mount --bind w w/on") else {
        return;
    };
    let command = wrapped_fgro_command(wrapper, &["run", "-A", "main.js"]);
    let watching = Watching::of(&project, command);
    assert_eq!(
        watching.line(),
        "rescan on (io_error of {w}/on: the watched directory is mounted here too, and watched once)"
    );
    fs::create_dir(project.0.join("w/after")).unwrap();
    assert_eq!(watching.line(), "add after/");
}

/// A directory mounted at two paths is told of under one, and is a `rescan` at the
/// other, whichever that is, that says so.
#[test]
fn a_directory_mounted_twice_is_a_rescan() {
    let project = project("watch_twice", TELLS);
    for dir in ["w/a", "w/b", "source"] {
        fs::create_dir(project.0.join(dir)).unwrap();
    }
    let mounts = "mount --bind source w/a && mount --bind source w/b";
    let Some(wrapper) = mounting("watch_twice", &project, mounts) else {
        return;
    };
    let command = wrapped_fgro_command(wrapper, &["run", "-A", "main.js"]);
    let watching = Watching::of(&project, command);
    let line = watching.line();
    let (at, other) = if line.starts_with("rescan a") {
        ("a", "b")
    } else {
        ("b", "a")
    };
    assert_eq!(
        line,
        format!(
            "rescan {at} (io_error of {{w}}/{at}: the directory here is mounted at another path \
             too, and watched there)"
        )
    );
    fs::create_dir(project.0.join("source/made")).unwrap();
    assert_eq!(watching.line(), format!("add {other}/made/"));
}

/// A directory holding the watched one, mounted beneath it too, still tells that
/// the watched one left once the path it's mounted at moved, and is a `rescan`
/// there.
#[test]
fn a_holder_mounted_beneath_still_ends_the_watch() {
    let body = "await tell(await watch.dir(dir.dir('up/root'), { recursive: true }));\n";
    let project = project("watch_holder", body);
    let on = project.0.join("w/up/root/p/on");
    fs::create_dir_all(&on).unwrap();
    let Some(wrapper) = mounting("watch_holder", &project, "mount --bind w w/up/root/p/on") else {
        return;
    };
    let command = wrapped_fgro_command(wrapper, &["run", "-A", "main.js"]);
    let watching = Watching::of(&project, command);
    let why = "a directory holding the watched one is mounted here too, and isn't watched here";
    let rescan = |at: &str| format!("rescan {at} (io_error of {{w}}/up/root/{at}: {why})");
    assert_eq!(watching.line(), rescan("p/on"));
    fs::rename(
        watching.dir.join("up/root/p"),
        watching.dir.join("up/root/q"),
    )
    .unwrap();
    watching.tells(&["delete p/", "add q/", "add q/on/", &rescan("q/on")]);
    fs::rename(watching.dir.join("up"), watching.dir.join("down")).unwrap();
    assert!(watching.line().starts_with("FsError not_found: "));
}

/// An open watch keeps the run going, read or not, and holds back no way it
/// ends: an `exit`, an error, and a signal, each with a `next()` pending.
#[test]
fn an_open_watch_keeps_the_run_until_it_ends() {
    let ends = [
        ("exit", "setTimeout(() => exit(3), 50);\n", None, Some(3)),
        (
            "throw",
            "setTimeout(() => {\n\tthrow new Error('thrown');\n}, 50);\n",
            None,
            Some(1),
        ),
        ("signal", "", Some("-TERM"), None),
    ];
    for (name, body, sent, code) in ends {
        let project = project(
            &format!("watch_held_{name}"),
            &format!(
                "import {{ exit }} from '@fuzdev/gro/exit.ts';
const watcher = await watch.dir(dir);
watcher[Symbol.asyncIterator]().next();
console.log('ready');
{body}"
            ),
        );
        let mut watching = Watching::start(&project);
        if let Some(sent) = sent {
            // it would have ended by now, had nothing held it
            std::thread::sleep(Duration::from_millis(300));
            let child: &mut Child = &mut watching.child;
            assert!(child.try_wait().unwrap().is_none());
            signal(sent, child.id());
        }
        assert_eq!(watching.ends().code(), code, "{name}");
    }
}

/// A watch ends with its signal whatever else listens to it: a listener that
/// stops the event for the rest, and a timeout's own signal. What aborted it
/// before rejects the call, and a run ends once each has.
#[test]
fn a_signal_ends_a_watch() {
    let body = "const controller = new AbortController();
controller.signal.addEventListener('abort', (event) => event.stopImmediatePropagation());
const first = await watch.dir(dir, { signal: controller.signal });
const pending = first[Symbol.asyncIterator]().next();
controller.abort();
console.log((await pending).done);
const second = await watch.dir(dir, { signal: AbortSignal.timeout(20) });
for await (const event of second);
console.log('ended');
await watch.dir(dir, { signal: AbortSignal.abort('told to') }).catch((error) => console.log(error));
// a collection, told by what nothing holds, leaves what follows the signal
const late = new AbortController();
const third = (await watch.dir(dir, { signal: late.signal }))[Symbol.asyncIterator]().next();
let collected = false;
const registry = new FinalizationRegistry(() => { collected = true; });
registry.register({}, 0);
while (!collected) {
\tnew ArrayBuffer(50_000_000);
\tawait new Promise((resolve) => setTimeout(resolve, 0));
}
late.abort();
console.log((await third).done);
// one neither read nor closed
await watch.dir(dir, { signal: AbortSignal.timeout(20) });
// an option that runs code to be read
await watch.dir(dir, { get recursive() { return true; } }).catch((error) => console.log(error.message));
";
    let project = project("watch_signal", body);
    let run = run_in(&project, "main.js");
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (
            0,
            "true\nended\ntold to\ntrue\n\
             watch options are plain data, read without running code: recursive\n",
            ""
        )
    );
}

/// A package imports the module with no entry in the policy file, and watches
/// what a handle it's passed is on, and nothing else: it can make no handle of
/// its own.
#[test]
fn a_package_watches_only_a_handle_it_s_passed() {
    let fixtures = temp_fixtures(
        "watch_package",
        &[
            (
                "main.js",
                "import { fs } from '@fuzdev/gro/fs.ts';
import { first } from 'dep';
const dir = await fs.open_dir(fs.project.path + '/w');
console.log(await first(dir.readonly(), () => dir.write('a', '')));
await first({ path: dir.path }).catch((error) => console.log(error.message));
",
            ),
            (
                "node_modules/dep/package.json",
                r#"{"name": "dep", "type": "module", "exports": "./index.js"}"#,
            ),
            (
                "node_modules/dep/index.js",
                "import { watch } from '@fuzdev/gro/watch.ts';
export const first = async (dir, act) => {
\tawait using watcher = await watch.dir(dir);
\tawait act();
\tfor await (const { path } of watcher) return path;
};
",
            ),
            ("w/.keep", ""),
        ],
    );
    let run = run_with(&fixtures, &["--allow-write=w"], "main.js", &[]);
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (
            0,
            "a\n`watch.dir`'s `dir` must be an fs directory handle\n",
            ""
        )
    );
}

/// Keeps a model of `w` from events alone, each `rescan` read again through the
/// handle, answering each file `.mark_<n>` it's told of with a line, and prints
/// the model at `.stop`, with every event that couldn't be and every `rescan`.
///
/// Told to hold, it has the event loop wait for a file `go_<n>` beside `w` before
/// each burst of events, so each is read once the whole burst is made.
const MODELS: &str = "import { args } from '@fuzdev/gro/args.ts';
const handle = dir.readonly();
const model = new Map();
const drop_beneath = (path) => {
\tfor (const at of [...model.keys()]) if (path === '' || at.startsWith(path + '/')) model.delete(at);
};
const read = async (path) => {
\tdrop_beneath(path);
\ttry {
\t\tfor await (const { name, kind } of (path ? handle.dir(path) : handle).list()) {
\t\t\tconst at = path ? `${path}/${name}` : name;
\t\t\tmodel.set(at, kind === 'directory');
\t\t\tif (kind === 'directory') await read(at);
\t\t}
\t} catch {}
};
const options = { recursive: true, max_pending: Number(args[0]) };
const watcher = await watch.dir(handle, options);
await read('');
console.log('ready');
const impossible = [];
const outside = [];
const rescans = [];
const holds = args[1] === 'holds';
let burst = 0;
const hold = () => {
\tif (holds) while (!fs.project.exists_sync(`go_${burst}`));
\tburst++;
};
hold();
for await (const event of watcher) {
\tconst { kind, path, is_directory } = event;
\tif (path.includes('.outside_')) outside.push(shown(event));
\tif (path === '.stop') break;
\tif (kind === 'rescan') {
\t\trescans.push(shown(event));
\t\tawait read(path);
\t\t// what it found may be told of still
\t\tconsole.log('rescan');
\t\tcontinue;
\t}
\tif (kind === 'add' ? model.has(path) : !model.has(path)) impossible.push(shown(event));
\tif (kind === 'update' && is_directory) impossible.push(shown(event));
\tif (kind === 'delete') {
\t\tmodel.delete(path);
\t\tdrop_beneath(path);
\t} else {
\t\t// a read can find what's gone before its directory is watched, whose `add` comes
\t\t// with one for each entry there
\t\tif (kind === 'add' && rescans.length) drop_beneath(path);
\t\tmodel.set(path, is_directory);
\t}
\tif (kind === 'add' && path.startsWith('.mark_')) {
\t\tconsole.log(path);
\t\thold();
\t}
}
console.log(JSON.stringify({ model: Object.fromEntries(model), impossible, outside, rescans }));
";

/// A generator of its own (xorshift), so a seed's changes are the same on every
/// machine.
struct Random(u64);

impl Random {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap() % count
    }
}

/// What's beneath `dir`, each path with whether it's a directory, as the model
/// holds it.
fn tree(dir: &Path) -> BTreeMap<String, bool> {
    fn walk(dir: &Path, beneath: &str, found: &mut BTreeMap<String, bool>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let path = if beneath.is_empty() {
                name
            } else {
                format!("{beneath}/{name}")
            };
            let is_directory = entry.file_type().unwrap().is_dir();
            if is_directory {
                walk(&entry.path(), &path, found);
            }
            found.insert(path, is_directory);
        }
    }
    let mut found = BTreeMap::new();
    walk(dir, "", &mut found);
    found
}

/// Exchanges two entries at once, which std can't and `mv` can only where it's new:
/// a `python3` that makes the call for each pair of paths it's written.
struct Exchanger {
    _python: KillOnDrop,
    pairs: ChildStdin,
    answers: BufReader<ChildStdout>,
}

/// `renameat2` by `RENAME_EXCHANGE`, its two paths a line each.
const EXCHANGES: &str = "import ctypes, sys
libc = ctypes.CDLL(None)
read = lambda: sys.stdin.buffer.readline().rstrip(b'\\n')
while path := read():
    print(libc.renameat2(-100, path, -100, read(), 2), flush=True)
";

impl Exchanger {
    fn new() -> Self {
        let mut child = Command::new("python3")
            .args(["-I", "-c", EXCHANGES])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            pairs: child.stdin.take().unwrap(),
            answers: BufReader::new(child.stdout.take().unwrap()),
            _python: KillOnDrop(child),
        }
    }

    /// Exchanges `a` and `b`, or does nothing when they can't be, returning whether
    /// it did.
    fn exchange(&mut self, a: &Path, b: &Path) -> bool {
        writeln!(self.pairs, "{}\n{}", a.display(), b.display()).unwrap();
        let mut line = String::new();
        let read = self.answers.read_line(&mut line).unwrap();
        assert_ne!(read, 0, "python3 ended");
        line == "0\n"
    }
}

/// What changes a tree, its changes the same for the same seed.
struct Changes {
    /// The directory watched.
    dir: PathBuf,
    /// One beside it, for what's moved out and back in.
    out: PathBuf,
    random: Random,
    exchanger: Exchanger,
    /// How many files it made outside.
    outside: usize,
    /// How many exchanges it made.
    exchanged: usize,
}

impl Changes {
    /// A change to what's beneath the watched directory, or none when what it drew
    /// can't be. Each directory outside gets a file named for that, all of them
    /// removed before it's moved back in.
    fn make(&mut self) {
        let (dir, random) = (&self.dir, &mut self.random);
        let beneath: Vec<(String, bool)> = tree(dir)
            .into_iter()
            .filter(|(path, _)| !path.starts_with('.'))
            .collect();
        let dirs: Vec<&str> = std::iter::once("")
            .chain(
                beneath
                    .iter()
                    .filter(|(path, is_directory)| *is_directory && path.matches('/').count() < 4)
                    .map(|(path, _)| path.as_str()),
            )
            .collect();
        let at = dir
            .join(dirs[random.below(dirs.len())])
            .join(["a", "b", "c", "d"][random.below(4)]);
        let out = self.out.join(["p", "q"][random.below(2)]);
        let draw = random.below(100);
        let mut any = || (!beneath.is_empty()).then(|| &beneath[random.below(beneath.len())]);
        let (one, other) = (any(), any());
        // a change to what's there already, or a move of a directory into itself,
        // does nothing
        let _ = match (draw, one, other) {
            (0..25, ..) => fs::create_dir(at),
            (25..45, ..) => fs::write(at, "x"),
            (45..50, ..) => symlink("..", at),
            (50..65, Some((path, _)), _) => fs::rename(dir.join(path), at),
            (65..75, Some((path, _)), _) => fs::rename(dir.join(path), out),
            (75..83, ..) => {
                leave_outside(&out);
                fs::rename(out, at)
            }
            (83..88, Some((path, _)), Some((other, _))) => {
                let is_made = self.exchanger.exchange(&dir.join(path), &dir.join(other));
                self.exchanged += usize::from(is_made);
                Ok(())
            }
            (_, Some((path, true)), _) => fs::remove_dir_all(dir.join(path)),
            (_, Some((path, false)), _) => fs::remove_file(dir.join(path)),
            (_, None, _) => Ok(()),
        };
        for (path, is_directory) in tree(&self.out) {
            if is_directory {
                self.outside += 1;
                let name = format!(".outside_{}", self.outside);
                fs::write(self.out.join(path).join(name), "").unwrap();
            }
        }
    }
}

/// Removes what was made beneath `dir`, or at it, while it was outside.
fn leave_outside(dir: &Path) {
    if !dir.is_dir() || dir.is_symlink() {
        return;
    }
    for (path, _) in tree(dir) {
        if path.contains(".outside_") {
            fs::remove_file(dir.join(path)).unwrap();
        }
    }
}

/// Seeded changes beside a program that models the tree from its events alone
/// leave its model the tree, moves out of it and back and exchanges among them:
/// each burst of them raced, or read once it's whole, and the next begun only once
/// the program told of the last one's mark, so the walk goes at its pace. No event
/// is one that couldn't be, but after a `rescan`, whose reading sees what's told
/// of after it, and none names what was made while its directory was outside. Only
/// what overflows `max_pending` is a `rescan`.
#[test]
fn a_model_kept_from_events_is_the_tree() {
    let raced = (1..=6).map(|seed| (seed, 4096, false));
    // the last of these each move a watched directory out of one and into another
    // while what's made in it waits to be read
    let held = (7..=14)
        .chain([147, 168, 172, 233])
        .map(|seed| (seed, 4096, true));
    // few enough that bursts overflow
    let overflowing = (19..=21).map(|seed| (seed, 3, false));
    let project = project("watch_models", MODELS);
    let (dir, out) = (project.0.join("w"), project.0.join("out"));
    let mut exchanged = 0;
    for (seed, max_pending, holds) in raced.chain(held).chain(overflowing) {
        for dir in [&dir, &out] {
            let _ = fs::remove_dir_all(dir);
            fs::create_dir(dir).unwrap();
        }
        let mut changes = Changes {
            dir: dir.clone(),
            out: out.clone(),
            random: Random(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed)),
            exchanger: Exchanger::new(),
            outside: 0,
            exchanged: 0,
        };
        for _ in 0..30 {
            changes.make();
        }
        // what it holds at the start isn't from outside
        leave_outside(&dir);
        let go = |burst: usize| project.0.join(format!("go_{burst}"));
        let max = max_pending.to_string();
        let holding = if holds { "holds" } else { "races" };
        let watching = Watching::of(&project, fgro_command(&["run", "main.js", &max, holding]));
        let mut rescanned = false;
        for burst in 0..25 {
            let most = if holds { 12 } else { 40 };
            for _ in 0..=changes.random.below(most) {
                changes.make();
            }
            let mark = format!(".mark_{burst}");
            fs::write(dir.join(&mark), "").unwrap();
            fs::write(go(burst), "").unwrap();
            loop {
                let line = watching.line();
                // one whose event was dropped is for the `rescan` that took its place
                rescanned |= line == "rescan";
                if line == "rescan" || line == mark {
                    break;
                }
                assert!(rescanned, "seed {seed}: {line}");
            }
        }
        // told of after a `rescan`, since none is dropped once one is read
        let stop = dir.join(".stop");
        fs::write(&stop, "").unwrap();
        fs::write(go(25), "").unwrap();
        let printed = loop {
            let line = watching.line();
            if line.starts_with('{') {
                break line;
            }
            if line == "rescan" {
                rescanned = true;
                let _ = fs::remove_file(&stop);
                fs::write(&stop, "").unwrap();
            }
        };
        let _ = fs::remove_file(&stop);
        let printed: serde_json::Value = serde_json::from_str(&printed).unwrap();
        let mut model: BTreeMap<String, bool> =
            serde_json::from_value(printed["model"].clone()).unwrap();
        model.remove(".stop");
        assert_eq!(model, tree(&dir), "seed {seed}");
        assert_eq!(printed["outside"], serde_json::json!([]), "seed {seed}");
        if !rescanned {
            assert_eq!(printed["impossible"], serde_json::json!([]), "seed {seed}");
        }
        // the one cause here, which is of it all and leaves nothing unwatched
        let rescans = printed["rescans"].as_array().unwrap();
        assert_eq!(
            !rescans.is_empty(),
            max_pending == 3,
            "seed {seed}: {rescans:?}"
        );
        assert!(
            rescans.iter().all(|rescan| rescan == "rescan "),
            "seed {seed}: {rescans:?}"
        );
        assert_eq!(watching.ends().code(), Some(0), "seed {seed}");
        for burst in 0..=25 {
            fs::remove_file(go(burst)).unwrap();
        }
        exchanged += changes.exchanged;
    }
    // a filesystem that makes none would leave them unchecked
    assert!(exchanged > 0);
}
