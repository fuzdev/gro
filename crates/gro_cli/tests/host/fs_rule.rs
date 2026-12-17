//! The rule that no remove or rename moves a root's directory or gains a
//! scope, a write's and a copy's paths judged by the handle's scope, a
//! handle refusing a path swapped or moved under it, and a failed copy's or
//! rename's cause naming both ends.

use std::path::Path;

use serde_json::Value;

use crate::support::{
    Scratch, fgro_command, require_modes_bind, spawn, take_build_fallback, without_unboxed_note,
};
use crate::{HINT_GO, HINT_READ, HINT_TOP_LEVEL, HINT_WRITE};

/// The script [`fs_a_root_s_directory_is_neither_moved_nor_removed`] runs:
/// each remove and rename the rule refuses or allows, through a handle on
/// the directory given, as a JSON line.
const FS_RULE: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const [o_path] = args;
const o = await fs.open_dir(o_path);
const how = async (call) => {
\ttry {
\t\treturn ['ok', (await call()) ?? null];
\t} catch (error) {
\t\treturn [error.constructor.name, error.kind ?? error.message];
\t}
};
console.log(JSON.stringify({
\tremove_a_root: await how(() => o.remove('r')),
\tremove_a_root_recursive: await how(() => o.remove('r', { recursive: true })),
\tremove_an_empty_root: await how(() => o.remove('e')),
\tremove_an_empty_root_slashed: await how(() => o.remove('e/')),
\tremove_a_holder_recursive: await how(() => o.remove('w', { recursive: true })),
\tremove_a_holder_through_a_handle: await how(() => o.dir('w').remove('inner', { recursive: true })),
\tremove_a_root_by_an_alias: await how(() => o.remove('lo/r', { recursive: true })),
\tremove_a_root_through_a_link: await how(() => o.remove('to_w/inner', { recursive: true })),
\trename_a_root_through_a_link: await how(() => o.rename('to_w/inner', 'inner')),
\trename_a_root: await how(() => o.rename('r', 'r2')),
\tremove_a_root_slashed: await how(() => o.remove('r/', { recursive: true })),
\trename_a_root_slashed: await how(() => o.rename('r/', 'r3')),
\trename_a_holder: await how(() => o.rename('w', 'w2')),
\trename_by_an_alias: await how(() => o.rename('lo/w', 'w2')),
\trename_over_an_empty_root: await how(() => o.rename('d', 'e')),
\trename_over_an_empty_root_slashed: await how(() => o.rename('d/', 'e/')),
\trename_into_a_root_it_reads: await how(() => o.rename('secret.txt', 'r/secret.txt')),
\trename_into_a_root_by_an_alias: await how(() => o.rename('lo/secret.txt', 'lo/r/secret.txt')),
\trename_a_directory_into_a_root_it_reads: await how(() => o.rename('d', 'r/d')),
\trename_into_a_root_it_writes: await how(() => o.rename('secret.txt', 'w/inner/secret.txt')),
\trename_out_of_a_root_it_reads: await how(() => o.rename('r/f.txt', 'f.txt')),
\trename_beside: await how(() => o.rename('w/a.txt', 'w/b.txt')),
\tremove_beside: await how(() => o.remove('w/b.txt')),
\tremove_inside_a_root: await how(() => o.remove('w/inner/keep.txt')),
}));
";

