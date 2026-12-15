//! `fs`'s handles and the run's roots: every way out of a handle and out
//! of the roots refused, a forged or borrowed handle refused, the roots
//! the flags name, checked, opened, and nested, and a run in no box.

use std::path::{Path, PathBuf};

use gro_runtime::BINARY_NAME;
use serde_json::Value;

use crate::support::{Scratch, fgro_command, spawn, take_build_fallback, without_unboxed_note};
use crate::{HINT_GO, HINT_LINK, HINT_OPEN_DIR, HINT_READ, HINT_TOP_LEVEL, HINT_WRITE};

/// The script [`fs_refuses_every_escape_and_forgery`] runs: each call's
/// outcome, as a JSON line, the project's path as `{project}`.
const FS_ESCAPES: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { create_hasher } from '@fuzdev/gro/blake3.ts';
const project = fs.project.path;
const outside = process_outside();
function process_outside() {
\treturn project.replace(/[^/]+$/, 'fs_outside_of_it');
}
const show = (value) => {
\tif (value === null || typeof value !== 'object') return typeof value === 'string' ? value.replace(project, '{project}') : value;
\tif (typeof value.path === 'string') return { handle: value.path.replace(project, '{project}') };
\treturn { kind: value.kind };
};
const how = async (call) => {
\tlet value;
\ttry {
\t\tvalue = call();
\t} catch (error) {
\t\treturn ['threw', error.constructor.name, error.kind ?? null];
\t}
\tif (!(value instanceof Promise)) return ['returned', show(value)];
\ttry {
\t\treturn ['fulfilled', show(await value)];
\t} catch (error) {
\t\treturn ['rejected', error.constructor.name, error.kind ?? null];
\t}
};
const dir = fs.project;
const read_prototype = Object.getPrototypeOf(Object.getPrototypeOf(dir));
const calls = {
\tdot_dot: () => dir.stat('../fs_outside_of_it/f.txt'),
\tdot_dot_back_in: () => dir.stat(`../${project.split('/').pop()}/package.json`),
\tabsolute: () => dir.stat('/etc/hostname'),
\tabsolute_link: () => dir.stat('to_outside/f.txt'),
\trelative_link: () => dir.stat('climbing'),
\tproc_link: () => dir.stat('to_proc'),
\tproc_dir_link: () => dir.stat('to_proc_dir/status'),
\tlink_dir: () => dir.dir('to_outside'),
\tlink_dir_sync: () => dir.stat_sync('to_outside', { follow: false }),
\tfifo: () => dir.stat('fifo'),
\tfifo_exists: () => dir.exists_sync('fifo'),
\tfifo_dir: () => dir.dir('fifo'),
\tclone: () => read_prototype.stat.call(structuredClone(dir), 'package.json'),
\tlook_alike: () => read_prototype.stat.call(Object.create(Object.getPrototypeOf(dir)), 'package.json'),
\twrong_kind: () => read_prototype.stat.call(create_hasher(), 'package.json'),
\tread_only_writes: () => Object.getPrototypeOf(dir).write.call(dir.readonly(), 'x', 'y'),
\topen_outside: () => fs.open_dir(outside),
\topen_missing_outside: () => fs.open_dir(`${outside}/missing`),
\topen_dot_dot: () => fs.open_dir(`${project}/../fs_outside_of_it`),
\topen_link_out: () => fs.open_dir(`${project}/to_outside`),
\treal_path_link_out: () => fs.real_path(`${project}/to_outside/f.txt`),
\twrite: () => dir.write('new.txt', 'data'),
};
const ended = {};
for (const [label, call] of Object.entries(calls)) ended[label] = await how(call);
Object.prototype.then = (resolve) => resolve('hijacked');
ended.polluted_then = [
\tawait dir.stat('package.json').then((info) => info.kind),
\tawait fs.open_dir(project).then((opened) => opened.path === project),
\tawait dir.exists('package.json').then((found) => found),
];
delete Object.prototype.then;
console.log(JSON.stringify(ended));
";

