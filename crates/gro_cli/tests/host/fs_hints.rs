//! The hints after an `fs` refusal: each names the flag, the link, or the
//! handle that would let it through, and no path.

use std::fmt::Write as _;
use std::path::Path;

use crate::support::{Scratch, fgro_command, spawn, without_unboxed_note};
use crate::{HINT_GO, HINT_LINK, HINT_OPEN_DIR, HINT_READ, HINT_TOP_LEVEL, HINT_WRITE};

/// The script [`fs_a_refused_move_of_a_root_hints_no_grant`] runs: the call
/// it names through `fs.project`, which doesn't write, caught.
const FS_ROOT_HINT: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const calls = {
\tremove_root: () => fs.project.remove('out'),
\tremove_holder: () => fs.project.remove('a', { recursive: true }),
\trename_root: () => fs.project.rename('out', 'x'),
\trename_over_root: () => fs.project.rename('x', 'out'),
\tremove_inside: () => fs.project.remove('out/f.txt'),
\tremove_own: () => fs.project.remove(''),
\trename_own: () => fs.project.rename('out', '.'),
};
try {
\tawait calls[args[0]]();
} catch (error) {
\tconsole.log(error.kind);
}
";

/// A remove or a rename through a handle that doesn't write, of a path
/// that is a root's directory or holds one by its text, is refused
/// `not_granted` and fails the run with no hint, since the rule refuses it
/// whatever is granted; a path inside a root still hints the handle to
/// open. The handle's own directory at an end is refused `io_error` before
/// the grant is judged, whatever the handle may do, so it's no refusal of
/// a grant.
#[test]
fn fs_a_refused_move_of_a_root_hints_no_grant() {
    let project = Scratch::new(
        "fs_root_hint",
        &[
            (
                "package.json",
                "{\"name\": \"fs_root_hint\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_ROOT_HINT),
            ("out/f.txt", ""),
            ("a/b/f.txt", ""),
        ],
    );
    let p = project.0.display();
    let run = |name: &str| {
        let mut command = fgro_command(&["run", "--allow-write=out,a/b", "main.js", name]);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        assert_eq!(output.status.code(), Some(1), "{name}");
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "not_granted\n");
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap()
    };
    // the line names the need as the hint does, or that there's none
    let refused = |path: &str, hint: Option<&str>| {
        format!(
            "error: fs refused {}: not_granted: {p}/{path}\n\
             error: a refusal fails the run, whether or not the program caught it\n{}",
            if hint.is_some() {
                "what the run grants"
            } else {
                "what no grant allows"
            },
            hint.map_or_else(String::new, |hint| format!("{hint}\n"))
        )
    };
    assert_eq!(run("remove_root"), refused("out", None));
    assert_eq!(run("remove_holder"), refused("a", None));
    assert_eq!(run("rename_root"), refused("out", None));
    assert_eq!(run("rename_over_root"), refused("x", None));
    assert_eq!(
        run("remove_inside"),
        refused("out/f.txt", Some(HINT_OPEN_DIR))
    );
    for name in ["remove_own", "rename_own"] {
        let mut command = fgro_command(&["run", "--allow-write=out,a/b", "main.js", name]);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        assert_eq!(
            (
                output.status.code(),
                String::from_utf8(output.stdout).unwrap(),
                String::from_utf8(without_unboxed_note(output.stderr)).unwrap()
            ),
            (Some(0), "io_error\n".to_owned(), String::new()),
            "{name}"
        );
    }
}