/// A root's directory, and any directory holding one, is neither removed
/// nor renamed through a handle that writes around it, whatever the run
/// grants: `io_error`, before anything is removed, for the root itself, an
/// empty one among them, a directory holding one, recursively or through a
/// handle on a directory beneath, by a path through a symlink to the
/// directory itself or to its parent, and a
/// rename over an empty root's directory, which would replace it, each
/// with a trailing `/` too. A rename
/// into a root that reads what the source's doesn't is refused too, a
/// directory's as a file's, and one into a root that grants nothing more,
/// or out of one, isn't; an entry beside a root or inside one moves and
/// goes. Nothing the rule refuses is a grant's refusal: none is listed,
/// and the run ends `0`.
#[test]
fn fs_a_root_s_directory_is_neither_moved_nor_removed() {
    let project = Scratch::new(
        "fs_rule",
        &[
            (
                "package.json",
                "{\"name\": \"fs_rule\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_RULE),
        ],
    );
    let o = Scratch::new(
        "fs_rule_o",
        &[
            ("secret.txt", "secret"),
            ("r/f.txt", "read"),
            ("w/a.txt", "a"),
            ("w/inner/keep.txt", "keep"),
        ],
    );
    for dir in ["e", "d"] {
        std::fs::create_dir(o.path(dir)).unwrap();
    }
    std::os::unix::fs::symlink(".", o.path("lo")).unwrap();
    std::os::unix::fs::symlink("w", o.path("to_w")).unwrap();
    let root = o.0.display().to_string();
    let mut command = fgro_command(&[
        "run",
        &format!("--allow-write={root},{},{}", o.path("e"), o.path("w/inner")),
        &format!("--allow-read={}", o.path("r")),
        "main.js",
        &root,
    ]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        "",
        "{stdout}"
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_str(&stdout).unwrap();
    let refused = serde_json::json!(["FsError", "io_error"]);
    let ok = serde_json::json!(["ok", null]);
    assert_eq!(
        ended,
        serde_json::json!({
            "remove_a_root": refused,
            "remove_a_root_recursive": refused,
            "remove_an_empty_root": refused,
            "remove_an_empty_root_slashed": refused,
            "remove_a_holder_recursive": refused,
            "remove_a_holder_through_a_handle": refused,
            "remove_a_root_by_an_alias": refused,
            "remove_a_root_through_a_link": refused,
            "rename_a_root_through_a_link": refused,
            "rename_a_root": refused,
            "remove_a_root_slashed": refused,
            "rename_a_root_slashed": refused,
            "rename_a_holder": refused,
            "rename_by_an_alias": refused,
            "rename_over_an_empty_root": refused,
            "rename_over_an_empty_root_slashed": refused,
            "rename_into_a_root_it_reads": refused,
            "rename_into_a_root_by_an_alias": refused,
            "rename_a_directory_into_a_root_it_reads": refused,
            "rename_into_a_root_it_writes": ok,
            "rename_out_of_a_root_it_reads": ok,
            "rename_beside": ok,
            "remove_beside": ok,
            "remove_inside_a_root": ok,
        })
    );
    let kept = |name: &str| Path::new(&o.path(name)).exists();
    assert!(kept("r") && kept("e") && kept("d") && kept("w/inner"));
    assert!(kept("w/inner/secret.txt") && kept("f.txt"));
    assert!(!kept("r/secret.txt") && !kept("r/d") && !kept("w/b.txt"));
    assert!(
        !kept("w/inner/keep.txt") && !kept("r2") && !kept("r3") && !kept("w2") && !kept("inner")
    );
}

/// The script [`fs_a_root_s_directory_is_kept_under_a_run_granted_everything`]
/// runs: a remove and a rename of the directory holding the project's.
const FS_RULE_UNCONFINED: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const above = await fs.open_dir(`${fs.project.path}/..`);
const how = async (call) => {
\ttry {
\t\treturn ['ok', (await call()) ?? null];
\t} catch (error) {
\t\treturn [error.constructor.name, error.kind ?? error.message];
\t}
};
console.log(JSON.stringify({
\tremove: await how(() => above.remove('proj', { recursive: true })),
\trename: await how(() => above.rename('proj', 'moved')),
\tremove_beside: await how(() => above.remove('beside.txt')),
}));
";

/// Under `-A`, which grants every path, the rule still holds the
/// project's root: the directory holding it is neither removed nor
/// renamed, and an entry beside it is removed.
#[test]
fn fs_a_root_s_directory_is_kept_under_a_run_granted_everything() {
    let scratch = Scratch::new(
        "fs_rule_unconfined",
        &[
            (
                "proj/package.json",
                "{\"name\": \"fs_rule_unconfined\", \"type\": \"module\"}\n",
            ),
            ("proj/main.js", FS_RULE_UNCONFINED),
            ("beside.txt", ""),
        ],
    );
    let mut command = fgro_command(&["run", "-A", "main.js"]);
    command.env_clear().current_dir(scratch.path("proj"));
    let output = spawn(command, b"");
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
            "remove": ["FsError", "io_error"],
            "rename": ["FsError", "io_error"],
            "remove_beside": ["ok", null],
        })
    );
    assert!(Path::new(&scratch.path("proj/main.js")).exists());
    assert!(!Path::new(&scratch.path("beside.txt")).exists());
}