/// `fs` on a project with symlinks out of it, absolute and climbing, one
/// into `/proc`, a FIFO, and a directory beside it: every escape from a
/// handle is `outside_root` and every reach past the project's root
/// `not_granted`, recorded and failing the run, listed in order, a
/// symlink out of the root among them, needing the link kept within its
/// root or its target opened, the hints naming each flag and no path, a
/// write through `fs.project` the directory to open after its
/// grant, never the project's; a FIFO is stat'd as `other` without
/// waiting for a writer, and isn't a directory; a cloned, look-alike,
/// other row's, or read-only handle is refused before anything is read;
/// and a polluted `Object.prototype.then` is adopted by no record or handle
/// a member settles with.
#[test]
fn fs_refuses_every_escape_and_forgery() {
    let project = Scratch::new(
        "fs_escapes",
        &[
            // named, so it's no type marker and the project's root is here
            (
                "package.json",
                "{\"name\": \"fs_escapes\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_ESCAPES),
        ],
    );
    let outside = project.0.with_file_name("fs_outside_of_it");
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("f.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(&outside, project.0.join("to_outside")).unwrap();
    std::os::unix::fs::symlink("../fs_outside_of_it/f.txt", project.0.join("climbing")).unwrap();
    std::os::unix::fs::symlink("/proc/self/status", project.0.join("to_proc")).unwrap();
    std::os::unix::fs::symlink("/proc/self", project.0.join("to_proc_dir")).unwrap();
    let fifo = std::process::Command::new("mkfifo")
        .arg(project.0.join("fifo"))
        .status()
        .unwrap();
    assert!(fifo.success());
    let mut command = fgro_command(&["run", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    let _ = std::fs::remove_dir_all(&outside);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
    let root = project.0.display().to_string();
    let out = outside.display().to_string();
    assert_eq!(
        stderr,
        format!(
            "error: fs refused a read: not_granted: {out}\n\
             error: fs refused a read: not_granted: {out}/missing\n\
             error: fs refused a read: not_granted: {root}/../fs_outside_of_it\n\
             error: fs refused a symlink leaving its root: not_granted: {root}/to_outside\n\
             error: fs refused a symlink leaving its root: not_granted: {root}/to_outside/f.txt\n\
             error: fs refused a write: not_granted: {root}/new.txt\n\
             error: a refusal fails the run, whether or not the program caught it\n\
             {HINT_READ}\n\
             {HINT_LINK}\n\
             {HINT_TOP_LEVEL}\n\
             {HINT_GO}\n"
        ),
        "{stdout}"
    );
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    let ended: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "dot_dot": ["rejected", "FsError", "outside_root"],
            "dot_dot_back_in": ["rejected", "FsError", "outside_root"],
            "absolute": ["rejected", "FsError", "outside_root"],
            "absolute_link": ["rejected", "FsError", "outside_root"],
            "relative_link": ["rejected", "FsError", "outside_root"],
            "proc_link": ["rejected", "FsError", "outside_root"],
            "proc_dir_link": ["rejected", "FsError", "outside_root"],
            "link_dir": ["threw", "FsError", "outside_root"],
            "link_dir_sync": ["returned", {"kind": "symlink"}],
            "fifo": ["fulfilled", {"kind": "other"}],
            "fifo_exists": ["returned", true],
            "fifo_dir": ["threw", "FsError", "not_a_directory"],
            "clone": ["rejected", "TypeError", null],
            "look_alike": ["rejected", "TypeError", null],
            "wrong_kind": ["rejected", "TypeError", null],
            "read_only_writes": ["rejected", "TypeError", null],
            "open_outside": ["rejected", "FsError", "not_granted"],
            "open_missing_outside": ["rejected", "FsError", "not_granted"],
            "open_dot_dot": ["rejected", "FsError", "not_granted"],
            "open_link_out": ["rejected", "FsError", "not_granted"],
            "real_path_link_out": ["rejected", "FsError", "not_granted"],
            "write": ["rejected", "FsError", "not_granted"],
            "polluted_then": ["file", true, true],
        })
    );
}

/// `fs.project` is the entry's project root, never the working directory:
/// a run started in a subdirectory of the project, of an entry above it,
/// reads from the project's root, and the working directory is a string
/// with no authority.
#[test]
fn fs_project_is_the_entry_s_root_not_the_working_directory() {
    let project = Scratch::new(
        "fs_project",
        &[
            (
                "package.json",
                "{\"name\": \"fs_project\", \"type\": \"module\"}\n",
            ),
            (
                "main.js",
                "import { fs } from '@fuzdev/gro/fs.ts';\n\
                 import { cwd } from '@fuzdev/gro/cwd.ts';\n\
                 console.log(JSON.stringify([fs.project.path, cwd(), await fs.project.exists('main.js')]));\n",
            ),
            ("sub/inner.txt", ""),
        ],
    );
    let mut command = fgro_command(&["run", "../main.js"]);
    command.env_clear().current_dir(project.0.join("sub"));
    let output = spawn(command, b"");
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        printed,
        serde_json::json!([project.0.display().to_string(), project.path("sub"), true])
    );
}

