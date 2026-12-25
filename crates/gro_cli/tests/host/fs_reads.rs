//! What no committed tree or Node run can show: a FIFO's read refused at
//! once, reads held within a data cap and in memory once, a name that
//! isn't UTF-8, a hard link's count, listings holding no descriptor, a
//! write of a view of a detached buffer refused before its target is opened,
//! an atomic write's FIFO and hard link, and a copy that meets its own
//! source through a bind mount.

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use serde_json::Value;

use crate::support::{
    self, Scratch, fgro_command, require_modes_bind, spawn, without_unboxed_note,
};

/// The script [`fs_reads_refuse_a_fifo_at_once`] runs: each whole-file read
/// of a FIFO no one writes to and of one a writer holds with bytes in it,
/// their kinds as `stat` and a listing see them, as a JSON line.
const FS_FIFOS: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const how = async (call) => {
\ttry {
\t\tconst value = await call();
\t\treturn ['fulfilled', value instanceof Uint8Array ? Array.from(value) : value];
\t} catch (error) {
\t\treturn ['rejected', error.kind ?? null, String(error.cause?.message)];
\t}
};
const ended = {};
for (const name of ['fifo', 'held']) {
\tended[name] = {
\t\tread: await how(() => fs.project.read(name)),
\t\tread_text: await how(() => fs.project.read_text(name)),
\t\tread_if_exists: await how(() => fs.project.read_if_exists(name)),
\t\tread_text_if_exists: await how(() => fs.project.read_text_if_exists(name)),
\t\tread_text_sync: await how(async () => fs.project.read_text_sync(name)),
\t\tthrough_a_link: await how(() => fs.project.read(`to_${name}`)),
\t\tstat: await how(async () => (await fs.project.stat(name)).kind),
\t};
}
const listed = [];
for await (const entry of fs.project.list()) listed.push(entry);
ended.listed = listed;
console.log(JSON.stringify(ended));
";