/// The script [`fs_a_write_s_paths_are_judged_by_the_handle_s_scope`] runs:
/// the call it names, caught, and then, for one that settled, what it left.
const FS_WRITE_GATE: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const [w, name] = args;
const handle = name.startsWith('project') ? fs.project : await fs.open_dir(w);
const calls = {
\tread_refused: () => handle.copy('f.txt', 'g.txt'),
\tproject_write_refused: () => handle.copy('package.json', 'g.txt'),
\tproject_above: () => handle.copy('../x', 'y'),
\tproject_absolute: () => handle.copy('/etc/passwd', 'y'),
\tabove: () => handle.copy('../x', 'y'),
\tabsolute: () => handle.copy('/etc/passwd', 'y'),
\tproject_set_times: () => handle.set_times('package.json', { mtime_ms: 0 }),
\tproject_set_mode: () => handle.set_mode('package.json', 0o600),
\tproject_symlink: () => handle.symlink('l', 'package.json'),
\tset_times: () => handle.set_times('f.txt', { mtime_ms: 1000 }),
\tset_mode: () => handle.set_mode('f.txt', 0o600),
\tsymlink: () => handle.symlink('l', 'f.txt'),
};
try {
\tconsole.log('settled', await calls[name]());
} catch (error) {
\tconsole.log(error.constructor.name, error.kind ?? error.message);
}
";