/// The script [`fs_roots_by_flag_scope_their_handles`] runs: each reach
/// through the roots the flags grant, as a JSON line, given the read root's
/// real path, the write root's, and the read root's path through a symlink.
const FS_ROOTS: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const [r, w, l] = args;
const p = fs.project.path;
const how = async (call) => {
\ttry {
\t\treturn ['ok', (await call()) ?? null];
\t} catch (error) {
\t\treturn [error.constructor.name, error.kind ?? error.message];
\t}
};
const first = async (listing) => (await listing.next()).value?.name ?? null;
const ended = {
\tread_by_alias: await how(async () => (await fs.open_dir(l)).read_text('f.txt')),
\talias_is_real: await how(async () => (await fs.open_dir(`${l}/`)).path === r),
\treal_path_by_alias: await how(async () => (await fs.real_path(`${l}/f.txt`)) === `${r}/f.txt`),
\tread_by_real: await how(async () => (await fs.open_dir(r)).dir('sub').read_text('g.txt')),
\tread_root_writes: await how(async () => (await fs.open_dir(r)).write('x.txt', 'x')),
\tread_root_opens_write: await how(async () => (await fs.open_dir(r)).open_write('x.txt')),
\twrite_only_reads: await how(async () => (await fs.open_dir(w)).read_text('f.txt')),
\twrite_only_stats: await how(async () => (await fs.open_dir(w)).stat('f.txt')),
\twrite_only_lists: await how(async () => first((await fs.open_dir(w)).list())),
\twrite_only_syncs: await how(async () => (await fs.open_dir(w)).sync()),
\twrite_only_opens_read: await how(async () => (await fs.open_dir(w)).open_read('f.txt')),
\twrite_only_opens_write: await how(async () => (await (await fs.open_dir(w)).open_write('y.txt')).close()),
\twrite_only_writes: await how(async () => (await fs.open_dir(w)).write('x.txt', 'x')),
\twrite_only_sub_writes: await how(async () => (await fs.open_dir(w)).dir('sub').mkdir('x')),
\twrite_only_sub_reads: await how(async () => (await fs.open_dir(w)).dir('sub').exists('g.txt')),
\twrite_only_readonly: await how(async () => (await fs.open_dir(w)).readonly().exists('f.txt')),
\twrite_only_real_path: await how(() => fs.real_path(`${w}/f.txt`)),
\tinner_write_reads: await how(async () => (await fs.open_dir(`${p}/out`)).read_text('f.txt')),
\tinner_write_writes: await how(async () => (await fs.open_dir(`${p}/out`)).remove('f.txt')),
\tinner_write_syncs: await how(async () => (await fs.open_dir(`${p}/out`)).sync()),
\tinner_write_climbs: await how(async () => (await fs.open_dir(`${p}/out/up/sub`)).path === `${p}/sub`),
\tproject_dir_writes: await how(() => fs.project.dir('out').write('x.txt', 'x')),
\tproject_writes: await how(() => fs.project.write('x.txt', 'x')),
\tproject_opens_write: await how(() => fs.project.open_write('x.txt')),
\treadonly_opens_no_write: await how(async () => typeof fs.project.readonly().open_write),
\tleaves_its_root: await how(() => fs.open_dir(`${r}/abs`)),
\tabsolute_link_in_project: await how(() => fs.open_dir(`${p}/to_r`)),
};
console.log(JSON.stringify(ended));
";