/// No whole-file read waits on a FIFO or reads one: one with no writer,
/// which the kernel would read as an empty file, and one a writer holds with
/// bytes in it, whose read would take them and then fail with `EAGAIN`, are
/// each refused at once as no regular file, `io_error`, through a symlink
/// too; `stat` and a listing see each as `other`. Node's own reads wait on
/// either until a writer closes it, which no differential case can show.
#[test]
fn fs_reads_refuse_a_fifo_at_once() {
    let project = Scratch::new(
        "fs_fifos",
        &[
            (
                "package.json",
                "{\"name\": \"fs_fifos\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_FIFOS),
        ],
    );
    for name in ["fifo", "held"] {
        let made = std::process::Command::new("mkfifo")
            .arg(project.0.join(name))
            .status()
            .unwrap();
        assert!(made.success());
        std::os::unix::fs::symlink(name, project.0.join(format!("to_{name}"))).unwrap();
    }
    // a writer, and a reader, on `held`, which `O_RDWR` opens at once, with
    // bytes in it
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(project.0.join("held"))
        .unwrap();
    std::io::Write::write_all(&mut held, b"bytes").unwrap();
    let mut command = fgro_command(&["run", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let started = std::time::Instant::now();
    let output = spawn(command, b"");
    assert!(started.elapsed() < Duration::from_secs(20));
    drop(held);
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_slice(&output.stdout).unwrap();
    let refused = |name: &str| {
        let why = "not a regular file (a FIFO or a device), whose contents are neither read nor \
                   written, since a read or a write of one could wait or never end";
        serde_json::json!(["rejected", "io_error", why]).to_string() + name
    };
    for name in ["fifo", "held"] {
        for read in [
            "read",
            "read_text",
            "read_if_exists",
            "read_text_if_exists",
            "read_text_sync",
            "through_a_link",
        ] {
            assert_eq!(
                ended[name][read].to_string() + name,
                refused(name),
                "{name} {read}"
            );
        }
        assert_eq!(
            ended[name]["stat"],
            serde_json::json!(["fulfilled", "other"])
        );
    }
    let listed: Vec<(&str, &str)> = ended["listed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["name"].as_str().unwrap(),
                entry["kind"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("fifo", "other"),
            ("held", "other"),
            ("main.js", "file"),
            ("package.json", "file"),
            ("to_fifo", "symlink"),
            ("to_held", "symlink"),
        ]
    );
}

/// The script [`fs_an_open_names_the_symlink_it_refuses`] runs: opens of a
/// symlink that don't follow it, one through a loop earlier on the path,
/// and a write and copies onto the symlink, how each was refused as a JSON
/// line.
const FS_UNFOLLOWED: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const dir = await fs.open_dir(new URL('w', import.meta.url).pathname);
const why = (call) => call().then(() => null, (error) => [error.kind, String(error.cause?.message)]);
console.log(JSON.stringify([
\tawait why(() => dir.open_write('link')),
\tawait why(() => dir.open_read('link', { follow: false })),
\tawait why(() => dir.open_write('loop/x')),
\tawait why(() => dir.write('link', 'x')),
\tawait why(() => dir.copy('g.txt', 'link')),
\tawait why(() => dir.copy('g.txt', 'link', { recursive: true })),
]));
";

/// An open that doesn't follow a final symlink says so and what would,
/// where the kernel's `ELOOP` reads as a loop, and so do a write and a copy
/// onto one; a loop earlier on the path is still the kernel's to name.
#[test]
fn fs_an_open_names_the_symlink_it_refuses() {
    let project = Scratch::new(
        "fs_unfollowed",
        &[
            (
                "package.json",
                "{\"name\": \"fs_unfollowed\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_UNFOLLOWED),
            ("w/f.txt", "kept"),
            ("w/g.txt", "other"),
        ],
    );
    let link = |target, name| {
        std::os::unix::fs::symlink(target, project.0.join("w").join(name)).unwrap();
    };
    link("f.txt", "link");
    link("loop", "loop");
    let mut command = fgro_command(&["run", "--allow-write=w", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    let refused = "a symlink, followed only with `follow: true`";
    let ended: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(ended[0], serde_json::json!(["io_error", refused]));
    assert_eq!(ended[1], serde_json::json!(["io_error", refused]));
    assert_eq!(ended[2][0], "io_error");
    assert_ne!(ended[2][1], refused);
    assert_eq!(ended[3], serde_json::json!(["io_error", refused]));
    // a copy's cause names both ends first
    for copied in [&ended[4], &ended[5]] {
        assert_eq!(copied[0], "io_error");
        let cause = copied[1].as_str().unwrap();
        assert!(cause.ends_with(&format!("/w/link: {refused}")), "{cause}");
    }
    assert_eq!(
        std::fs::read_to_string(project.0.join("w/f.txt")).unwrap(),
        "kept"
    );
}

/// The script [`fs_reads_dropped_stay_within_a_data_cap`] runs: reads of a
/// 16 MiB file, each dropped, twice the bytes of the cap it runs under, the
/// total printed.
const FS_DROPPED_READS: &str = "import { fs } from '@fuzdev/gro/fs.ts';
let total = 0;
for (let i = 0; i < 128; i++) total += (await fs.project.read('large')).length;
console.log(total);
";

/// A read's bytes are V8's own allocation, so its collector paces itself by
/// them and frees the ones a program dropped: reads totaling 2 GiB, each
/// dropped, run under a 1 GiB data cap (`RLIMIT_DATA`, util-linux's
/// `prlimit`), more than half of which a run with the JIT reserves before
/// any read. Bytes Rust allocated and handed over would pile up, V8 not
/// knowing to collect them, and the read past the cap would end the
/// process.
#[test]
fn fs_reads_dropped_stay_within_a_data_cap() {
    let project = Scratch::new(
        "fs_dropped_reads",
        &[
            (
                "package.json",
                "{\"name\": \"fs_dropped_reads\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_DROPPED_READS),
        ],
    );
    std::fs::write(project.0.join("large"), vec![7u8; 16 << 20]).unwrap();
    let cap = 1u64 << 30;
    let mut prlimit = std::process::Command::new("prlimit");
    prlimit.arg(format!("--data={cap}:{cap}"));
    let mut command = support::wrapped_fgro_command(prlimit, &["run", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{}\n", 128u64 << 24)
    );
}

/// The script [`fs_a_read_that_can_t_allocate_is_io_error`] runs: a whole
/// read, a text read, and an open file's `read_all` of a file larger than
/// the run may allocate, each caught, then a small read, which still
/// succeeds.
const FS_UNALLOCATED_READS: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const failed = (error) => console.log(error.name, error.kind, error.cause.message);
await fs.project.read('large').then(() => console.log('read'), failed);
await fs.project.read_text('large').then(() => console.log('read_text'), failed);
await using file = await fs.project.open_read('large');
await file.read_all().then(() => console.log('read_all'), failed);
console.log((await fs.project.read('package.json')).length > 0);
";

/// A read whose buffer can't be allocated, V8's after collecting all it
/// can or `read_text`'s, is `io_error` with Node's message as its cause, as
/// the Node module gives for the `RangeError` Node's read throws, and the
/// run goes on: a sparse 1.5 GiB file read under a 1 GiB data cap
/// (`RLIMIT_DATA`, util-linux's `prlimit`).
#[test]
fn fs_a_read_that_can_t_allocate_is_io_error() {
    let project = Scratch::new(
        "fs_unallocated_reads",
        &[
            (
                "package.json",
                "{\"name\": \"fs_unallocated_reads\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_UNALLOCATED_READS),
        ],
    );
    let large = std::fs::File::create(project.0.join("large")).unwrap();
    large.set_len(3 << 29).unwrap();
    drop(large);
    let cap = 1u64 << 30;
    let mut prlimit = std::process::Command::new("prlimit");
    prlimit.arg(format!("--data={cap}:{cap}"));
    let mut command = support::wrapped_fgro_command(prlimit, &["run", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "FsError io_error Failed to allocate memory\n\
         FsError io_error Failed to allocate memory\n\
         FsError io_error Failed to allocate memory\n\
         true\n"
    );
}

/// A file read of the size it reports is in memory once, read straight into
/// the buffer V8 allocated of that size, never copied: a read of a 256 MiB
/// file peaks at less than 128 MiB more than the file (a start takes about
/// 40 MiB), where a copy would hold it twice. The file is sparse, so it
/// costs no disk, and its zeros are copied into the buffer all the same.
/// The peak is the kernel's `ru_maxrss` from the reaping, which takes this
/// test process's own if it's larger, as it isn't.
#[test]
fn fs_a_read_of_its_size_is_in_memory_once() {
    let project = Scratch::new(
        "fs_read_once",
        &[
            (
                "package.json",
                "{\"name\": \"fs_read_once\", \"type\": \"module\"}\n",
            ),
            (
                "main.js",
                "import { fs } from '@fuzdev/gro/fs.ts';\n\
                 const bytes = await fs.project.read('large');\n\
                 console.log(bytes.length, bytes.buffer.byteLength);\n",
            ),
        ],
    );
    let size: u64 = 256 << 20;
    std::fs::File::create(project.0.join("large"))
        .unwrap()
        .set_len(size)
        .unwrap();
    let mut command = fgro_command(&["run", "main.js"]);
    command
        .env_clear()
        .current_dir(&project.0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    support::take_build_fallback(&mut command);
    let mut child = command.spawn().unwrap();
    let stdout = support::drain(child.stdout.take().unwrap());
    let stderr = support::drain(child.stderr.take().unwrap());
    let reaped = gro_sys::wait_child(child).unwrap();
    let (stdout, stderr) = (stdout.join().unwrap(), stderr.join().unwrap());
    assert_eq!(
        reaped.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&stderr)
    );
    assert_eq!(
        String::from_utf8(stdout).unwrap(),
        format!("{size} {size}\n")
    );
    let bound = (size + (128 << 20)) >> 10;
    assert!(
        reaped.max_rss_kib < bound,
        "peaked at {} KiB, past {bound} KiB",
        reaped.max_rss_kib
    );
}

/// The script [`fs_list_fails_on_a_name_that_is_not_utf8`] runs: a listing
/// of a directory holding names that aren't UTF-8, and a read of a symlink
/// whose target isn't, as a JSON line.
const FS_NOT_UTF8: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const how = async (call) => {
\ttry {
\t\treturn ['fulfilled', await call()];
\t} catch (error) {
\t\treturn ['rejected', error.kind ?? null, error.path, String(error.cause?.message)];
\t}
};
const listing = fs.project.list('bytes');
console.log(JSON.stringify({
\tfirst: await how(() => listing.next()),
\tafter: await how(() => listing.next()),
\tread_link: await how(() => fs.project.read_link('bytes_link')),
\tthe_rest: await how(async () => {
\t\tconst names = [];
\t\tfor await (const entry of fs.project.list('ok')) names.push(entry.name);
\t\treturn names;
\t}),
}));
";

/// A listing of a directory holding a name that isn't UTF-8 fails whole,
/// at its first `next()`, before any entry, with `io_error` naming the
/// directory, its cause the least such name by its bytes (`m\xe2\x82`,
/// below `z\xfe\x80` and `\xff`), escaped, as the
/// Node module's does, since no string names what the kernel would reach;
/// the listing is done after; a symlink whose target isn't UTF-8 reads as
/// `io_error` the same way. Git holds no such name, and a checkout of one
/// fails where names are UTF-8 only, so the test makes them.
#[test]
fn fs_list_fails_on_a_name_that_is_not_utf8() {
    use std::os::unix::ffi::OsStrExt as _;
    let project = Scratch::new(
        "fs_not_utf8",
        &[
            (
                "package.json",
                "{\"name\": \"fs_not_utf8\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_NOT_UTF8),
            ("bytes/fine", ""),
            ("ok/b", ""),
            ("ok/a", ""),
        ],
    );
    for name in [
        &b"\xff"[..],
        b"z\xfe\x80",
        b"\xfe\x80",
        b"y\xff",
        b"\xc3",
        b"m\xe2\x82",
        b"\xf0\x9f",
        b"zz\xff",
    ] {
        let path = project
            .0
            .join("bytes")
            .join(std::ffi::OsStr::from_bytes(name));
        std::fs::write(path, "").unwrap();
    }
    std::os::unix::fs::symlink(
        std::ffi::OsStr::from_bytes(b"to\xff"),
        project.0.join("bytes_link"),
    )
    .unwrap();
    let mut command = fgro_command(&["run", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_slice(&output.stdout).unwrap();
    let root = project.0.to_str().unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "first": [
                "rejected",
                "io_error",
                format!("{root}/bytes"),
                format!("{root}/bytes holds an entry named m\\xe2\\x82, which isn't UTF-8"),
            ],
            "after": ["fulfilled", {"done": true}],
            "read_link": [
                "rejected",
                "io_error",
                format!("{root}/bytes_link"),
                format!("{root}/bytes_link is a symlink to to\\xff, which isn't UTF-8"),
            ],
            "the_rest": ["fulfilled", ["a", "b"]],
        })
    );
}

/// The script [`fs_listings_hold_no_descriptor`] runs: once warmed, ready;
/// then, once the test has counted its descriptors, listings ended every
/// way and kept alive, so none is collected; then, once counted again, it
/// ends.
const FS_LISTINGS: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const wait = async (name) => {
\tfor (let waited = 0; !fs.project.exists_sync(name); waited++) {
\t\tif (waited > 3000) throw Error(`the test never made ${name}`);
\t\tawait new Promise((resolve) => setTimeout(resolve, 10));
\t}
};
for await (const entry of fs.project.list('dir')) void entry;
await new Promise((resolve) => setTimeout(resolve, 1));
console.log('ready');
await wait('go');
const kept = [];
for (let i = 0; i < 500; i++) {
\tconst abandoned = fs.project.list('dir');
\tawait abandoned.next();
\tconst returned = fs.project.list('dir');
\tawait returned.next();
\tawait returned.return();
\tconst thrown = fs.project.list('dir');
\tawait thrown.next();
\tawait thrown.throw(Error('thrown in')).catch(() => {});
\tconst broken = fs.project.list('dir');
\tfor await (const entry of broken) {
\t\tvoid entry;
\t\tbreak;
\t}
\tconst failed = fs.project.list('missing');
\tawait failed.next().catch(() => {});
\tkept.push(abandoned, returned, thrown, broken, failed, fs.project.list('dir'));
}
console.log(`listed ${kept.length}`);
await wait('done');
";

/// A listing holds no descriptor: its first `next()` reads the whole
/// directory, its descriptor closed before the call settles, so listings
/// abandoned after an entry, returned from, thrown into, broken out of,
/// failed, and never started, each kept alive so nothing is collected,
/// leave the process's descriptors as they were.
#[test]
#[cfg_attr(
    feature = "snapshot",
    ignore = "the run's box marks the run not dumpable, so its descriptors can't be counted from \
              outside it; the plain build holds the realm's own rule"
)]
fn fs_listings_hold_no_descriptor() {
    use std::io::BufRead as _;
    let project = Scratch::new(
        "fs_listings",
        &[
            (
                "package.json",
                "{\"name\": \"fs_listings\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_LISTINGS),
            ("dir/a", ""),
            ("dir/b", ""),
        ],
    );
    let mut command = fgro_command(&["run", "main.js"]);
    command
        .env_clear()
        .current_dir(&project.0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    support::take_build_fallback(&mut command);
    let mut child = command.spawn().unwrap();
    let descriptors = |pid: u32| {
        std::fs::read_dir(format!("/proc/{pid}/fd"))
            .unwrap()
            .count()
    };
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    let before = descriptors(child.id());
    std::fs::write(project.0.join("go"), "").unwrap();
    line.clear();
    stdout.read_line(&mut line).unwrap();
    assert_eq!(line, "listed 3000\n");
    let after = descriptors(child.id());
    std::fs::write(project.0.join("done"), "").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(after, before, "descriptors before and after the listings");
}

/// The script [`fs_write_refuses_a_view_of_a_detached_buffer`] runs: a
/// write of a detached view over a file and to a new one, then one of a
/// live view, and what each file holds after, as a JSON line; each in a
/// directory of the project's, where the run's box lets a write make a
/// file, as it doesn't at the project's top.
const FS_DETACHED: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const how = async (call) => {
\ttry {
\t\treturn ['fulfilled', await call()];
\t} catch (error) {
\t\treturn ['rejected', error.constructor.name, error.message];
\t}
};
const detached = new Uint8Array([1, 2]);
detached.buffer.transfer();
console.log(JSON.stringify({
\tover: await how(() => fs.project.write('out/kept.txt', detached)),
\tnew: await how(() => fs.project.write('out/new.txt', detached)),
\tlive: await how(() => fs.project.write('out/live.txt', new Uint8Array([104, 105]))),
\tkept: await fs.project.read_text('out/kept.txt'),
\tnew_exists: await fs.project.exists('out/new.txt'),
\tlive_text: await fs.project.read_text('out/live.txt'),
}));
";

/// A write of a view of a detached buffer is a `TypeError` before its
/// target is opened, so a file there keeps its bytes and none is made,
/// where Node's write empties the file and writes nothing; a live view
/// writes its bytes.
#[test]
fn fs_write_refuses_a_view_of_a_detached_buffer() {
    let project = Scratch::new(
        "fs_detached",
        &[
            (
                "package.json",
                "{\"name\": \"fs_detached\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_DETACHED),
            ("out/kept.txt", "kept"),
        ],
    );
    let root = project.0.display().to_string();
    let mut command = fgro_command(&["run", &format!("--allow-write={root}"), "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    let refused = serde_json::json!([
        "rejected",
        "TypeError",
        "fs can't write a view of a detached buffer"
    ]);
    let ended: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "over": refused,
            "new": refused,
            "live": ["fulfilled", null],
            "kept": "kept",
            "new_exists": false,
            "live_text": "hi",
        })
    );
}

/// The script [`fs_stat_counts_hard_links`] runs: `nlink` of a file with a
/// second name, read by each name, by `stat_sync`, and of a symlink to it
/// kept and followed, as a JSON line.
const FS_NLINK: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const p = fs.project;
console.log(JSON.stringify({
\ta: (await p.stat('a.txt')).nlink,
\tb: (await p.stat('b.txt')).nlink,
\tsync: p.stat_sync('a.txt').nlink,
\tkept: (await p.stat('to_a', { follow: false })).nlink,
\tfollowed: (await p.stat('to_a')).nlink,
\tlone: (await p.stat('package.json')).nlink,
}));
";

/// `stat`'s `nlink` is the entry's own count of hard links, which no
/// committed tree can hold: a file with a second name counts two by either
/// name and through a symlink followed, the symlink kept counts its own one.
#[test]
fn fs_stat_counts_hard_links() {
    let project = Scratch::new(
        "fs_nlink",
        &[
            (
                "package.json",
                "{\"name\": \"fs_nlink\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_NLINK),
            ("a.txt", "abc"),
        ],
    );
    std::fs::hard_link(project.0.join("a.txt"), project.0.join("b.txt")).unwrap();
    std::os::unix::fs::symlink("a.txt", project.0.join("to_a")).unwrap();
    let mut command = fgro_command(&["run", "main.js"]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({"a": 2, "b": 2, "sync": 2, "kept": 1, "followed": 2, "lone": 1})
    );
}

/// The script [`fs_atomic_write_replaces_only_the_name`] runs: an atomic
/// write over a FIFO and over a file with a second name, then each file's
/// text, its count of names, and the directory's entries, as a JSON line.
const FS_ATOMIC: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const how = async (call) => {
\ttry {
\t\treturn ['fulfilled', await call()];
\t} catch (error) {
\t\treturn ['rejected', error.kind ?? null, String(error.cause?.message)];
\t}
};
const fifo = await how(() => fs.project.write('out/fifo', 'x', { atomic: true }));
const linked = await how(() => fs.project.write('out/a.txt', 'new', { atomic: true }));
const unread = await how(() => fs.project.write('wx/f', 'new', { atomic: true }));
const listed = [];
for await (const entry of fs.project.list('out')) listed.push(`${entry.name} ${entry.kind}`);
console.log(JSON.stringify({
\tfifo,
\tlinked,
\ta: await fs.project.read_text('out/a.txt'),
\tb: await fs.project.read_text('out/b.txt'),
\tunread,
\ta_nlink: (await fs.project.stat('out/a.txt')).nlink,
\tlisted,
}));
";

/// An atomic write refuses a FIFO before it makes anything, never opening
/// it, so it neither waits nor leaves a fresh file; over a file with a
/// second name it replaces only the name it's given, so the other keeps the
/// old contents and the new file has one name; and in a directory it can
/// write but not read, whose flush it can't open, it fails before the
/// replace, leaving the file as it was.
#[test]
fn fs_atomic_write_replaces_only_the_name() {
    require_modes_bind("fs_atomic_write_replaces_only_the_name");
    let project = Scratch::new(
        "fs_atomic",
        &[
            (
                "package.json",
                "{\"name\": \"fs_atomic\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_ATOMIC),
            ("out/a.txt", "old"),
            ("wx/f", "old"),
        ],
    );
    let wx = project.0.join("wx");
    let out = project.0.join("out");
    std::fs::hard_link(out.join("a.txt"), out.join("b.txt")).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(out.join("fifo"))
        .status()
        .unwrap();
    assert!(made.success());
    std::fs::set_permissions(&wx, std::fs::Permissions::from_mode(0o300)).unwrap();
    let root = project.0.display().to_string();
    let mut command = fgro_command(&["run", &format!("--allow-write={root}"), "main.js"]);
    command.env_clear().current_dir(&project.0);
    let started = std::time::Instant::now();
    let output = spawn(command, b"");
    assert!(started.elapsed() < Duration::from_secs(20));
    std::fs::set_permissions(&wx, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(std::fs::read_to_string(wx.join("f")).unwrap(), "old");
    assert_eq!(std::fs::read_dir(&wx).unwrap().count(), 1);
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        ""
    );
    assert_eq!(output.status.code(), Some(0));
    let ended: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        ended,
        serde_json::json!({
            "fifo": [
                "rejected",
                "io_error",
                "not a regular file (a FIFO, a socket, or a device), which an atomic write doesn't replace"
            ],
            "linked": ["fulfilled", null],
            "a": "new",
            "b": "old",
            "unread": [
                "rejected",
                "permission_denied",
                "Permission denied (os error 13)"
            ],
            "a_nlink": 1,
            "listed": ["a.txt file", "b.txt file", "fifo other"],
        })
    );
}

/// The script [`fs_copy_refuses_a_directory_mounted_at_its_own_copy`] runs.
const FS_COPY_MOUNTED: &str = "import { fs } from '@fuzdev/gro/fs.ts';
try {
\tawait fs.project.copy('src', 'dst', { recursive: true });
\tconsole.log('copied');
} catch (error) {
\tconsole.log(error.kind);
}
";

/// A tree copied over one where a directory of its own is bind-mounted is
/// refused there, before a file of it is removed to be copied from itself.
/// The mount is made in a private user and mount namespace, and the test
/// says why it skips where one can't be made (user namespaces refused).
#[test]
fn fs_copy_refuses_a_directory_mounted_at_its_own_copy() {
    let project = Scratch::new(
        "fs_copy_mounted",
        &[
            (
                "package.json",
                "{\"name\": \"fs_copy_mounted\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_COPY_MOUNTED),
            ("src/sub/f.txt", "f"),
        ],
    );
    std::fs::create_dir_all(project.0.join("dst/sub")).unwrap();
    let mut wrapper = std::process::Command::new("unshare");
    wrapper.args([
        "-rm",
        "sh",
        "-c",
        "mount --bind src/sub dst/sub && echo mounted && exec \"$@\"",
        "sh",
    ]);
    let mut command =
        support::wrapped_fgro_command(wrapper, &["run", "--allow-write=.", "main.js"]);
    command.current_dir(&project.0);
    let output = spawn(command, b"");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
    if !stdout.starts_with("mounted\n") {
        eprintln!("skipped: this case needs a bind mount in a private namespace ({stderr})");
        return;
    }
    assert_eq!(stdout, "mounted\nio_error\n", "{stderr}");
    let kept = std::fs::read_to_string(project.0.join("src/sub/f.txt")).unwrap();
    assert_eq!(kept, "f");
}

/// The script [`fs_copy_refuses_a_tree_that_meets_itself_through_a_mount`]
/// runs, given a directory's path, then a copy's `from` and `to` in it.
const FS_COPY_THROUGH_MOUNT: &str = "import { args } from '@fuzdev/gro/args.ts';
import { fs } from '@fuzdev/gro/fs.ts';
const [root, from, to] = args;
const copying = (await fs.open_dir(root)).copy(from, to, { recursive: true });
console.log(await copying.then(() => 'copied', (error) => error.kind));
";

/// A tree that meets itself through a bind mount is refused before it's
/// copied into itself or over its own files, by a run granted no more than
/// the directory it's copied in, while one copied onto a mount it lacks,
/// beneath the directory it's a mount of, is copied. Each copy is on a small
/// filesystem, which one that never ends fills at once, in a private
/// namespace, skipped as
/// [`fs_copy_refuses_a_directory_mounted_at_its_own_copy`] is.
#[test]
fn fs_copy_refuses_a_tree_that_meets_itself_through_a_mount() {
    let project = Scratch::new(
        "fs_copy_through_mount",
        &[
            (
                "package.json",
                "{\"name\": \"fs_copy_through_mount\", \"type\": \"module\"}\n",
            ),
            ("main.js", FS_COPY_THROUGH_MOUNT),
        ],
    );
    let root = project.0.join("mounted/in");
    std::fs::create_dir(project.0.join("mounted")).unwrap();
    let mut wrong = Vec::new();
    for (mounts, from, to, printed) in [
        ("mount --bind src m", "src", "m/new", "io_error\ntop\n"),
        ("mount --bind src m", "src", "m/a/b/new", "io_error\ntop\n"),
        ("mount --bind src m", "src", "m/sub", "io_error\ntop\n"),
        ("mount --bind . m", "m", "new", "io_error\ntop\n"),
        // a directory above the run's root
        ("mount --bind .. m", "m", "new", "io_error\ntop\n"),
        ("mount --bind src/sub m", "src", "m/new", "io_error\ntop\n"),
        (
            "mount --bind src/sub/b dst/sub",
            "src",
            "dst",
            "io_error\ntop\n",
        ),
        ("mount --bind src dst/sub", "src", "dst", "io_error\ntop\n"),
        (
            "mount -t tmpfs tmpfs src/sub/b && mount --bind src m",
            "m",
            "src/sub/b/new",
            "copied\ntop\n",
        ),
    ] {
        let script = format!(
            "mount -t tmpfs -o size=1m,nr_inodes=200 tmpfs mounted \
             && mkdir -p mounted/in && cd mounted/in && mkdir -p src/sub/b m dst/sub \
             && echo top > src/x && echo sub > src/sub/x \
             && {mounts} && cd ../.. && echo mounted && {{ \"$@\"; cat mounted/in/src/x; }}"
        );
        let mut wrapper = std::process::Command::new("unshare");
        wrapper.args(["-rm", "sh", "-c", &script, "sh"]);
        let root = root.to_str().unwrap();
        let mut command = support::wrapped_fgro_command(
            wrapper,
            &["run", "--allow-write=mounted/in", "main.js", root, from, to],
        );
        command.current_dir(&project.0);
        let output = spawn(command, b"");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
        let Some(found) = stdout.strip_prefix("mounted\n") else {
            eprintln!("skipped: this case needs mounts in a private namespace ({stderr})");
            return;
        };
        if found != printed {
            wrong.push(format!("{mounts}, {from} to {to}: {found:?} {stderr}"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}
