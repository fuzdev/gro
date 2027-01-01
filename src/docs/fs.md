# fs

> the filesystem [host module](host_modules.md), `@fuzdev/gro/fs.ts`: directory handles, what each op does and refuses,
> what the runtime adds, and what the Node implementation can't hold

```ts
import {fs} from '@fuzdev/gro/fs.ts';

const src = fs.project.dir('src'); // a handle on `src/`, which must exist
const text = await src.read_text_if_exists('notes.md'); // `null` when missing
const out = await fs.open_dir(`${fs.project.path}/out`); // on gro, the directory `--allow-write=out` grants
await out.write('notes.json', JSON.stringify({text}));
```

> **status**: built on both runtimes.
> [On gro](#on-gro), [case by case](#case-by-case), and [designed](#designed) are about the runtime, and [the Node implementation's gaps](#the-node-implementations-gaps) about Node.
> The other sections describe the Node implementation, which gro matches except where the sections about gro say otherwise.

## Handles

You get a handle from `fs`, or by narrowing one you have:

- `fs.project` is the project directory, an `FsDir`.
  On gro that's the entry's [project root](glossary.md#project-root). On Node it's the working directory, [a gap](#the-node-implementations-gaps).
- `fs.open_dir(absolute_path)` opens another directory.
- `fs.temp_dir()` makes a fresh one, removed on `await using`.
- `dir.dir(path)` narrows to a subdirectory.
- `dir.readonly()` drops the write ops, at runtime as well as in the types.

Handles come only from `fs` and other handles, and they and their prototypes are frozen.
So no holder reaches past its handle through `constructor`, or patches the ops another holder calls ([invariants](#invariants)).

`dir.path` is the directory's absolute real path, for display and for a spawned process's cwd. It carries no authority.

**A handle is bound to its directory's path, not its inode**, on both runtimes.
When the directory is moved or replaced, the handle follows the path.
If another directory is there now, the handle acts on that one. Otherwise an op through it is refused, by what the path holds:

- nothing: `not_found`
- a symlink, there or in a directory's place on the way: `outside_root`, whether it loops, dangles, or leads out
- a file: `not_a_directory`. An op on `''` never acts on the file.

On gro there's an exception: a root's handles stay with the root when it, or a directory above it, is moved.

**`fs.real_path(absolute_path)`** returns a path's real path, every symlink followed wherever it leads.
It has `open_dir`'s reach, any absolute path, so it's on `fs` and not on a handle.
Beneath a handle, a real path is the handle's `path` and the confined walk.

- A missing path or a dangling symlink is `not_found`.
- A path through a file is `not_a_directory`.
- A symlink loop is `io_error`, and so is a real path that isn't UTF-8.
- A relative path is a `TypeError`, as for `open_dir`.

## Paths

A path beneath a handle is relative and `/`-separated, and resolves as `openat2` with `RESOLVE_BENEATH` does.

These fail with `outside_root`, even when they would land back inside:

- an absolute path, or a `..` above the handle
- an absolute symlink, or a relative one whose target climbs above the handle

A path's own `..` segments resolve by its text, before symlinks, so `link/..` is the handle's directory.
The runtime normalizes them the same way before it calls the kernel, which would resolve them physically.

**A trailing `/` means a directory**, as in the kernel:

- `stat('a.txt/')` is `not_a_directory`, and so is a symlink whose target passes through a file (`a.txt/`, `a.txt/..`).
- An op that makes a file is `is_a_directory`, whatever the name holds.
  That's `write('new.txt/')`, `open_write` unless `create: false`, and `copy` without `recursive`.
  The refusal comes once the way to the name resolves, and before a final symlink is followed, as the kernel's creating `open` does it.
  For an atomic `write` it comes once the handle's directory is found.
- A recursive `copy` to `link/` follows the link, whatever `follow` says and whatever its source is, a dangling symlink included.
- `remove('link/')` and `rename('link/', …)` refuse a symlink with `not_a_directory`, rather than act on what it points at.

**`remove` and `rename` act on a final symlink itself**, never on what it points at.
A recursive `remove` of a link to a directory takes away the link and leaves the directory whole.
`rename` moves a link, or replaces one at its destination as it would a file, and leaves each target as it was.

**`remove` and `rename` refuse the handle's own directory** (`''`, `'.'`) with `io_error`. Its parent's handle removes it.

## Errors

```ts
import {is_fs_error} from '@fuzdev/gro/fs_error.ts';

try {
	await src.read_text('notes.md');
} catch (error) {
	if (!is_fs_error(error, 'not_found')) throw error;
}
```

A failed op throws an `FsError`, typed by `kind`: `not_found`, `already_exists`, `permission_denied`,
`not_a_directory`, `is_a_directory`, `not_empty`, `outside_root`, `not_granted`, `no_space`, or `io_error`.

- `no_space` is a filesystem with no space left (`ENOSPC`), so a caller can tell a full disk from another failure. A quota reached (`EDQUOT`) is `io_error`.
- `not_granted` is a reach outside what the run granted. It's refused at the call whether or not anything is there, so it reveals nothing outside the grants.
  Only the runtime's builtin module throws it, since the Node module checks no grant.

An error's `path` is the absolute path the op was asked for, never a path a symlink led to.
For `outside_root` it's the path as given, and for a `not_granted` from `fs.temp_dir` the prefix.

**Each op's one expected failure returns a value** instead of throwing:

- `stat` returns `null`, and `exists` returns `false`.
- `read_if_exists` and `read_text_if_exists` return `null`.
- `remove({missing_ok})` and `mkdir({exists_ok})` return.
- `write({create_new: true})` and `symlink` return `'exists'`.
  For `create_new` that's any entry, never followed, a symlink that dangles, loops, or leads out included.

Any other failure still throws, so a permission error is never read as a missing file.
A path through a file (`f.txt/x`) is `not_a_directory`, not missing, in the sync and async ops alike.

**Match an `FsError` with `is_fs_error(error, kind?)`**, which also recognizes one from another copy of Gro.
It and `FsError` live in `@fuzdev/gro/fs_error.ts`, apart from the host module, so code that only makes or matches an error imports no capability.
On gro that's a builtin module that grants nothing, so the builtin `fs` and every importer share one `FsError` class.
`is_own_fs_error` is internal, the brand check Gro's own fs ops classify with. It's exported only because the class's brand lives in that module.

**What a handle may do still tells what it reaches.** A handle that only writes learns these from how its writes end:

- whether a name beneath it exists: `create_new`'s `'exists'`, `mkdir`'s `already_exists`, a `remove` or `rename` of nothing
- what kind it is: `is_a_directory`, `not_a_directory`, a trailing `/`, a symlink as `io_error` (or with `follow: true` one leading out as `outside_root`), a FIFO or device as `io_error`
- whether a directory holds anything (`not_empty`), and whether the process may change an entry (`permission_denied`)
- where another filesystem or mount begins: a `rename`'s `io_error`
- on gro, which directories beneath it are the run's, by the rule a `remove` or `rename` keeps ([below](#remove-rename-and-copy))

## Reading and listing

- `stat`'s record holds `kind`, `size`, `mtime_ms`, `mode`, and `nlink`.
  `nlink` is the entry's count of hard links, so a check can refuse a file another name could change.
- `stat_sync`, `exists_sync`, and `read_text_sync` are the sync ops, for hot build paths.

`list` yields a directory's entries sorted by name, in one order on every filesystem and both runtimes:

```ts
for await (const {name, kind} of src.list()) console.log(name, kind);
```

- It compares the names' UTF-8 bytes, which is code point order and never a locale's.
  JS's default sort differs: it compares UTF-16 code units, and puts an astral name before U+E000 to U+FFFF.
- It reads the whole directory before yielding the first entry, and holds every name in memory.
- A name that isn't UTF-8 fails the listing with `io_error` before any entry, so where it would sort never shows.

## Links, times, and modes

A symlink's target is data, and following it is what's confined.
A handle follows a link, its own or anyone's, only when the target is relative and stays beneath the handle.

**An op that writes a file's contents acts on the entry its path names.**
`write`, `open_write`, and `copy` at `to` refuse a final symlink with `io_error` unless `follow: true`,
so none replaces what a file its path doesn't name holds.

- `create_new` and `atomic` never follow a final symlink, whatever `follow` says.
- A symlink earlier in the path is followed either way, and so is the one a read names, or `copy`'s `from`.
- A dangling symlink that a recursive `copy` copies as the link replaces one at `to`.

**`dir.symlink(path, target)`** stores any target verbatim, relative, absolute, or dangling, and never resolves it.
It takes the path first, like every handle op.

- It returns `'created'`, or `'exists'` for any entry already at the path, a dangling link included, which is left untouched.
  The kernel's `EEXIST` decides, so of two racing calls one creates and the other gets `'exists'`.
- A path ending in `/`, `/.`, or `/..` is a `TypeError`.
  So is a target that's empty, holds a NUL byte, or isn't well-formed Unicode.
- A path that resolves to the handle's own directory (`''`, `'.'`, `'d/..'`) is an existing entry, so `'exists'`.
  Once that directory is gone or replaced, `symlink` fails as the handle's other ops do.

**`dir.read_link(path)`** returns a target as stored and never follows the link, so reading it reaches nothing.
An entry that isn't a link is `io_error`, as is a target that isn't UTF-8.

**`dir.set_times(path, {mtime_ms, atime_ms?}, {follow?})`** sets the times in milliseconds, as `stat`'s `mtime_ms`.

- `atime_ms` defaults to `mtime_ms`. For "now", pass `Date.now()`.
- A time is a finite number from `0` to `8.64e15`, else a `TypeError`. The filesystem may clamp a time beyond its own range.
- On Node, an integer can come back from `stat` a fraction of a microsecond off in some spans, and more past 2242 ([below](#the-node-implementations-gaps)).
- It follows a final symlink, confined. With `follow: false` it sets the link's own times.

**`dir.set_mode(path, mode)`** sets the permission bits.

- The mode is an integer from `0` to `0o777`, else a `TypeError`.
  It's absolute, never symbolic or a string, and never a setuid, setgid, or sticky bit.
- It follows a final symlink, confined, since Linux has no mode for a link.

In the run's box, the run's mounts refuse both `set_times` and `set_mode` on a file the run doesn't write, with `permission_denied`, where the host allows those mounts ([box](box.md#the-runs-mounts)).

**The `mode` option** of `write` and `mkdir` takes the same bits before the umask applies: an integer from `0` to `0o7777`, masked to `0o777`.
`mkdir`'s goes to each directory it makes, with `recursive` too, and a directory already there keeps its own.

## Open files and syncing

Open a file when you need to check it and read it as one file, or write it in parts:

```ts
await using file = await src.open_read('token', {follow: false});
const {kind, mode, size, nlink} = await file.stat(); // the file opened, whatever its name leads to now
const token = await file.read_all({max_bytes: 4096}); // the same file
```

`stat()` reads the file opened, so the check and the read after it are of one file, and nothing swapped in at the name between them can stand in for it.

- `dir.open_read(path, {follow?})` opens a regular file to read, an `FsReadFile`.
  It follows a final symlink unless `follow: false`.
- `dir.open_write(path, {create?, append?, mode?, follow?})` opens one to write, an `FsWriteFile`.
  - It makes the file when it's missing. `create: false` opens only a file that's there.
    `create: 'new'` only makes one, and is `already_exists` for any entry there.
  - It empties the file as it opens, unless `append`, which lands each write at the end.
  - It refuses a final symlink with `io_error` unless `follow: true`, so it never empties a file its path doesn't name.
    `create: 'new'` never follows one ([links](#links-times-and-modes)).

An open is judged as the whole-file op it stands for: `open_read` as a read of its path, and `open_write` as a write.
After that a file's methods judge nothing, since the open file is what they reach.
An open file stays the one it opened, wherever its names go, until `close()` or `await using` closes it.

A read file has:

- `read(buffer)`, one read of the kernel's into a `Uint8Array`. It resolves with how many bytes it read, `0` at the end.
  A view of a detached, shared, or resizable buffer is a `TypeError`.
- `read_all({max_bytes?})`, the rest of the file within `max_bytes`, `2 ** 31 - 1` by default.
- `stat()`.

A written file has:

- `write(data)`, which writes all of a string as UTF-8, or all of a `Uint8Array`'s bytes.
- `sync()`, which flushes what was written to storage.
- `stat()`.

Calls on one file run in the order they're made, awaited or not, and `close()` runs after the calls before it.
A file closes once. Every method but `close` called after that is `io_error`.
A file that's collected while open is closed then, but that's a backstop and never a way to rely on.
A failure `close` reports rejects with `FsError` on Node, and is dropped on the runtime.

**`dir.sync()`** flushes the handle's own directory to storage (`fsync`), so the entries made, renamed, or removed in it outlast a crash.
A file renamed into place outlasts a crash once its directory is synced too:

```ts
await using file = await out.open_write('notes.json.tmp');
await file.write(JSON.stringify({text}));
await file.sync();
await file.close();
await out.rename('notes.json.tmp', 'notes.json');
await out.sync();
```

To sync a directory beneath, call it on the handle `dir()` makes.
It takes the handle's read and never its write: it changes no entry, and the kernel syncs a directory only through a read open of it.

The module's TSDoc has each op's contract.

## On gro

On gro, `@fuzdev/gro/fs.ts` is a builtin module with the Node module's members, every one built, each of the same `length`, its records and functions frozen.
How each part is built is in the module docs of `crates/gro_runtime/src/host/fs.rs` and its children.

It needs the `fs` grant, which `gro run` and `gro <command>` give the project's own modules, and `-A` every module.
A package the [policy file](authority.md#the-policy-files-rules) accepts `fs` gets a namespace of its own, which reaches only the directories its entry names, where the run reaches them.

### Roots

The run's roots are the directories it reads or writes, opened the first time the run imports `fs`:

- The entry's [project root](glossary.md#project-root), read with no flag. So `fs.project` is that directory, never the working directory.
- Each directory `--allow-read=` and `--allow-write=` grant ([run](run.md#the-grant-flags)), and under `gro <command>` its closure's too.
- Each directory `fs.temp_dir` makes, with `--allow-temp` or `-A`, joining as the run goes.
- Another checkout's `node_modules`, where the project's is a symlink to it that the run's box follows.
  It's a read-only root under the link's own path, so a read through it isn't refused as a symlink leaving the project ([box](box.md#a-linked-node_modules)).
- Under `-A`, `/`, read and written.

**An entry in no project** has its own directory as its root.
That's an entry with no `package.json` at or above it, short of a world-writable directory, [type markers](glossary.md#type-marker) not counted.
The run reads and writes that root only as a flag naming it grants (`--allow-read=.` from it), and a refusal there hints that flag.

**A flag's directory is the one its path named as the run started:**

- One replaced at its real path, or gone from it, by the first import fails every op through it with `io_error`, its cause saying which.
- A flag's symlink pointed elsewhere since still names the directory it named.

**Each root reads and writes what its flags grant**, joined with what every root holding its directory does.
So a directory written inside the project is read too. Paths that name one real directory are one root, their grants joined.

**A directory the run only writes is read by no read op.** `fs.open_dir`, `dir()`, and a handle's `path` still tell what's there.
A handle's `path` is its real path, so it also tells where a directory symlink in that directory leads.

### Scopes

To write in a directory a flag grants, open it with `fs.open_dir`.
Under `--allow-write=out`, `fs.project.dir('out')` still can't write, because a handle keeps the scope it was made with: whether it reads and whether it writes.

- `fs.open_dir` and `fs.project` take their root's scope.
- `dir()` keeps the scope of the handle it's called on, and an `FsReadDir`'s never writes.
- `readonly()` drops the write.

Nothing widens a scope, whatever else the run is granted.

A package's handles take the scope its accepted directories have there instead, and act as the package wherever they go.
Its `dir()`, on a handle above every one of those directories, reaches none outside them ([the policy file](authority.md#the-policy-files-rules)).

An op its handle's scope lacks is `not_granted`:

- **A read op through a handle that doesn't read** is refused after its path is checked, and before anything is looked up.
  The read ops are `stat`, `exists`, the reads, `read_link`, `list`, and `sync`, whose kernel call opens the directory to read.
- **A write op through a handle that doesn't write** is refused after its paths and its other arguments are checked.
  `set_times`, `set_mode`, and `symlink` each write.
- **A `copy`** reads its `from`, so a handle that doesn't read is refused naming `from`, before the write is judged.

`dir()` and `readonly()` work on any handle, so a handle that only writes still narrows to a subdirectory.

### open_dir and real_path

`fs.open_dir` takes an absolute path inside a root, and `fs.real_path` one inside a root that reads.
A path outside every root is `not_granted`, also when nothing is there.
A `not_granted` is listed and fails the run, caught or not, as `env`'s does ([run](run.md#a-refusal-fails-the-run) has the hints it prints).

**A `..`** resolves as Node's `realpath` resolves it, after the symlink before it:

- `link/..` is the parent of `link`'s target, and `missing/..` and `a.txt/..` fail as they do on Node.
- A path that climbs above a root and back in reaches what Node's does.
- The symlinks before each `..` are counted apart. So a path with more than Linux's 40 symlinks across its `..`s resolves, where Node's is a loop (`io_error`).

**A symlink** is followed when its target is relative and stays within the root. These are `not_granted`, and Node follows both:

- an absolute symlink, even to a path inside its root
- a relative one whose target climbs above its root, even back into it

Opened by its own path, the target is reached when a root holds it.
A grant of the target's directory alone never lets the path through the link, since a root holds a path by its text and not by where a link leads.

**A root is matched** by its real path, and by each path it was granted as, except one holding a `..`.

- So `--allow-read=$HOME/.claude` holds the paths beneath it under a symlinked home directory.
- The project's root is matched by its real path only, unless a flag names it too.
  A path that reaches it through a symlink outside it is `not_granted`, where Node opens it.
- A directory granted inside another refuses nothing the other reached.

**A root at `/`**, `-A`'s or a flag's naming `/`, resolves an absolute symlink and a `..` at `/` as the kernel does, so `fs.real_path` and `fs.open_dir` reach what Node's do.

### remove, rename, and copy

Two rules refuse with `io_error` what Node does: one a `remove` or a `rename`, the other a `rename` alone.

**A root's directory stays where it is.** A `remove` or a `rename` never removes or moves a root's directory, the project's included, or a directory holding one.
That holds whatever the run grants, `-A` included. It's refused before anything is removed or moved, its cause saying so.

- A rename's destination is held too, since a rename over an empty directory replaces it.
- An end is judged by its real path, so no spelling reaches around the rule, a symlink on the way included.

**A `rename` never moves an entry to where the run may do more with it.** It's refused when the deepest root holding the destination grants what the source's doesn't.
With `--allow-write=/o --allow-read=/o/r`, a handle on `/o` writes but doesn't read, and moving `secret.txt` to `r/secret.txt` would let the run read it.
A move to where the grants allow less, or the same, is a move.

Both rules are judged before the kernel acts, so a `rename` of nothing that breaks one is this `io_error` too, where Node's is `not_found`.

**A `copy` needs neither rule.** It never removes or replaces a directory, so a root's stays where it is.
And it's a read and a write through one handle, which must do both:

- A handle on `/o` that writes but doesn't read is refused its read of `secret.txt`.
- A handle that reads and writes can always copy by a `read` and a `write`.

### Errors, timing, and what isn't held

**Errors.** An op's error has the Node module's `kind` and `path`, and the message `kind: path`.
When the OS said something, its `cause` is an `Error` with the OS's words, which differ from Node's.

**Timing.** An async op makes its calls inline and returns a promise already settled:

- `Promise.all` over many ops gets no parallelism.
- A slow filesystem blocks timers and other work for the op's length.
- A loop of awaited ops runs on microtasks alone and never returns to the event loop, so a timer waits for the whole loop.

**What isn't held.** `fs` keeps no [deny overlays](glossary.md#deny-overlays) ([designed](#designed)). So a program can:

- read the project's `.env` files, and any file inside a directory the run reads
- write under `.git` and `node_modules` inside a directory it writes

The box holds part of that, in a run of `gro <command>` or a `gro run` in its box.
It refuses a write to the project's own `.git` and `node_modules` at the kernel, outside the command's [tool directories](glossary.md#tool-directory) and what a grant flag names.
That's an `FsError` of kind `permission_denied`, whose cause names where the box lets the command write and what stays read-only
([box](box.md#when-a-command-hits-a-wall)). The box leaves the `.env` files readable.

**The kernel.** One below Linux 5.6, which lacks `openat2`, fails every op alike with a plain `Error`.

## Search

`fs_search` (`@fuzdev/gro/fs_search.ts`) is library code over a handle.
It finds the files beneath a directory through `list`, recursively.

- A symlink is a result like a file, never followed, and its `kind` tells them apart.
- A missing directory finds nothing.
- Results are sorted by path, segment by segment, each compared by code point, the order of its UTF-8 bytes.
  That's `list`'s order taken depth-first: a directory's files come where `list` puts the directory (`a/z.ts` before `a-b.ts`).
  So a search lists in one order on every machine, whatever its locale.
- `sort: false` leaves results in the order found. Each directory's entries are in `list`'s order,
  but sibling directories are searched concurrently, so the order across directories isn't fixed.

It's a module of Gro's library, not a builtin. gro loads it from its own copy of Gro's library, granted nothing ([resolver](resolver.md#gros-library)),
so it reaches only the handle it's given, through `stat` and `list`.
Gro's own sweeps, like `gro format`'s, act on regular files only and skip a symlink, as tsv's walk does.

## Invariants

The Node implementation keeps these, and so does the runtime's builtin module, which makes its confinement decisions natively ([native requirements](host_modules.md#native-requirements)):

- Handles come only from `fs` and other handles.
  Each constructor checks a key only the module holds, so a handle's `constructor` makes nothing.
- A handle's state lives in private fields, and every op reads it from there, never from `path`.
  So an op called on any object but a handle (`proto.remove.call({path: '/'}, …)`) throws `TypeError`.
- Handles, their prototypes and the methods on them, `fs` and its functions, and `FsError` with its prototype are frozen,
  so no holder of a handle leaves a value on a method another holder calls.
  `list`'s own `prototype`, from which every listing's iterator inherits, is frozen too.
- Handles, `fs`, an `FsPaths`, and the opened paths it returns are null-prototype,
  so none of them is thenable, even with a polluted `Object.prototype.then`.
- `remove` and `rename` refuse the handle's own directory.
- A path's `..` segments resolve by its text, before any symlink, and never climb above the handle.
- A path is a string without a NUL byte or a lone surrogate, else a `TypeError`.
  A lone surrogate would encode as U+FFFD and name a different entry than the path spells.
- An absolute symlink is `outside_root`, and so is a relative one that climbs above the handle,
  even when it would land back inside. A component a path passes through must be a directory.
- `fs.temp_dir` takes only a string prefix, so no `toString` of the caller's names the directory.
- `set_mode` refuses a mode outside `0..0o777`, and `write`, `open_write`, and `mkdir` mask their `mode` to `0o777`,
  so no op sets a setuid, setgid, or sticky bit.
- `set_times` reads each time once and refuses anything but a finite number from `0` to `8.64e15`,
  so no value becomes "now" or "unchanged" on the way to the kernel.
- `symlink` checks its target as a path is checked, a non-empty string without a NUL byte or a lone surrogate.
  It never resolves the target, so creating a link reaches nothing beyond its parent directory.

## The Node implementation's gaps

Beside [those every host module shares](host_modules.md#the-node-implementations-gaps):

- **Confinement is a check, then an open.** A path is walked beneath the handle's directory, reading each symlink, and then the op runs.
  A symlink swapped in between escapes, since Node has no `openat2`.
  - A recursive `remove` hands the whole tree to Node, and a recursive `copy` takes it entry by entry, both by path.
  - `read_link`, `set_times`, `set_mode`, and `symlink` run by path too, so a swap retimes, rechmods, reads, or links through what the swapped-in link leads to.
  - `open_read`, `open_write`, and `write` confine the path and then open it, with `O_NOFOLLOW` where a final symlink isn't followed.
    A symlink swapped in on the way escapes as any op's does. The file held from then on is the one opened.
  - A `copy` reads the entry at `to`, then opens it by its path, so a symlink swapped in at `to` between is written through.
- **The walk that follows a path's symlinks is synchronous**, in the async ops too.
  It blocks the event loop for those lookups, on a network or FUSE filesystem for however long the server takes.
- **`set_times` can store a time slightly off** ([below](#how-set_times-rounds-on-node)).
- **Intrinsics stay pollutable.** Code that patches `String.prototype`, `Array.prototype`, `Promise`,
  `Error`, `TextDecoder`, or `Reflect` after the module loads runs inside its ops.
  The module refuses only a path component forged with a `/` in it, as `outside_root`.
  It calls the Node functions it copied at load, so `syncBuiltinESMExports` can't rebind them.
- **A handle opened on `/proc` follows its magic links** (`/proc/self/fd/1`, `/proc/self/root`),
  which the kernel resolves without a path the walk can check.
- **An open file collected unclosed** is closed through a `FinalizationRegistry` holding Node's handle, so Node never closes one itself and warns.
- **A `read` waits for the calls made before it**, so its buffer can be detached first, a `TypeError`, where the runtime's has already filled it.
- **No grant is checked.** `fs.open_dir` and `fs.real_path` take any absolute path, so no op throws `not_granted`,
  which the runtime's throws for a reach outside the run's grants.

### How set_times rounds on Node

The runtime's builtin module stores a time to the nearest nanosecond. Node is less exact.

`set_times` hands Node seconds as a double, which libuv truncates to a step:
a microsecond on libuv 1.51 (Node 24.14), and a nanosecond on 1.52.1 (Node 26.13).
The implementation treats any libuv below 1.52 as the microsecond step.
The seconds aim half a step past the time, so the truncation lands on the step nearest it wherever the double's spacing is finer than the step.

What's stored:

- On the microsecond step, an integer millisecond is exact through 2242 (`2 ** 33` seconds), and any other time is within a microsecond.
- On the nanosecond step, a time is within half the double's spacing, plus half a nanosecond.
  That's exact before 1970-04-08, and within 119ns from 2004 to 2038, 238ns to 2106, and 477ns to 2242.
- Past 2242 the double itself is the limit on either step.

What `stat` shows on the nanosecond step is an integer millisecond exactly, except in two kinds of span:

- Where the seconds' double is coarser than the milliseconds', from each power of two seconds to the next power of two milliseconds,
  such as 2004-01-10 to 2004-11-03 and 2038-01-19 to 2039-09-07. About half come back one step of their own double off.
- From 1970-04-08 to 1972-02-16, where some come back a nanosecond or a few off.

## Case by case

What the runtime does, op by op.

### Reads

`fs.real_path` returns a path inside its root. An entry that left the root while it was opened is `io_error`.

`stat` works on any entry, a FIFO or a socket among them, and never waits.
It resolves with a null-prototype record, where the Node module's is a plain object.

A read never waits on its file, and refuses anything but a regular file before a byte is read:

- A directory is `is_a_directory`, as on Node.
- A FIFO, a socket, or a device is `io_error`.
  The Node module waits on a FIFO until a writer closes it, `process.exit` included, and reads a device like `/dev/zero` without end.
- A regular file is read to its end. The size it reports is never trusted to end it, since a `/proc` file reports 0.
- One longer than `2 ** 31 - 1` bytes, the most Node's `readFile` reads, or that reports more, is `io_error`.
  A size past it is refused before a byte is read, as on Node.

`read` and `read_if_exists` resolve with a `Uint8Array` of a plain `ArrayBuffer` of its own, which the program owns.
As with a promise fulfilled with any object, settling looks the bytes' `then` up through the realm's prototypes.
So a `then` a program put on `Object.prototype` runs there, as on Node.

`read_text` decodes as Node's does: each malformed sequence is a U+FFFD, and a BOM is kept.

**When memory runs out**, a read rejects with `io_error`, and so does an open file's `read_all`.
That's when V8's buffer can't be allocated after collecting all it can, or the bytes `read_text` decodes can't be.
The cause is Node's message, as the Node module's cause is Node's `RangeError` (`ERR_MEMORY_ALLOCATION_FAILED`).
A decoded string past the heap's room ends the process as out of memory, as Node's does.

### A listing

`list` returns its listing at once and reads nothing, as the Node module's async generator does.
The first `next()` checks the receiver and the path, reads the whole directory, and sorts it.
So a missing directory, a path that's no string, or a borrowed receiver rejects that `next()`, never the call.

- A listing holds no open directory, only its entries, so one abandoned, returned from, or thrown into leaves nothing to close.
- A failure ends the listing, as `return` and `throw` do, and every later `next()` is done.

A listing isn't an async generator. It's a frozen handle of the host's, TypeScript's `AsyncIterableIterator`, with `next`, `return`, `throw`, and `[Symbol.asyncIterator]`:

- Its results have a null prototype, as `stat`'s record does. Its entries are plain objects, as on Node.
- Its `next` declares no argument.
- `return(value)` settles with `value` as given and never awaits it. So a rejected promise given to it is left unhandled, which fails the run.

### Options

An option given through a getter or a proxy is a `TypeError`, since an op runs no code of a caller's. So is a time of `set_times`' given so.
`times` that isn't an object reads no time, and is a `TypeError` naming `mtime_ms`, where the Node module's message is the engine's.

### write

`write` takes a string, written as UTF-8 with each lone surrogate a U+FFFD, or a `Uint8Array`. Anything else is a `TypeError`, as on Node, and so is a view of a detached buffer.
A view is copied when `write` is called, so a later change to its buffer doesn't reach the file.

With `follow: true` it follows a final symlink beneath the handle, as on Node, and a dangling one makes its target.

It never waits on its target, and refuses anything but a regular file:

- A directory is `is_a_directory`, as on Node.
- A FIFO or a device is `io_error`, where the Node module waits on a FIFO's reader and writes to a device.

**A write that fails can leave the file empty or short**, as Node's `writeFile` can, since the file is emptied as it opens. One with `atomic` can't.

**When memory runs out**, data whose copy can't be allocated rejects as the Node module's does:
a string with `io_error`, its cause Node's message, and a `Uint8Array` with a `RangeError`.
An open file's `write` does too.
`write` makes its copy before it opens the file, as Node does, so the file is as it was.

### write with atomic

`write` with `atomic` replaces a file whole or not at all, the same on Node and on gro.

It makes a fresh file beside the path, exclusively and with no symlink followed.
It writes that file, flushes it to storage, renames it over the path, and then flushes the directory.
So a reader, and the file after a crash, sees the old contents or the new.

- **The fresh file's name** is `.`, the name cut to 200 bytes, `.`, six random letters or digits, and `.tmp`.
- **A step that fails** removes the fresh file, best effort.
  The directory is opened for its flush first, so a directory that can't be read fails before anything is made.
  Only the flush's own I/O error can follow the rename.
- **The bits** are `mode`, less the umask, where it's given. Otherwise they're the bits of the file it replaces, set as they are, so a `0o600` file stays one.
  The fresh file is made with those bits, or narrower by the umask, so it's never wider than the bits it ends with, even for a moment.
- **The path's entry** is a regular file or nothing.
  A final symlink is `io_error`, neither followed nor replaced. A directory is `is_a_directory`.
  A FIFO, a socket, or a device is `io_error`, never opened.
- **The rename replaces the name alone**, so a hard link's other names keep the old contents.
  The new file is the process's, with its owner and group, and none of the old one's ACLs or extended attributes.
- **With `create_new`** it's a `TypeError`.

The fresh file is a new entry in the file's directory.
So in the run's box a file at the project's top level can't be replaced this way: it fails `permission_denied`, as a new top-level entry does ([box](box.md)).
A file in a directory beneath the top level, or in one a flag names, can.

### mkdir and a recursive remove

`mkdir` with `recursive` makes each missing directory by its name. It passes only a directory, or a symlink to one, which it follows.
So a dangling symlink on the way is `not_a_directory`, where the Node module's confinement makes the path the link names.

A recursive `remove` removes a symlink inside the tree and never follows it.

- Its error names the path removed, never an entry inside it.
- A tree deeper than the process may hold descriptors open fails with `io_error`, where Node's removes it.
- A mount inside the tree is emptied as any directory is.

### Which end a rename or a copy names

**The order is the kernel's.** A `rename` takes the way to `from`, then the way to `to`, then the entries. A `copy` opens `from` before the way to `to`.
So where both ends are refused, the error is the source's,
except that a `rename` finds a missing source only after the way to `to`, as on Node.

**A `rename`'s error** names:

- for a missing entry or a non-directory, which could be either end's: the destination when the source is there, else the source, as on Node
- for any other failure opening the destination's directory, or reading its real path where the rule for a root's directory judges it: the destination
- for any other failure: the source, the kernel's refusal of the move at the destination included

**A `rename` from a directory the run can't search** depends on the destination:

- It's `permission_denied` naming `from` when the destination's directory is missing, a directory, or a file named with no symlink on the way.
  The kernel's walk meets the source's directory first.
- It's `not_a_directory` naming `from` when that directory's path leads to a file through a symlink, or passes through a non-directory before its end.
- Any other failure on the way to the destination's directory, a loop among them, names `to`, as Node's confinement of the destination refuses first.

**A `rename` the kernel refuses between two directories** (`EXDEV`) is `io_error`, its cause the kernel's words, where Node's is the same kind.
Two mounts cause it, and two directories a run in its box writes separately are two mounts. A sandbox the process inherited can cause it too.

**A `copy`'s error** names `from` or `to`, never an entry inside a tree, as on Node:

- A missing entry or a non-directory, which could be either end's, names `to` when `from` is there, else `from`.
- Any other failure on the way to `to` names `to`: a path leaving the handle, a loop, a name too long, or a directory it can't search.
- Any other failure names `from`, any other refusal at `to` included.

There's one difference from Node. When `from` is there but can't be read, and the way to `to` is refused too,
a `copy` without `recursive` names `from`, where the Node module's names `to`. With `recursive` both name `to`.

Where the way to `to` ends depends on the call:

- At `to`'s directory, without `recursive` when a `/` follows `to`, and for a dangling symlink at `from` when none does.
- At `to` itself in every other case. A symlink there that the copy doesn't follow is refused, naming `to`.

**The cause** of a failure the OS reports, `EXDEV`'s included, names both ends before the OS's words, `<from> -> <to>: …`.
Node's cause is `<from> -> <to>`, with the OS's error as its own cause.
A path leaving the handle is `outside_root` with its own cause, as on Node.

### copy

`copy` opens both ends beneath the handle. It follows a final symlink at `from`, and one at `to` only with `follow: true`.
Everything in this section holds on Node too, except where it says otherwise,
though Node [checks each path and then opens it](#the-node-implementations-gaps).

It copies a regular file only, and never waits.
A FIFO, a socket, or a device at either end, or inside a tree, is `io_error`, refused by its kind before it's opened.

**Bits and owners:**

- A file it makes or writes over takes its source's permission bits, less the setuid, setgid, and sticky bits, as `write`'s mode does.
- A directory it makes takes them once its entries are in.
  Until then, and when the copy fails, that directory has all its owner's bits, and none for anyone else that its source lacks.
- No copy takes its source's owner or group. A file it makes gets them as any file the process makes, so the directory's group in a setgid one.
  A file it writes over keeps its own.

**A copy that fails after it opens `to`** leaves that file emptied or part written, or as it was when the process can't set its bits.

**With `recursive`**, a tree is copied entry by entry:

- A missing parent of `to` is made, and a directory is merged into one there.
- A symlink is copied as the link.
- An entry over a directory, or a directory over a file, is refused `io_error`. A tree into itself is refused, by real paths.
- A file at `from` is copied as without `recursive`, written in place over a file, so a file held open sees it.
- A file inside the tree is made anew over what's there, which is removed once the source's file is open.
  So a copy that then can't make the new one, as with no descriptor left, leaves nothing there.
- A dangling symlink at `from` is copied as the link, over a symlink at `to` too.
- A file copied with `follow: true` to a dangling symlink makes the link's target, or is `not_found` when the target's parent is missing.

A dangling symlink on the way to `to` fails a recursive copy on gro: `not_found` when it's `to`'s own parent, and `not_a_directory` above that.
The Node module's confinement makes the path the link names.

A tree can meet itself through a mount. It's refused `io_error` where it does, by device and inode,
before it copies a directory it's filling or fills one it's copying, and what it copied until then stays.
One directory of the tree mounted at another's copy isn't refused, and its files can be overwritten.

### set_times, set_mode, and symlink

`set_times` and `set_mode` act on the entry a final symlink leads to beneath the handle.
They open it as a path and change it through that, never by a path the kernel resolves again.

- `set_times` with `follow: false` acts on the link itself.
- `set_times` sets a time to the nearest nanosecond, where Node passes seconds as a double its libuv truncates ([the gaps](#how-set_times-rounds-on-node)).
- `set_mode` on a root's own directory changes its bits and nothing of the roots, as on Node.

`symlink` makes its link by its name in the parent opened beneath the handle, and never follows it.

### temp_dir

`fs.temp_dir` needs `--allow-temp` or `-A`.
Without either it's `not_granted`, listed with a hint naming the flag. The error names the prefix, never the temporary directory.

**Where it's made.** The temporary directory is `TMPDIR`, `TMP`, or `TEMP`, the first set and not empty, else `/tmp`, as Node's `os.tmpdir()` names it.
It's read as the run starts, and only when the run grants it.

- A relative one is resolved against the working directory, so an error names it absolute, by its real path, where Node's names it as given.
- It's held to the real path it had then. Where that can't be resolved, it's held to its path with the `.` and `..` resolved by their text.
  A symlink on that path, at its last name or before it, is `io_error`, never followed, where Node follows it. A run that writes there can make one.
- In the run's kernel box, `TMPDIR` names the run's private directory under the OS's temporary directory, so its directories are made there.
  A later run sweeps one never disposed of once the run is gone.

**What it makes.** The directory is made beneath a descriptor on the temporary directory, mode `0o700`, as `mkdtemp`'s is.
Its name is the prefix and six random letters or digits from the OS's random source.
It's a root the run reads and writes, and the rule that keeps a root's directory in place keeps it where it is.

**Disposing of it**, with `await using` or its `[Symbol.asyncDispose]()`, removes the directory and everything in it beneath the root's own descriptor, then retires the root.

- Every op through a handle on it or beneath it is `io_error` after.
  The Node module's finds nothing there: `exists` is false, `stat` is null, and the rest are `not_found`.
- Its path is no root, and disposing again does nothing, as Node's forced `rm` does.
- A disposal that fails rejects with an `FsError` naming the directory, as on Node, and keeps the root, so a later one can try again.
- A directory never disposed of stays after the run, as on Node.

## Designed

- Refuse, in the remove ops themselves, to remove `$HOME` and the working directory, each resolved by the host as the run starts.
  The roots' rule already refuses the project's directory.
  An `FsRemovablePaths`' guard takes the read grant on `$HOME` on gro, and that grant goes only once the guard's boundary stops resolving `$HOME` itself.
- Refuse reads of `.env*` and credential files and writes under `.git` and `node_modules`, the [deny overlays](glossary.md#deny-overlays), which `-A` lifts.
- Refuse a read that reaches a denied file through another name (a hard link), by the rule [box](box.md#open) settles on.