/// The script [`fs_a_symlink_out_of_its_root_hints_the_link_or_its_target`]
/// runs: `fs.real_path` of an absolute symlink to a file inside its root,
/// uncaught; or each call it names, caught, printing what it returned or
/// its error's kind: that `real_path`, one of a relative symlink climbing
/// above the root and back in, `fs.open_dir` of an absolute directory
/// symlink, a path through it, and a `..` after it; a relative symlink
/// within the root, and the target's directory opened by its own path, the
/// two fixes the hint names; and a path no root holds.
const FS_LINK_OUT: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const [d, ...names] = args;
const calls = {
\tabsolute: () => fs.real_path(`${d}/repos.toml`),
\tclimbing: () => fs.real_path(`${d}/climbing.toml`),
\tdir: async () => (await fs.open_dir(`${d}/linked`)).path,
\tthrough: () => fs.real_path(`${d}/linked/repos.toml`),
\tdot_dot: async () => (await fs.open_dir(`${d}/linked/..`)).path,
\trelative: () => fs.real_path(`${d}/relative.toml`),
\ttarget: async () => (await fs.open_dir(`${d}/inner`)).read_text('repos.toml'),
\tunheld: () => fs.real_path('/no_such_directory_of_the_test'),
};
if (names.length === 0) await calls.absolute();
for (const name of names) {
\ttry {
\t\tconsole.log(JSON.stringify(await calls[name]()));
\t} catch (error) {
\t\tconsole.log(error.kind);
\t}
}
";

/// A path that left every root holding it through a symlink whose target
/// leaves the root by its text, an absolute one to a file inside the root,
/// a relative one climbing above it and back in, or an absolute directory
/// symlink, opened, walked through, or before a `..`, is still
/// `not_granted`, listed as a symlink leaving its root, and its hint names
/// keeping the link relative within the root or opening the target's
/// directory by its own path: a grant of the target's directory still
/// refuses the link, while the target opened by its own path, or a
/// relative link within the root, reads it. Beside a path no root holds,
/// each kind is listed in order and each hint printed once, the read's
/// first; an uncaught one prints the hint too.
#[test]
fn fs_a_symlink_out_of_its_root_hints_the_link_or_its_target() {
    let project = Scratch::new(
        "fs_link_out",
        &[
            (
                "package.json",
                "{\"name\": \"fs_link_out\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_LINK_OUT),
        ],
    );
    let dir = Scratch::new("fs_link_out_d", &[("inner/repos.toml", "inner")]);
    let d = dir.0.display().to_string();
    let name = dir.0.file_name().unwrap().to_str().unwrap();
    let link = |target: &str, at: &str| std::os::unix::fs::symlink(target, dir.0.join(at)).unwrap();
    link(&format!("{d}/inner/repos.toml"), "repos.toml");
    link(&format!("../{name}/inner/repos.toml"), "climbing.toml");
    link(&format!("{d}/inner"), "linked");
    link("inner/repos.toml", "relative.toml");
    let run = |flags: &[&str], names: &[&str]| {
        let args = [&["run"][..], flags, &["main.js", &d], names].concat();
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        )
    };
    let read_d = format!("--allow-read={d}");
    // each refusal listed by its need: a path beneath `d`, through a link,
    // a symlink leaving its root, and an absolute one, held by no root, a read
    let refused = |paths: &[&str], hints: &[&str]| {
        let mut stderr = String::new();
        for path in paths {
            let (need, path) = match path.strip_prefix('/') {
                Some(_) => ("a read", (*path).to_owned()),
                None => ("a symlink leaving its root", format!("{d}/{path}")),
            };
            writeln!(stderr, "error: fs refused {need}: not_granted: {path}").unwrap();
        }
        stderr.push_str("error: a refusal fails the run, whether or not the program caught it\n");
        for hint in hints {
            stderr.push_str(hint);
            stderr.push('\n');
        }
        (Some(1), "not_granted\n".repeat(paths.len()), stderr)
    };
    assert_eq!(
        run(
            &[&read_d],
            &["absolute", "climbing", "dir", "through", "dot_dot"]
        ),
        refused(
            &[
                "repos.toml",
                "climbing.toml",
                "linked",
                "linked/repos.toml",
                "linked/.."
            ],
            &[HINT_LINK]
        )
    );
    // a grant of the target's directory holds no path through the link
    assert_eq!(
        run(&[&format!("{read_d},{d}/inner")], &["absolute", "through"]),
        refused(&["repos.toml", "linked/repos.toml"], &[HINT_LINK])
    );
    // the target opened by its own path, or a link kept within its root, reads it
    assert_eq!(
        run(&[&read_d], &["relative", "target"]),
        (
            Some(0),
            format!("\"{d}/inner/repos.toml\"\n\"inner\"\n"),
            String::new()
        )
    );
    assert_eq!(
        run(&[&read_d], &["absolute", "unheld"]),
        refused(
            &["repos.toml", "/no_such_directory_of_the_test"],
            &[HINT_READ, HINT_LINK, HINT_GO]
        )
    );
    let (code, stdout, stderr) = run(&[&read_d], &[]);
    assert_eq!((code, stdout.as_str()), (Some(1), ""), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: Uncaught (in promise) FsError: not_granted: {d}/repos.toml\n"
        )),
        "{stderr}"
    );
    assert!(stderr.ends_with(&format!("\n{HINT_LINK}\n")), "{stderr}");
    assert!(!stderr.contains("error: fs refused"), "{stderr}");
}