/// A copy reads its `from`, so a handle that doesn't read is refused it
/// `not_granted` naming `from`, judged before the write, with the hint a
/// read needs; a handle that reads but doesn't write is refused naming
/// `to`. A `from` above the handle or absolute is `outside_root` before any
/// grant is judged, through a handle that reads and one that writes alike,
/// and no refusal is recorded. `set_times`, `set_mode`, and `symlink` each
/// need the handle's write: through one that only reads, each is refused
/// naming its path, with the hint a write needs, and through one that
/// writes, each settles and does what it says, a write-only handle's
/// included, since none reads.
#[test]
fn fs_a_write_s_paths_are_judged_by_the_handle_s_scope() {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    let project = Scratch::new(
        "fs_copy_gate",
        &[
            (
                "package.json",
                "{\"name\": \"fs_copy_gate\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_WRITE_GATE),
        ],
    );
    let w = Scratch::new("fs_copy_gate_w", &[("f.txt", "f")]);
    let w_path = w.0.display().to_string();
    let run = |name: &str| {
        let mut command = fgro_command(&[
            "run",
            &format!("--allow-write={w_path}"),
            "main.js",
            &w_path,
            name,
        ]);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        )
    };
    let p = project.0.display();
    let refusal = |need: &str, path: String, hint: &str| {
        format!(
            "error: fs refused {need}: not_granted: {path}\n\
             error: a refusal fails the run, whether or not the program caught it\n\
             {hint}\n\
             {HINT_GO}\n"
        )
    };
    assert_eq!(
        run("read_refused"),
        (
            Some(1),
            "FsError not_granted\n".to_owned(),
            refusal("a read", format!("{w_path}/f.txt"), HINT_READ)
        )
    );
    assert_eq!(
        run("project_write_refused"),
        (
            Some(1),
            "FsError not_granted\n".to_owned(),
            refusal("a write", format!("{p}/g.txt"), HINT_TOP_LEVEL)
        )
    );
    for name in ["project_above", "project_absolute", "above", "absolute"] {
        assert_eq!(
            run(name),
            (Some(0), "FsError outside_root\n".to_owned(), String::new()),
            "{name}"
        );
    }
    for name in ["project_set_times", "project_set_mode", "project_symlink"] {
        // a new link at the top level hints the box's rule, a change to
        // an entry already there the flag
        let (path, hint) = if name == "project_symlink" {
            ("l", HINT_TOP_LEVEL)
        } else {
            ("package.json", HINT_WRITE)
        };
        assert_eq!(
            run(name),
            (
                Some(1),
                "FsError not_granted\n".to_owned(),
                refusal("a write", format!("{p}/{path}"), hint)
            ),
            "{name}"
        );
    }
    let f = w.0.join("f.txt");
    for (name, settled) in [
        ("set_times", "undefined"),
        ("set_mode", "undefined"),
        ("symlink", "created"),
    ] {
        assert_eq!(
            run(name),
            (Some(0), format!("settled {settled}\n"), String::new()),
            "{name}"
        );
    }
    let metadata = std::fs::metadata(&f).unwrap();
    assert_eq!(
        (metadata.mtime(), metadata.permissions().mode() & 0o777),
        (1, 0o600)
    );
    assert_eq!(
        std::fs::read_link(w.0.join("l")).unwrap(),
        Path::new("f.txt")
    );
    let modes = std::fs::metadata(project.0.join("package.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_ne!(modes & 0o777, 0o600);
    assert!(!project.0.join("l").exists());
}

/// The script [`fs_a_copy_into_a_root_that_reads_is_refused_its_read`]
/// runs: a copy through a handle on the directory it's given, caught.
const FS_COPY_INTO_A_ROOT: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const o = await fs.open_dir(args[0]);
try {
\tawait o.copy('secret.txt', 'r/secret.txt');
\tconsole.log('copied');
} catch (error) {
\tconsole.log(error.kind, error.path);
}
";

/// The case the rule's scope gain exists for, a write-only root's file put
/// into a root the run reads, through a copy: a handle on the write root
/// doesn't read, so the copy is refused its read of `from`, `not_granted`
/// with the hint a read needs, before anything is written, and the rule
/// has nothing left to refuse. A copy is a read and a write through one
/// handle, so it never gains a scope the handle couldn't by a `read` and a
/// `write`.
#[test]
fn fs_a_copy_into_a_root_that_reads_is_refused_its_read() {
    let project = Scratch::new(
        "fs_copy_rule",
        &[
            (
                "package.json",
                "{\"name\": \"fs_copy_rule\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_COPY_INTO_A_ROOT),
        ],
    );
    let o = Scratch::new(
        "fs_copy_rule_o",
        &[("secret.txt", "secret"), ("r/f.txt", "")],
    );
    let root = o.0.display().to_string();
    let mut command = fgro_command(&[
        "run",
        &format!("--allow-write={root}"),
        &format!("--allow-read={}", o.path("r")),
        "main.js",
        &root,
    ]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    assert_eq!(
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ),
        (
            Some(1),
            format!("not_granted {root}/secret.txt\n"),
            format!(
                "error: fs refused a read: not_granted: {root}/secret.txt\n\
                 error: a refusal fails the run, whether or not the program caught it\n\
                 {HINT_READ}\n\
                 {HINT_GO}\n"
            ),
        )
    );
    assert!(!Path::new(&o.path("r/secret.txt")).exists());
}

/// The script [`fs_a_copy_drops_the_setuid_setgid_and_sticky_bits`] runs:
/// a file copied, then a tree, through a handle on the directory it's
/// given.
const FS_COPY_MODES: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const o = await fs.open_dir(args[0]);
await o.copy('s', 'c');
await o.copy('d', 'd2', { recursive: true });
";

/// What a copy makes takes its source's permission bits less the setuid,
/// setgid, and sticky bits, a file's and, in a tree, each directory's and
/// file's, as no write makes them.
#[test]
fn fs_a_copy_drops_the_setuid_setgid_and_sticky_bits() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = Scratch::new(
        "fs_copy_modes",
        &[
            (
                "package.json",
                "{\"name\": \"fs_copy_modes\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_COPY_MODES),
        ],
    );
    let o = Scratch::new("fs_copy_modes_o", &[("s", "s"), ("d/in/f", "f")]);
    let mode = |path: &str, mode: u32| {
        std::fs::set_permissions(o.0.join(path), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode("s", 0o4755);
    mode("d/in/f", 0o2750);
    mode("d/in", 0o2755);
    mode("d", 0o1777);
    let root = o.0.display().to_string();
    let mut command = fgro_command(&[
        "run",
        &format!("--allow-write={root}"),
        &format!("--allow-read={root}"),
        "main.js",
        &root,
    ]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let modes: Vec<u32> = ["c", "d2", "d2/in", "d2/in/f"]
        .iter()
        .map(|path| {
            std::fs::metadata(o.0.join(path))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777
        })
        .collect();
    assert_eq!(modes, [0o755, 0o777, 0o755, 0o750]);
}

/// The script [`fs_handle_refuses_a_symlink_swapped_onto_its_path`] runs: a
/// handle on `sub`, made before the test swaps `sub` for a symlink, then
/// each read through it, as a JSON line.
const FS_SWAPPED: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const sub = fs.project.dir('sub');
console.log('ready');
for (let waited = 0; !fs.project.exists_sync('go'); waited++) {
\tif (waited > 3000) throw Error('the test never swapped sub');
\tawait new Promise((resolve) => setTimeout(resolve, 10));
}
const how = async (call) => {
\ttry {
\t\treturn ['fulfilled', await call()];
\t} catch (error) {
\t\treturn ['rejected', error.constructor.name, error.kind ?? null];
\t}
};
console.log(JSON.stringify({
\tstat: await how(() => sub.stat('in_other.txt').then((info) => info && info.kind)),
\texists: await how(() => sub.exists('in_sub.txt')),
\tdir: await how(async () => sub.dir('.').path),
\tthrough_the_root: await how(() => fs.project.stat('sub/in_other.txt').then((info) => info.kind)),
}));
";

/// A handle holds its directory's real path, so a symlink swapped onto that
/// path since it was made is refused as `outside_root`, never followed,
/// even one to a directory inside the project; a path through the root
/// still follows the same symlink, which stays inside.
#[test]
fn fs_handle_refuses_a_symlink_swapped_onto_its_path() {
    use std::io::BufRead as _;
    let project = Scratch::new(
        "fs_swapped",
        &[
            (
                "package.json",
                "{\"name\": \"fs_swapped\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_SWAPPED),
            ("sub/in_sub.txt", ""),
            ("other/in_other.txt", ""),
        ],
    );
    let mut command = fgro_command(&["run", "main.js"]);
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
    std::fs::rename(project.0.join("sub"), project.0.join("sub_moved")).unwrap();
    std::os::unix::fs::symlink("other", project.0.join("sub")).unwrap();
    std::fs::write(project.0.join("go"), "").unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "stat": ["rejected", "FsError", "outside_root"],
            "exists": ["rejected", "FsError", "outside_root"],
            "dir": ["rejected", "FsError", "outside_root"],
            "through_the_root": ["fulfilled", "file"],
        })
    );
}

/// The script [`fs_real_path_refuses_a_root_moved_since_it_opened`] runs:
/// the root opened, then, once the test has moved the project away, each
/// reach by the project's old path, as a JSON line.
const FS_MOVED_ROOT: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const p = fs.project.path;
console.log('ready');
for (let waited = 0; !fs.project.exists_sync('go'); waited++) {
\tif (waited > 3000) throw Error('the test never moved the project');
\tawait new Promise((resolve) => setTimeout(resolve, 10));
}
const how = async (call) => {
\ttry {
\t\treturn ['fulfilled', await call()];
\t} catch (error) {
\t\treturn ['rejected', error.kind ?? null, String(error.cause?.message).includes('moved_away')];
\t}
};
console.log(JSON.stringify({
\treal_path: await how(() => fs.real_path(`${p}/sub/a.txt`)),
\twalked: await how(() => fs.real_path(`${p}/sub/../sub/a.txt`)),
\topen_dir: await how(async () => (await fs.open_dir(`${p}/sub`)).path),
}));
";

/// A root's descriptor follows its directory, so once the project moves
/// away, an entry reached by the old path has a real path outside the
/// root's: `io_error`, its cause naming no path outside the root, never a
/// path made of the outside one.
#[test]
fn fs_real_path_refuses_a_root_moved_since_it_opened() {
    use std::io::BufRead as _;
    let scratch = Scratch::new(
        "fs_moved_root",
        &[
            (
                "proj/package.json",
                "{\"name\": \"fs_moved_root\", \"type\": \"module\"}\n",
            ),
            ("proj/main.js", FS_MOVED_ROOT),
            ("proj/sub/a.txt", ""),
        ],
    );
    let mut command = fgro_command(&["run", "main.js"]);
    command
        .env_clear()
        .current_dir(scratch.0.join("proj"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    take_build_fallback(&mut command);
    let mut child = command.spawn().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    std::fs::rename(scratch.0.join("proj"), scratch.0.join("moved_away")).unwrap();
    std::fs::write(scratch.0.join("moved_away/go"), "").unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "real_path": ["rejected", "io_error", false],
            "walked": ["rejected", "io_error", false],
            "open_dir": ["rejected", "io_error", false],
        })
    );
}

/// The script [`fs_a_failed_copy_or_rename_names_both_ends_in_its_cause`]
/// runs: each copy and rename that fails, through a handle on the
/// directory given, as its kind, path, and cause, a JSON line.
const FS_BOTH_ENDS: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const o = await fs.open_dir(args[0]);
const how = async (call) => {
\ttry {
\t\tawait call();
\t\treturn ['ok'];
\t} catch (error) {
\t\treturn [error.kind, error.path, error.cause?.message ?? null];
\t}
};
console.log(JSON.stringify({
\tcopy_refused_at_to: await how(() => o.copy('a.txt', 'ro/b.txt')),
\trename_refused_at_to: await how(() => o.rename('a.txt', 'ro/b.txt')),
\tcopy_of_nothing: await how(() => o.copy('missing.txt', 'b.txt')),
\trename_of_nothing: await how(() => o.rename('missing.txt', 'b.txt')),
\tcopy_into_nothing: await how(() => o.copy('a.txt', 'missing/b.txt')),
\trename_into_nothing: await how(() => o.rename('a.txt', 'missing/b.txt')),
\tcopy_to_an_escape: await how(() => o.copy('a.txt', 'out/b.txt')),
\trename_to_an_escape: await how(() => o.rename('a.txt', 'out/b.txt')),
\t...(await (async () => {
\t\tconst sub = await fs.open_dir(`${args[0]}/sub`);
\t\tawait o.rename('sub', 'gone');
\t\treturn {
\t\t\tcopy_in_a_moved_handle: await how(() => sub.copy('x.txt', 'y.txt')),
\t\t\trename_in_a_moved_handle: await how(() => sub.rename('x.txt', 'y.txt')),
\t\t};
\t})()),
}));
";

/// A copy or a rename that fails names `from`, or `to` for a missing entry
/// on the way when `from` is there, as the Node module does, and its cause
/// names both ends, `from -> to`, before the OS's account: a refusal at
/// `to`, which the error's path doesn't name, included, and a handle's
/// directory moved away. A path leaving the handle is `outside_root` with
/// its own cause, as on Node.
#[test]
fn fs_a_failed_copy_or_rename_names_both_ends_in_its_cause() {
    require_modes_bind("fs_a_failed_copy_or_rename_names_both_ends_in_its_cause");
    let project = Scratch::new(
        "fs_both_ends",
        &[
            (
                "package.json",
                "{\"name\": \"fs_both_ends\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_BOTH_ENDS),
        ],
    );
    let o = Scratch::new(
        "fs_both_ends_o",
        &[("a.txt", "a"), ("ro/.keep", ""), ("sub/x.txt", "x")],
    );
    let elsewhere = Scratch::new("fs_both_ends_elsewhere", &[(".keep", "")]);
    std::os::unix::fs::symlink(&elsewhere.0, o.path("out")).unwrap();
    o.set_mode("ro", 0o555);
    let root = o.0.display().to_string();
    let mut command = fgro_command(&[
        "run",
        &format!("--allow-read={root}"),
        &format!("--allow-write={root}"),
        "main.js",
        &root,
    ]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    o.set_mode("ro", 0o755);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        "",
        "{stdout}"
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_str(&stdout).unwrap();
    let (a, b, missing) = (o.path("a.txt"), o.path("ro/b.txt"), o.path("missing.txt"));
    let (into, nothing) = (o.path("missing/b.txt"), o.path("b.txt"));
    let denied = format!("{a} -> {b}: Permission denied (os error 13)");
    let escape =
        format!("out/b.txt resolves outside {root}: Invalid cross-device link (os error 18)");
    let (moved_x, moved_y) = (o.path("sub/x.txt"), o.path("sub/y.txt"));
    let gone = format!("{moved_x} -> {moved_y}: No such file or directory (os error 2)");
    assert_eq!(
        ended,
        serde_json::json!({
            "copy_refused_at_to": ["permission_denied", a, denied],
            "rename_refused_at_to": ["permission_denied", a, denied],
            "copy_of_nothing": [
                "not_found",
                missing,
                format!("{missing} -> {nothing}: No such file or directory (os error 2)"),
            ],
            "rename_of_nothing": [
                "not_found",
                missing,
                format!("{missing} -> {nothing}: No such file or directory (os error 2)"),
            ],
            "copy_into_nothing": [
                "not_found",
                into,
                format!("{a} -> {into}: No such file or directory (os error 2)"),
            ],
            "rename_into_nothing": [
                "not_found",
                into,
                format!("{a} -> {into}: No such file or directory (os error 2)"),
            ],
            "copy_to_an_escape": ["outside_root", "out/b.txt", escape],
            "rename_to_an_escape": ["outside_root", "out/b.txt", escape],
            "copy_in_a_moved_handle": ["not_found", moved_x, gone],
            "rename_in_a_moved_handle": ["not_found", moved_x, gone],
        })
    );
    assert!(!Path::new(&b).exists() && Path::new(&a).exists());
    assert!(!elsewhere.0.join("b.txt").exists());
}