/// The roots `--allow-read=` and `--allow-write=` grant, beside the
/// project's: a read root by a path through a symlink, which matches by
/// that path and its real one alike, the handle named by its real path; a
/// root only written, whose handles write and narrow, each write landing
/// where it names, but read nothing, `fs.real_path` included, nor sync
/// their directory, which the kernel does through a read; a relative
/// write root inside the project, read as the project is, and reaching
/// the project through a symlink out of it; and
/// `fs.project`, whose handles never write, whatever root inside it is
/// written. The flag through a symlink is noted with its real path as the
/// run starts. Every refusal is listed with the kind of grant it needed
/// and fails the run, and the hints name each flag a refusal needed,
/// for a write a root already grants a handle to open instead, and for a
/// symlink out of its root the link kept within it or its target opened,
/// never a path.
#[test]
fn fs_roots_by_flag_scope_their_handles() {
    let project = Scratch::new(
        "fs_roots",
        &[
            (
                "package.json",
                "{\"name\": \"fs_roots\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_ROOTS),
            ("out/f.txt", "inner"),
            ("sub/g.txt", ""),
        ],
    );
    let sibling = |name: &str| {
        let dir = project.0.with_file_name(format!(
            "{}_{name}",
            project.0.file_name().unwrap().to_str().unwrap()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&dir);
        dir
    };
    let (r, w, l) = (sibling("r"), sibling("w"), sibling("l"));
    std::fs::create_dir_all(r.join("sub")).unwrap();
    std::fs::write(r.join("f.txt"), "read").unwrap();
    std::fs::write(r.join("sub/g.txt"), "deeper").unwrap();
    std::os::unix::fs::symlink("/etc", r.join("abs")).unwrap();
    std::fs::create_dir_all(w.join("sub")).unwrap();
    std::fs::write(w.join("f.txt"), "written").unwrap();
    std::os::unix::fs::symlink(&r, &l).unwrap();
    std::os::unix::fs::symlink(&r, project.0.join("to_r")).unwrap();
    std::os::unix::fs::symlink("..", project.0.join("out/up")).unwrap();
    let text = |path: &Path| path.display().to_string();
    let (r, w, l, p) = (text(&r), text(&w), text(&l), text(&project.0));
    let mut command = fgro_command(&[
        "run",
        &format!("--allow-read={l}"),
        &format!("--allow-write={w},out"),
        "main.js",
        &r,
        &w,
        &l,
    ]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
    let written = (
        std::fs::read_to_string(Path::new(&w).join("x.txt")).ok(),
        Path::new(&w).join("y.txt").is_file(),
        Path::new(&w).join("sub/x").is_dir(),
        project.0.join("out/f.txt").exists(),
    );
    for dir in [&r, &w] {
        let _ = std::fs::remove_dir_all(dir);
    }
    let _ = std::fs::remove_file(&l);
    assert_eq!(written, (Some("x".to_owned()), true, true, false));
    let ended: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stderr}"));
    assert_eq!(
        ended,
        serde_json::json!({
            "read_by_alias": ["ok", "read"],
            "alias_is_real": ["ok", true],
            "real_path_by_alias": ["ok", true],
            "read_by_real": ["ok", "deeper"],
            "read_root_writes": ["FsError", "not_granted"],
            "read_root_opens_write": ["FsError", "not_granted"],
            "write_only_reads": ["FsError", "not_granted"],
            "write_only_stats": ["FsError", "not_granted"],
            "write_only_lists": ["FsError", "not_granted"],
            "write_only_syncs": ["FsError", "not_granted"],
            "write_only_opens_read": ["FsError", "not_granted"],
            "write_only_opens_write": ["ok", null],
            "write_only_writes": ["ok", null],
            "write_only_sub_writes": ["ok", null],
            "write_only_sub_reads": ["FsError", "not_granted"],
            "write_only_readonly": ["FsError", "not_granted"],
            "write_only_real_path": ["FsError", "not_granted"],
            "inner_write_reads": ["ok", "inner"],
            "inner_write_writes": ["ok", null],
            "inner_write_syncs": ["ok", null],
            "inner_write_climbs": ["ok", true],
            "project_dir_writes": ["FsError", "not_granted"],
            "project_writes": ["FsError", "not_granted"],
            "project_opens_write": ["FsError", "not_granted"],
            "readonly_opens_no_write": ["ok", "undefined"],
            "leaves_its_root": ["FsError", "not_granted"],
            "absolute_link_in_project": ["FsError", "not_granted"],
        })
    );
    // a write under another root's directory hints the flag, and one of a
    // new top-level entry, in the box, the box's rule
    let writes = if cfg!(feature = "snapshot") {
        format!("{HINT_WRITE}\n{HINT_TOP_LEVEL}\n")
    } else {
        format!("{HINT_WRITE}\n")
    };
    assert_eq!(
        stderr,
        format!(
            "note: --allow-read={l} grants {r}\n\
             error: fs refused a write: not_granted: {r}/x.txt\n\
             error: fs refused a read: not_granted: {w}/f.txt\n\
             error: fs refused a read: not_granted: {w}\n\
             error: fs refused a read: not_granted: {w}/sub/g.txt\n\
             error: fs refused what the run grants: not_granted: {p}/out/x.txt\n\
             error: fs refused a write: not_granted: {p}/x.txt\n\
             error: fs refused a symlink leaving its root: not_granted: {r}/abs\n\
             error: fs refused a symlink leaving its root: not_granted: {p}/to_r\n\
             error: a refusal fails the run, whether or not the program caught it\n\
             {HINT_READ}\n\
             {HINT_LINK}\n\
             {writes}\
             {HINT_OPEN_DIR}\n\
             {HINT_GO}\n"
        )
    );
    assert_eq!(output.status.code(), Some(1));
}

/// A directory the flags list is resolved against the working directory
/// and must be one when the run starts, under `-A` too: a missing one, a
/// file, and a path through a file are usage errors naming it, escaped,
/// before anything runs.
#[test]
fn fs_flag_directories_are_checked_as_the_run_starts() {
    let project = Scratch::new(
        "fs_flag_dirs",
        &[
            (
                "package.json",
                "{\"name\": \"fs_flag_dirs\", \"type\": \"module\"}\n",
            ),
            ("main.js", "console.log('ran');\n"),
            ("file.txt", ""),
            ("dir/x.txt", ""),
        ],
    );
    let p = project.0.display().to_string();
    let help = format!("Run {BINARY_NAME} run --help for more information.");
    for (args, message) in [
        (
            &["--allow-read=missing"][..],
            format!("a --allow-read directory doesn't exist: {p}/missing"),
        ),
        (
            &["--allow-write=dir,file.txt"],
            format!("a --allow-write directory isn't a directory: {p}/file.txt"),
        ),
        (
            &["--allow-read=file.txt/x"],
            format!("a --allow-read directory isn't a directory: {p}/file.txt/x"),
        ),
        (
            &["-A", "--allow-write=/nonexistent\u{1b}[2J"],
            "a --allow-write directory doesn't exist: /nonexistent\\u{1b}[2J".to_owned(),
        ),
        (
            &["--allow-read=dir", "--allow-write=gone"],
            format!("a --allow-write directory doesn't exist: {p}/gone"),
        ),
        (
            &["--allow-run-in=dir,file.txt"],
            format!("a --allow-run-in directory isn't a directory: {p}/file.txt"),
        ),
        (
            &["-A", "--allow-run-in=missing"],
            format!("a --allow-run-in directory doesn't exist: {p}/missing"),
        ),
    ] {
        let args = [&["run"][..], args, &["main.js"]].concat();
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        assert_eq!(
            String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
            format!("error: {message}\n{help}\n"),
            "{args:?}"
        );
        assert_eq!(output.stdout, b"", "{args:?}");
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
    for args in [
        &["--allow-read=dir,.,/"][..],
        &["-A", "--allow-write=dir"],
        &["--allow-run-in=dir"],
    ] {
        let args = [&["run"][..], args, &["main.js"]].concat();
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        assert_eq!(output.stdout, b"ran\n", "{args:?}");
        assert_eq!(output.status.code(), Some(0), "{args:?}");
    }
}

/// Gives a directory its search permission back when dropped, a panic's
/// unwinding included, so `Scratch`'s drop can remove it; it never panics,
/// since a panic while unwinding aborts.
struct Unlock(PathBuf);

impl Drop for Unlock {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// A directory a flag lists that can't be looked at, beneath a directory
/// with no search permission, is a usage error naming it with the OS's
/// reason, under `-A` too, before anything runs.
#[test]
fn a_flag_directory_that_cant_be_looked_at_is_a_usage_error() {
    let project = Scratch::new(
        "fs_flag_unreadable",
        &[
            (
                "package.json",
                "{\"name\": \"fs_flag_unreadable\", \"type\": \"module\"}\n",
            ),
            ("main.js", "console.log('ran');\n"),
            ("locked/inner/x.txt", ""),
        ],
    );
    let p = project.0.display().to_string();
    project.set_mode("locked", 0o000);
    let unlock = Unlock(project.0.join("locked"));
    // a user the mode doesn't bind, root, looks anyway
    let looked = std::fs::metadata(project.0.join("locked/inner")).is_ok();
    let outputs = (!looked).then(|| {
        [
            &["--allow-read=locked/inner"][..],
            &["-A", "--allow-write=locked/inner"],
        ]
        .map(|args| {
            let args = [&["run"][..], args, &["main.js"]].concat();
            let mut command = fgro_command(&args);
            command.env_clear().current_dir(&project.0);
            (args.join(" "), spawn(command, b""))
        })
    });
    // restored before any assertion, so the directory is removed on drop
    drop(unlock);
    let Some(outputs) = outputs else {
        eprintln!(
            "skipped: {p}/locked/inner is looked at with its parent's mode 0o000 (running as root?)"
        );
        return;
    };
    let help = format!("Run {BINARY_NAME} run --help for more information.");
    for ((args, output), flag) in outputs.into_iter().zip(["--allow-read", "--allow-write"]) {
        assert_eq!(
            String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
            format!(
                "error: a {flag} directory can't be looked at: {p}/locked/inner \
                 (Permission denied (os error 13))\n{help}\n"
            ),
            "{args}"
        );
        assert_eq!(output.stdout, b"", "{args}");
        assert_eq!(output.status.code(), Some(2), "{args}");
    }
}

/// A directory a flag lists whose real path isn't its text, resolved
/// against the working directory with its `.` and `..` by their text, is
/// noted with its real path as the run starts, before the program runs:
/// through a symlink, and by a `..` after one; never for one real already,
/// however it's spelled, and never under `-A`, whose directories grant
/// nothing more.
#[test]
fn a_flag_directory_through_a_symlink_is_noted_as_the_run_starts() {
    let project = Scratch::new(
        "fs_flag_notes",
        &[
            (
                "package.json",
                "{\"name\": \"fs_flag_notes\", \"type\": \"module\"}\n",
            ),
            ("main.js", "console.error('ran');\n"),
            ("data/f.txt", ""),
            ("sub/inner/f.txt", ""),
        ],
    );
    std::os::unix::fs::symlink("data", project.0.join("ln")).unwrap();
    std::os::unix::fs::symlink("sub/inner", project.0.join("deep_ln")).unwrap();
    let real = project.0.canonicalize().unwrap();
    let real = real.display();
    let run = |args: &[&str]| {
        let mut command = fgro_command(&[&["run"][..], args, &["main.js"]].concat());
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap()
    };
    assert_eq!(
        run(&[
            &format!("--allow-read=data,./data/,sub/../data,{real}/data,ln,deep_ln/.."),
            "--allow-write=ln,sub",
        ]),
        format!(
            "note: --allow-read=deep_ln/.. grants {real}/sub\n\
             note: --allow-read=ln grants {real}/data\n\
             note: --allow-write=ln grants {real}/data\n\
             ran\n"
        )
    );
    assert_eq!(
        run(&["-A", "--allow-read=ln", "--allow-write=deep_ln"]),
        "ran\n"
    );
}

/// The script [`fs_flag_roots_open_at_the_first_import`] runs: once the
/// test has changed the granted directories, the first import of `fs` and
/// a reach through each, as a JSON line.
const FS_LATE_ROOTS: &str = "import { args } from '@fuzdev/gro/args.ts';
const [r, w, u, l] = args;
console.log('ready');
for (let waited = 0; ; waited++) {
\tif (waited > 3000) throw Error('the test never changed the roots');
\ttry {
\t\tawait import('./go.js');
\t\tbreak;
\t} catch {}
\tawait new Promise((resolve) => setTimeout(resolve, 10));
}
const { fs } = await import('@fuzdev/gro/fs.ts');
const how = async (call) => {
\ttry {
\t\treturn ['ok', (await call()) ?? null];
\t} catch (error) {
\t\treturn [error.constructor.name, error.kind ?? error.message, error.cause?.message ?? null];
\t}
};
console.log(JSON.stringify({
\treplaced: await how(async () => (await fs.open_dir(r)).read_text('f.txt')),
\tgone: await how(() => fs.open_dir(w)),
\tunchanged: await how(async () => (await fs.open_dir(u)).read_text('f.txt')),
\trepointed: await how(async () => (await fs.open_dir(l)).path),
}));
";

/// A granted directory is checked as the run starts and opened when the
/// run first imports `fs`, held to the directory it named at the start:
/// one replaced between, like one gone by then, fails every reach through
/// it with `io_error`, its cause saying which, which doesn't fail the run,
/// and one left alone is read. A written symlink pointed since at a
/// directory granted only read still names the directory it named, never
/// joining that root, which would read and write it.
#[test]
fn fs_flag_roots_open_at_the_first_import() {
    use std::io::BufRead as _;
    let project = Scratch::new(
        "fs_late_roots",
        &[
            (
                "package.json",
                "{\"name\": \"fs_late_roots\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_LATE_ROOTS),
            ("r/f.txt", "before"),
            ("w/f.txt", ""),
            ("u/f.txt", "kept"),
            ("v/f.txt", "v"),
        ],
    );
    let l = project.0.join("l");
    std::os::unix::fs::symlink("v", &l).unwrap();
    let (r, w, u) = (
        project.0.join("r"),
        project.0.join("w"),
        project.0.join("u"),
    );
    let text = |path: &Path| path.display().to_string();
    let mut command = fgro_command(&[
        "run",
        &format!("--allow-read={},{}", text(&r), text(&u)),
        &format!("--allow-write={},{}", text(&w), text(&l)),
        "main.js",
        &text(&r),
        &text(&w),
        &text(&u),
        &text(&l),
    ]);
    command
        .env_clear()
        .current_dir(&project.0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    take_build_fallback(&mut command);
    let mut child = command.spawn().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    std::fs::rename(&r, project.0.join("r_before")).unwrap();
    std::fs::create_dir(&r).unwrap();
    std::fs::write(r.join("f.txt"), "after").unwrap();
    std::fs::remove_dir_all(&w).unwrap();
    std::fs::remove_file(&l).unwrap();
    std::os::unix::fs::symlink("u", &l).unwrap();
    std::fs::write(project.0.join("go.js"), "").unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        format!(
            "note: --allow-write={} grants {}\n",
            text(&l),
            text(&project.0.join("v"))
        ),
        "{line}"
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "replaced": [
                "FsError",
                "io_error",
                format!("the directory granted as {} was replaced since the run started", text(&r)),
            ],
            "gone": [
                "FsError",
                "io_error",
                format!("the directory granted as {} is gone, or no longer a directory", text(&w)),
            ],
            "unchanged": ["ok", "kept"],
            "repointed": ["ok", text(&project.0.join("v"))],
        })
    );
}

/// The script [`fs_a_flag_root_nests_as_the_run_started`] runs: once the
/// test has moved the written directory beneath the read one, the first
/// import of `fs` and a handle on the written one, then, once the test has
/// moved it back out, a read through that handle, as a JSON line.
const FS_MOVED_IN: &str = "import { args } from '@fuzdev/gro/args.ts';
const [wl] = args;
const wait = async (name) => {
\tfor (let waited = 0; ; waited++) {
\t\tif (waited > 3000) throw Error('the test never made ' + name);
\t\ttry {
\t\t\tawait import(name);
\t\t\treturn;
\t\t} catch {}
\t\tawait new Promise((resolve) => setTimeout(resolve, 10));
\t}
};
const how = async (call) => {
\ttry {
\t\treturn ['ok', (await call()) ?? null];
\t} catch (error) {
\t\treturn [error.constructor.name, error.kind ?? error.message, error.cause?.message ?? null];
\t}
};
console.log('ready');
await wait('./moved_in.js');
const { fs } = await import('@fuzdev/gro/fs.ts');
let held = null;
const opened = await how(async () => {
\theld = await fs.open_dir(wl);
\treturn held.path;
});
console.log('opened');
await wait('./moved_out.js');
console.log(JSON.stringify({
\topened,
\theld: held && (await how(() => held.read_text('f.txt'))),
}));
";

/// A granted directory's root nests as its directory did when the run
/// started: a written directory moved beneath a read one before the first
/// import, its symlink pointed along, is gone from its real path, so no
/// handle on it reads it, there or once it's moved back out.
#[test]
fn fs_a_flag_root_nests_as_the_run_started() {
    use std::io::BufRead as _;
    let project = Scratch::new(
        "fs_moved_in",
        &[
            (
                "p/package.json",
                "{\"name\": \"fs_moved_in\", \"type\": \"module\"}\n",
            ),
            ("p/main.js", FS_MOVED_IN),
            ("r/kept.txt", ""),
            ("fake/w/f.txt", "written only"),
        ],
    );
    let at = |name: &str| project.0.join(name);
    let text = |path: &Path| path.display().to_string();
    let point = |target: &str| {
        std::os::unix::fs::symlink(target, at("wl.new")).unwrap();
        std::fs::rename(at("wl.new"), at("wl")).unwrap();
    };
    point("fake/w");
    let mut command = fgro_command(&[
        "run",
        &format!("--allow-read={}", text(&at("r"))),
        &format!("--allow-write={}", text(&at("wl"))),
        "main.js",
        &text(&at("wl")),
    ]);
    command
        .env_clear()
        .current_dir(at("p"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    take_build_fallback(&mut command);
    let mut child = command.spawn().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    std::fs::rename(at("fake/w"), at("r/w")).unwrap();
    point("r/w");
    std::fs::write(at("p/moved_in.js"), "").unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "opened\n");
    std::fs::rename(at("r/w"), at("fake/w")).unwrap();
    point("fake/w");
    std::fs::write(at("p/moved_out.js"), "").unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        format!(
            "note: --allow-write={} grants {}\n",
            text(&at("wl")),
            text(&at("fake/w"))
        ),
        "{line}"
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "opened": [
                "FsError",
                "io_error",
                format!(
                    "the directory granted as {}, {}, is gone, or no longer a directory",
                    text(&at("wl")),
                    text(&at("fake/w"))
                ),
            ],
            "held": null,
        })
    );
}

/// The script [`fs_unconfined_reads_and_writes_everything`] runs.
const FS_UNCONFINED: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const p = fs.project.path;
const how = async (call) => {
\ttry {
\t\treturn ['ok', (await call()) ?? null];
\t} catch (error) {
\t\treturn [error.constructor.name, error.kind ?? error.message];
\t}
};
console.log(JSON.stringify({
\troot: await how(async () => (await fs.open_dir('/')).path),
\tthrough_absolute_link: await how(async () => (await fs.real_path(`${p}/to_outside/f.txt`)).endsWith('_outside/f.txt')),
\tclimbs_from_the_top: await how(async () => (await fs.open_dir(`/../..${p}`)).path === p),
\tproject_writes: await how(() => fs.project.write('x.txt', 'x')),
\treadonly_writes: await how(() => Object.getPrototypeOf(fs.project).write.call(fs.project.readonly(), 'x', 'y')),
\treadonly_opens_write: await how(() => Object.getPrototypeOf(fs.project).open_write.call(fs.project.readonly(), 'x')),
\thandle_still_beneath: await how(() => fs.project.stat('to_outside/f.txt')),
}));
";

/// `-A` is one root at `/`, read and written, which resolves an absolute
/// path as the kernel does, an absolute symlink and a `..` at `/`
/// included, and holds the project's root, so `fs.project` writes too; a
/// handle still follows only links that stay beneath it, and nothing is
/// refused for a grant.
#[test]
fn fs_unconfined_reads_and_writes_everything() {
    let project = Scratch::new(
        "fs_unconfined",
        &[
            (
                "package.json",
                "{\"name\": \"fs_unconfined\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_UNCONFINED),
        ],
    );
    let outside = project.0.with_file_name(format!(
        "{}_outside",
        project.0.file_name().unwrap().to_str().unwrap()
    ));
    let _ = std::fs::remove_dir_all(&outside);
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("f.txt"), "").unwrap();
    std::os::unix::fs::symlink(&outside, project.0.join("to_outside")).unwrap();
    let mut command = fgro_command(&["run", "-A", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    let _ = std::fs::remove_dir_all(&outside);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        "",
        "{stdout}"
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "root": ["ok", "/"],
            "through_absolute_link": ["ok", true],
            "climbs_from_the_top": ["ok", true],
            "project_writes": ["ok", null],
            "readonly_writes": ["TypeError", "fs's methods are called on an fs handle of their kind, not another object"],
            "readonly_opens_write": ["TypeError", "fs's methods are called on an fs handle of their kind, not another object"],
            "handle_still_beneath": ["FsError", "outside_root"],
        })
    );
}