/// The script [`fs_hints_name_the_flag_and_no_path`] runs: a reach outside
/// every root by each path given.
const FS_HINTS: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
for (const path of args) {
\ttry {
\t\tawait fs.open_dir(path);
\t} catch {}
}
";

/// The hint after a refused path names the flag alone, once however many
/// paths were refused, never a path: not a real directory's, which the
/// refusal names, nor one a shell would read as something else, nor a
/// symlink's, `/proc/self/root`'s, a file's, or a missing one's, which
/// would grant another directory than it names, or nothing.
#[test]
fn fs_hints_name_the_flag_and_no_path() {
    let project = Scratch::new(
        "fs_hints",
        &[
            (
                "package.json",
                "{\"name\": \"fs_hints\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_HINTS),
        ],
    );
    let outside = Scratch::new("fs_hints_outside", &[("such-dir_1.0/f.txt", "")]);
    std::os::unix::fs::symlink("such-dir_1.0", outside.0.join("link")).unwrap();
    let run = |paths: &[&str]| {
        let args = [&["run", "main.js"][..], paths].concat();
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        assert_eq!(output.status.code(), Some(1), "{paths:?}");
        let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
        stderr
            .lines()
            .filter(|line| line.starts_with("hint:"))
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>()
    };
    let at = |name: &str| format!("{}/{name}", outside.0.display());
    let paths = [
        at("such-dir_1.0"),
        format!("{}/../such-dir_1.0", at("such-dir_1.0")),
        "/etc".to_owned(),
        "/a b".to_owned(),
        "/a$(touch pwned)".to_owned(),
        "/a\nhint: forged".to_owned(),
        "/a\u{202e}b".to_owned(),
        "/a,b".to_owned(),
        "/no/such-dir_1.0".to_owned(),
        "/proc/self/root".to_owned(),
        at("link"),
        at("such-dir_1.0/f.txt"),
    ];
    for path in &paths {
        assert_eq!(run(&[path]), [HINT_READ, HINT_GO], "{path:?}");
    }
    let all: Vec<&str> = paths.iter().map(String::as_str).collect();
    assert_eq!(run(&all), [HINT_READ, HINT_GO]);
    assert!(!project.0.join("pwned").exists());
}

/// The script [`fs_a_scope_a_root_grants_hints_the_handle_to_open`] runs:
/// a write through `fs.project` to a directory `--allow-write=` grants,
/// uncaught; or each call it names, caught: that write, a read through a
/// handle on the directory given, only written, of a directory
/// `--allow-read=` grants inside it, two copies through `fs.project`,
/// into the directory written and out of it, and two renames, into it and
/// out of it.
const FS_PROJECT_WRITE: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
const [w, ...names] = args;
const calls = {
\twrite: () => fs.project.write('dist/x', 'x'),
\tread: async () => (await fs.open_dir(w)).read_text('sub/g.txt'),
\tcopy_in: () => fs.project.copy('main.js', 'dist/y'),
\tcopy_out: () => fs.project.copy('dist/.keep', 'x'),
\trename_in: () => fs.project.rename('main.js', 'dist/z'),
\trename_out: () => fs.project.rename('dist/.keep', 'z'),
};
if (names.length === 0) await fs.project.write('dist/x', 'x');
for (const name of names) {
\ttry {
\t\tawait calls[name]();
\t} catch (error) {
\t\tconsole.log(error.kind);
\t}
}
";

/// An op through a handle whose scope lacks it, on a directory a root
/// already grants, is refused, since a handle's scope never widens, and
/// its hint names no grant, which would widen the handle's whole root (the
/// project, for a write through `fs.project`), but a handle to open with
/// `fs.open_dir`, which does the op: a write into a directory written, a
/// copy's into it, judged by the path it writes, and a read through a root
/// only written of a directory read inside it. A copy out of the directory
/// written into one no root writes, judged by the path it writes too,
/// needs a directory granted and opened, and so does a rename into the
/// directory written or out of it, judged by both paths it writes and
/// named by its first; a read through a root only written, with no root reading what it
/// reads, needs a grant to read. Each line is printed once.
#[test]
fn fs_a_scope_a_root_grants_hints_the_handle_to_open() {
    let project = Scratch::new(
        "fs_project_write",
        &[
            (
                "package.json",
                "{\"name\": \"fs_project_write\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_PROJECT_WRITE),
            ("dist/.keep", ""),
        ],
    );
    let written = Scratch::new("fs_project_write_w", &[("sub/g.txt", "")]);
    let (read, write, open_dir) = ("a read", "a write", "what the run grants");
    let p = project.0.display();
    let p_frame = project.frame_url();
    let w_sub = written.path("sub");
    let w = written.0.display().to_string();
    let run = |args: &[&str]| {
        let mut command = fgro_command(&[&["run"][..], args].concat());
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        )
    };
    // each refusal by the kind of grant it needed, as its hint names it
    let refused = |paths: &[(&str, String)], hints: &[&str]| {
        let mut stderr = String::new();
        for (need, path) in paths {
            stderr.push_str("error: fs refused ");
            stderr.push_str(need);
            stderr.push_str(": not_granted: ");
            stderr.push_str(path);
            stderr.push('\n');
        }
        stderr.push_str("error: a refusal fails the run, whether or not the program caught it\n");
        for hint in hints {
            stderr.push_str(hint);
            stderr.push('\n');
        }
        ("not_granted\n".repeat(paths.len()), stderr)
    };
    assert_eq!(
        run(&["--allow-write=dist", "main.js"]),
        (
            String::new(),
            format!(
                "error: Uncaught (in promise) FsError: not_granted: {p}/dist/x\n    \
                 at {p_frame}/main.js:12:42\n{HINT_OPEN_DIR}\n"
            )
        )
    );
    assert_eq!(
        run(&["--allow-write=dist", "main.js", "-", "copy_in"]),
        refused(&[(open_dir, format!("{p}/dist/y"))], &[HINT_OPEN_DIR])
    );
    assert_eq!(
        run(&["--allow-write=dist", "main.js", "-", "copy_out"]),
        refused(&[(write, format!("{p}/x"))], &[HINT_TOP_LEVEL, HINT_GO])
    );
    assert_eq!(
        run(&["--allow-write=dist", "main.js", "-", "rename_in"]),
        refused(&[(write, format!("{p}/main.js"))], &[HINT_WRITE, HINT_GO])
    );
    assert_eq!(
        run(&["--allow-write=dist", "main.js", "-", "rename_out"]),
        refused(
            &[(write, format!("{p}/dist/.keep"))],
            &[HINT_TOP_LEVEL, HINT_GO]
        )
    );
    assert_eq!(
        run(&[
            &format!("--allow-write={w}"),
            &format!("--allow-read={w_sub}"),
            "main.js",
            &w,
            "read",
        ]),
        refused(&[(open_dir, format!("{w}/sub/g.txt"))], &[HINT_OPEN_DIR])
    );
    assert_eq!(
        run(&[&format!("--allow-write={w}"), "main.js", &w, "read"]),
        refused(&[(read, format!("{w}/sub/g.txt"))], &[HINT_READ, HINT_GO])
    );
    assert_eq!(
        run(&[
            &format!("--allow-write=dist,{w}"),
            &format!("--allow-read={w_sub}"),
            "main.js",
            &w,
            "write",
            "read",
            "copy_in",
            "copy_out",
        ]),
        refused(
            &[
                (open_dir, format!("{p}/dist/x")),
                (open_dir, format!("{w}/sub/g.txt")),
                (open_dir, format!("{p}/dist/y")),
                (write, format!("{p}/x")),
            ],
            &[HINT_TOP_LEVEL, HINT_OPEN_DIR, HINT_GO]
        )
    );
}

/// The script [`fs_paths_opens_a_granted_directory_by_its_own_path`] runs:
/// each call it names through an `FsPaths`, caught, printing what it
/// found or `ok`, or the error's kind.
const FS_PATHS_WRITE: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import { args } from '@fuzdev/gro/args.ts';
import { create_fs_paths } from '@fuzdev/gro/fs_paths.ts';
const paths = create_fs_paths(fs, { cwd: fs.project.path, home: undefined });
const calls = {
\topen_dir: async () => (await paths.open_dir_path('out')).write('a.txt', 'a'),
\tsearch: async () => (await paths.search_path('out')).map((f) => f.path).join(','),
\tcopy: () => paths.copy_path('out/f.txt', 'out/g.txt'),
\tempty: () => paths.empty_dir_path('out/sub'),
\topen_path: async () => {
\t\tconst opened = await paths.open_path('out/b.txt');
\t\tawait opened.dir.write(opened.path, 'b');
\t},
\tremove: () => paths.remove_path('out/f.txt'),
};
for (const name of args) {
\ttry {
\t\tconsole.log(JSON.stringify((await calls[name]()) ?? 'ok'));
\t} catch (error) {
\t\tconsole.log(error.kind);
\t}
}
";

/// An `FsPaths` opens a directory it acts in by its own path, so under
/// `--allow-write=out` its `open_dir_path`, `search_path`, `copy_path`,
/// `empty_dir_path`, and `remove_path` write `out` through a handle with
/// that root's scope, while `open_path`, beneath the project `fs.project`
/// and its path, holds only the project's read and is refused, hinting the
/// handle to open.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a run imports Gro's own library only from a snapshot build"
)]
fn fs_paths_opens_a_granted_directory_by_its_own_path() {
    let project = Scratch::new(
        "fs_paths_write",
        &[
            (
                "package.json",
                "{\"name\": \"fs_paths_write\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_PATHS_WRITE),
            ("out/f.txt", "f"),
            ("out/sub/s.txt", "s"),
        ],
    );
    // Gro's library imports its peers from the project's `node_modules`
    let node_modules = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules")
        .canonicalize()
        .unwrap();
    std::os::unix::fs::symlink(&node_modules, project.0.join("node_modules")).unwrap();
    let linked = format!(
        "note: node_modules is a symlink to {}, which the box follows to read\n",
        node_modules.display()
    );
    let p = project.0.display();
    let run = |names: &[&str]| {
        let args = [&["run", "--allow-write=out", "main.js"][..], names].concat();
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        )
    };
    assert_eq!(
        run(&["open_dir", "search", "copy", "empty", "remove"]),
        (
            Some(0),
            "\"ok\"\n\"a.txt,f.txt,sub/s.txt\"\n\"ok\"\n\"ok\"\n\"ok\"\n".to_owned(),
            linked.clone()
        )
    );
    let at = |path: &str| project.0.join(path);
    let read = |path: &str| std::fs::read_to_string(at(path)).unwrap();
    assert_eq!(read("out/a.txt"), "a");
    assert_eq!(read("out/g.txt"), "f");
    assert!(at("out/sub").is_dir());
    assert!(!at("out/sub/s.txt").exists());
    assert!(!at("out/f.txt").exists());
    assert_eq!(
        run(&["open_path"]),
        (
            Some(1),
            "not_granted\n".to_owned(),
            format!(
                "{linked}error: fs refused what the run grants: not_granted: {p}/out/b.txt\n\
                 error: a refusal fails the run, whether or not the program caught it\n\
                 {HINT_OPEN_DIR}\n"
            )
        )
    );
    assert!(!at("out/b.txt").exists());
}
