# fs

> the filesystem [host module](host_modules.md), `@fuzdev/gro/fs.ts`: directory handles, what each op does and refuses,
> what the runtime adds, and what the Node implementation can't hold

> **status**: built on both runtimes. [On gro](#on-gro), [case by case](#case-by-case), and [designed](#designed) are the runtime's,
> [the Node implementation's gaps](#the-node-implementations-gaps) Node's, and the rest describes the Node implementation, which gro matches except where those sections say otherwise.

```ts
import {fs} from '@fuzdev/gro/fs.ts';

const src = fs.project.dir('src'); // a handle on `src/`, which must exist
const text = await src.read_text_if_exists('notes.md'); // `null` when missing
const out = await fs.open_dir(`${fs.project.path}/out`); // on gro, the directory `--allow-write=out` grants
await out.write('notes.json', JSON.stringify({text}));
```

## Handles

- `fs.project` is the project directory, an `FsDir`
  (on gro, the entry's [project root](glossary.md#project-root); on Node the working directory, [a gap](#the-node-implementations-gaps)).
  `fs.open_dir(absolute_path)` opens another,
  and `fs.temp_dir()` makes a fresh one removed on `await using`.
- `dir.dir(path)` narrows to a subdirectory and `dir.readonly()` drops the write ops, at runtime as well as in the types.
  Handles come only from `fs` and other handles, and they and their prototypes are frozen,
  so no holder reaches past its handle through `constructor` or patches the ops another holder calls.
  Every op reads its handle's state from private fields, never `path`,
  so an op called on any other object (`proto.remove.call({path: '/'}, …)`) throws `TypeError`.
- `dir.path` is the absolute real path, for display and a spawned process's cwd. It carries no authority.
- A handle is bound to its directory's path, not its inode, on both runtimes,
  but on gro a root's handles stay with it when the root, or a directory above it, is moved.
  When the directory is moved or replaced, the handle follows the path,
  refused when the path now resolves elsewhere (`outside_root`) or nowhere (`not_found`):
  a symlink in its place, or in a directory's place on the way to it, is `outside_root` whether it loops, dangles, or leads out,
  and a file in its place is `not_a_directory`, an op on `''` never acting on the file.
- `fs.real_path(absolute_path)` returns a path's real path, every symlink followed wherever it leads.
  It has `open_dir`'s reach, any absolute path, so it's on the root and not a handle:
  beneath a handle a real path is the handle's `path` and the confined walk.
  A missing path or a dangling symlink is `not_found`, a path through a file `not_a_directory`,
  and a symlink loop `io_error`, as is a real path that isn't UTF-8.
  A relative path is a `TypeError`, as for `open_dir`.

## Paths

- Paths beneath a handle are relative and `/`-separated, resolved as `openat2` with `RESOLVE_BENEATH` does.
  An absolute path or `..` above the handle fails with `outside_root`,
  and so does an absolute symlink, or a relative one whose target climbs above the handle,
  even when either would land back inside.
- A path's own `..` segments resolve lexically, before symlinks, so `link/..` is the handle's directory.
  The runtime normalizes them the same way before it calls the kernel, which would resolve them physically.
- A trailing `/` means a directory, as in the kernel:
  - `stat('a.txt/')` is `not_a_directory`, and so is a symlink whose target passes through a file (`a.txt/`, `a.txt/..`).
  - An op that makes a file, `write('new.txt/')`, `open_write`'s but with `create: false`, or `copy`'s without `recursive`,
    is `is_a_directory` whatever the name holds, once the way to it resolves and before a final symlink is followed,
    as the kernel's creating `open` is; an atomic `write` once the handle's directory is found.
  - A recursive `copy` to `link/` follows the link whatever its source or `follow`, a dangling symlink included.
  - `remove('link/')` and `rename('link/', …)` refuse a symlink with `not_a_directory` rather than act on what it points at.
- `remove` and `rename` act on a final symlink itself, never on what it points at,
  so a recursive `remove` of a link to a directory takes away the link and leaves the directory whole,
  and `rename` moves a link, or replaces one at its destination as it would a file, leaving each target as it was.
- `remove` and `rename` refuse the handle's own directory (`''`, `'.'`) with `io_error`;
  its parent's handle removes it.

## Errors

- Errors are `FsError`, typed by `kind`: `not_found`, `already_exists`, `permission_denied`,
  `not_a_directory`, `is_a_directory`, `not_empty`, `outside_root`, `not_granted`, `no_space`, `io_error`.
  - `no_space` is a filesystem with no space left (`ENOSPC`), so a caller can tell a full disk from another failure;
    a quota reached (`EDQUOT`) is `io_error`.
  - `not_granted` is a reach outside what the run granted, refused at the call whether or not anything is there,
    so it reveals nothing outside the grants. Only the runtime's builtin module throws it, since the Node module checks no grant.
- An error's `path` is the absolute path the op was asked for, or for `outside_root` the path as given
  (and for a `not_granted` from `fs.temp_dir` the prefix),
  never a path a symlink led to.
- Each op's one expected failure returns a value instead of throwing:
  - `stat` returns `null`, `exists` returns `false`, `read_if_exists` and `read_text_if_exists` return `null`,
    and `remove({missing_ok})` and `mkdir({exists_ok})` return;
  - `write({create_new: true})` and `symlink` return `'exists'`, `create_new` for any entry, a symlink that dangles, loops, or leads out included, never followed.

  Any other failure still throws, so a permission error is never read as a missing file,
  and a path through a file (`f.txt/x`) is `not_a_directory`, not missing, sync and async alike.
- Match an `FsError` with `is_fs_error(error, kind?)`, which also recognizes one from another copy of Gro.
  It and `FsError` live in `@fuzdev/gro/fs_error.ts`, apart from the host module,
  so code that only makes or matches an error imports no capability.
  On gro that's a builtin module that grants nothing, so the builtin `fs` and every importer share one `FsError` class.
  `is_own_fs_error` is internal, the brand check Gro's own fs ops classify with, exported only because the class's brand lives in that module.
- What a handle may do still tells what it reaches. A handle that only writes learns, from how its writes end:
  - whether a name beneath it exists (`create_new`'s `'exists'`, `mkdir`'s `already_exists`, a `remove` or `rename` of nothing);
  - what kind it is (`is_a_directory`, `not_a_directory`, a trailing `/`, a symlink as `io_error`, or with `follow: true` one leading out as `outside_root`, a FIFO or device as `io_error`);
  - whether a directory holds anything (`not_empty`), and whether the process may change an entry (`permission_denied`);
  - where another filesystem or mount begins (a `rename`'s `io_error`);
  - on gro, by the rule a `remove` or `rename` keeps ([below](#remove-rename-and-copy)), which directories beneath it are the run's.

## Reading and listing

- `stat`'s record holds `kind`, `size`, `mtime_ms`, `mode`, and `nlink`, the entry's count of hard links,
  so a check can refuse a file another name could change.
- `stat_sync`, `exists_sync`, and `read_text_sync` are the sync ops, for hot build paths.
- `list` yields a directory's entries sorted by name, comparing the names' UTF-8 bytes
  (code point order, never a locale's, and not JS's default sort, which compares UTF-16 code units and puts an astral name before U+E000 to U+FFFF),
  so a listing is in one order on every filesystem and both runtimes.
  It reads the whole directory before yielding the first entry, holding every name in memory.
  A name that isn't UTF-8 fails the listing with `io_error` before any entry, so where it would sort never shows.

## Links, times, and modes

- A symlink's target is data, and following it is what's confined.
  A handle follows a link, its own or anyone's, only when the target is relative and stays beneath it.
- An op that writes a file's contents acts on the entry its path names: `write`, `open_write`, and `copy` at `to`
  refuse a final symlink with `io_error` unless `follow: true`, so none replaces what a file its path doesn't name holds.
  `create_new` and `atomic` never follow one, whatever `follow` says. A symlink earlier in the path is followed either way,
  and so is the one a read names, or `copy`'s `from`. A dangling symlink that a recursive `copy` copies as the link replaces one at `to`.
- `dir.symlink(path, target)` stores any target verbatim, relative, absolute, or dangling, never resolving it.
  It takes the path first, like every handle op, and returns `'created'`,
  or `'exists'` for any entry already at the path, a dangling link included, left untouched.
  The kernel's `EEXIST` decides, so of two racing calls one creates and the other gets `'exists'`.
  A path ending in `/`, `/.`, or `/..` and a target that's empty, holds a NUL byte, or isn't well-formed Unicode are a `TypeError`,
  but a path that resolves to the handle's own directory (`''`, `'.'`, `'d/..'`) is an existing entry, so `'exists'`, while that directory is there; once it's gone or replaced, `symlink` fails as the handle's other ops do.
- `dir.read_link(path)` returns a target as stored, never following the link, so reading it reaches nothing.
  An entry that isn't a link is `io_error`, as is a target that isn't UTF-8.
- `dir.set_times(path, {mtime_ms, atime_ms?}, {follow?})` sets the times in milliseconds, as `stat`'s `mtime_ms`,
  `atime_ms` defaulting to `mtime_ms`, and "now" is the caller's `Date.now()`.
  A time is a finite number from `0` to `8.64e15`, else a `TypeError`, and the filesystem may clamp a time beyond its own range.
  On the Node implementation an integer can come back from `stat` a fraction of a microsecond off in some spans, and more past 2242 ([below](#the-node-implementations-gaps)).
  It follows a final symlink, confined, unless `follow` is `false`, which sets the link's own times.
  The run's box allows both, inside the mode and time gap it states ([box](box.md#seccomp));
  refusing `follow: false` there is [designed](#designed).
- `dir.set_mode(path, mode)` sets the permission bits, an integer from `0` to `0o777`, else a `TypeError`:
  absolute, never symbolic or a string, and never a setuid, setgid, or sticky bit.
  It follows a final symlink, confined, since Linux has no mode for a link.
  `write`'s and `mkdir`'s `mode` take the same bits, an integer from `0` to `0o7777` masked to `0o777`, before the umask applies;
  `mkdir`'s goes to each directory it makes, `recursive` included, and one already there keeps its own.

## Open files and syncing

- `dir.open_read(path, {follow?})` opens a regular file to read, an `FsReadFile`,
  and `dir.open_write(path, {create?, append?, mode?, follow?})` one to write, an `FsWriteFile`.
  Each holds the file opened, wherever its names go, until `close()` or `await using` closes it.
  An open is judged as the whole-file op it stands for, `open_read` as a read of its path and `open_write` as a write,
  and a file's methods then judge nothing: the open file is what they reach.
- A read file has `read(buffer)`, one read of the kernel's into a `Uint8Array`, resolving with how many bytes it read, `0` at the end;
  `read_all({max_bytes?})`, the rest of the file within `max_bytes`, `2 ** 31 - 1` by default; and `stat()`.
  A read into a view of a detached, shared, or resizable buffer is a `TypeError`.
- A written file has `write(data)`, all of a string as UTF-8 or a `Uint8Array`'s bytes;
  `sync()`, which flushes what was written to storage; and `stat()`.
- `open_write` makes the file when missing, `create: false` opens only one there and `create: 'new'` only makes one, `already_exists` for any entry there.
  It empties the file as it opens unless `append`, which lands each write at its end.
  It refuses a final symlink with `io_error` unless `follow: true`, so it never empties a file its path doesn't name,
  and `create: 'new'` never follows one, as `write` and `copy` refuse one ([links](#links-times-and-modes)). `open_read` follows one unless `follow: false`.
- `stat()` reads the file opened, so a check on the descriptor and the read after it are of one file:
  `open_read(path, {follow: false})`, then `stat()` for its `kind`, `mode`, `size`, and `nlink`, then `read_all({max_bytes})` reads a secret
  no name swapped in between can stand in for.
- Calls on one file run in the order they're made, awaited or not, `close()` after the ones before it.
  A file closed is closed once, and every method but `close` called after is `io_error`;
  one collected open is closed then, a backstop, never a way to rely on.
  A failure `close` reports rejects with `FsError` on Node and is dropped on the runtime.
- `dir.sync()` flushes the handle's own directory to storage (`fsync`), so the entries made, renamed, or removed in it outlast a crash;
  a directory beneath syncs through the handle `dir()` makes on it.
  It changes no entry, and the kernel syncs a directory only through a read open of it, so it takes the handle's read, never its write.
  So a file renamed into place outlasts a crash once its directory is synced too: `file.sync()`, `close()`, `dir.rename(...)`, `dir.sync()`.

The module's TSDoc has each op's contract.

## On gro

On gro, `@fuzdev/gro/fs.ts` is a builtin module with the Node module's members, every one built, each of the same `length`, its records and functions frozen.
How each part is built is in the module docs of `crates/gro_runtime/src/host/fs.rs` and its children.

It needs the `fs` grant, which `gro run` and `gro <command>` give the project's own modules, and `-A` every module.
A package the [policy file](authority.md#the-policy-files-rules) accepts `fs` gets a namespace of its own, reaching only the directories its entry names, where the run reaches them.

### Roots

- The run's roots are the directories it reads or writes, opened the first time the run imports `fs`:
  - the entry's [project root](glossary.md#project-root), read with no flag, so `fs.project` is that directory, never the working directory;
  - each directory `--allow-read=` and `--allow-write=` grant ([run](run.md#the-grant-flags)), and under `gro <command>` its closure's too;
  - each directory `fs.temp_dir` makes, with `--allow-temp` or `-A`, joining as the run goes;
  - where the project's `node_modules` is a symlink the run's box follows to another checkout's, a read-only root there, under the link's own path,
    so a read through it isn't refused as a symlink leaving the project ([box](box.md#a-linked-node_modules));
  - under `-A`, `/`, read and written.
- An entry in no project (no `package.json` at or above it, short of a world-writable directory, but [type markers](glossary.md#type-marker)) has its own directory as its root,
  read and written only as a flag naming it grants (`--allow-read=.` from it), a refusal there hinting that flag.
- A flag's directory is the one its path named as the run started:
  one replaced at its real path or gone from it by the first import fails every op through it with `io_error`, its cause saying which,
  and a flag's symlink pointed elsewhere since still names the directory it named.
- Each root reads and writes what its flags grant, joined with what every root holding its directory does,
  so a directory written inside the project is read too, and the paths that name one real directory are one root, its grants joined.
  A directory only written is read by no read op, though `fs.open_dir`, `dir()`, and a handle's `path` still tell what's there,
  and, a handle's `path` being its real path, where a directory symlink in it leads.

### Scopes

- A handle carries a scope, whether it reads and whether it writes, and what an op may do is never read from the run's roots.
  `fs.open_dir` and `fs.project` give a handle its root's scope, `dir()` keeps its receiver's (an `FsReadDir`'s writing nothing),
  and `readonly()` drops the write. Nothing widens a scope, so `fs.project.dir('out')` writes nothing even when `out` is granted:
  a program writes a granted directory through a handle `fs.open_dir` makes on it.
- A package's handles take the scope its accepted directories have there instead, and act as the package wherever they go;
  its `dir()` on a handle above every one of them reaches none outside them ([the policy file](authority.md#the-policy-files-rules)).
- A read op (`stat`, `exists`, the reads, `read_link`, `list`, and `sync`, whose kernel call opens the directory to read) through a handle that doesn't read is `not_granted`, after its path is checked and before anything is looked up.
  So is a write op through one that doesn't write, after its paths are checked, and a built one's other arguments; `set_times`, `set_mode`, and `symlink` each write.
  A `copy` reads its `from`, so a handle that doesn't read is refused it naming `from`, before the write is judged.
- `dir()` and `readonly()` work on any handle, so a handle that only writes still narrows to a subdirectory.

### open_dir and real_path

- `fs.open_dir` and `fs.real_path` take an absolute path inside a root, `fs.real_path` only a root that reads.
  One outside every root is `not_granted`, also when nothing is there.
  A `not_granted` is listed and fails the run, caught or not, as `env`'s does ([run](run.md#a-refusal-fails-the-run) has the hints it prints).
- **A `..`** resolves as Node's `realpath` resolves it, after the symlink before it:
  `link/..` is the parent of `link`'s target, `missing/..` and `a.txt/..` fail as they do on Node,
  and a path that climbs above a root and back in reaches what Node's does.
  The symlinks before each `..` are counted apart, so a path with more than Linux's 40 across its `..`s resolves where Node's is a loop (`io_error`).
- **A symlink** is followed when its target is relative and stays within the root.
  An absolute one is `not_granted`, even to a path inside its root, and so is a relative one whose target climbs above its root, even back into it, both of which Node follows.
  The target opened by its own path is reached when a root holds it;
  a grant of the target's directory alone never lets the path through the link, since a root holds a path by its text, not by where a link leads.
- **A root is matched** by its real path and by each path it was granted as (but one holding a `..`),
  so `--allow-read=$HOME/.claude` holds the paths beneath it under a symlinked home directory.
  The project's root is matched by its real path only, unless a flag names it too, so a path that reaches it through a symlink outside it is `not_granted` where Node opens it.
  A directory granted inside another refuses nothing the other reached.
- A root at `/`, `-A`'s or a flag's naming `/`, resolves an absolute symlink and a `..` at `/` as the kernel does, so `fs.real_path` and `fs.open_dir` reach what Node's do.

### remove, rename, and copy

- A `remove` or a `rename` never removes or moves a root's directory, the project's included, or a directory holding one,
  whatever the run grants, `-A` included: it's `io_error`, its cause saying so, before anything is removed or moved, where Node does it.
  A rename's destination is held so too, since a rename over an empty directory replaces it.
  An end is judged by its real path, so no spelling, a symlink on the way among them, reaches around the rule.
- A `rename` that would move an entry where the deepest root holding the destination grants what the source's doesn't is `io_error` too, where Node moves it:
  with `--allow-write=/o --allow-read=/o/r`, a handle on `/o` writes but doesn't read, and moving `secret.txt` to `r/secret.txt` would let the run read it.
  A move to where the grants allow less, or the same, is a move.
- Both rules are judged before the kernel acts, so a `rename` of nothing that breaks one is this `io_error` too, where Node's is `not_found`.
- A `copy` needs neither rule. It never removes or replaces a directory, so a root's stays where it is.
  And it's a read and a write through one handle, which must do both:
  a handle on `/o` that writes but doesn't read is refused its read of `secret.txt`,
  and a handle that reads and writes can always copy by a `read` and a `write`.

### Errors, timing, and what isn't held

- An op's error has the Node module's `kind` and `path` and the message `kind: path`.
  Its `cause`, when the OS said something, is an `Error` with the OS's words, which differ from Node's.
- An async op makes its calls inline and returns a promise already settled.
  So `Promise.all` over many ops gets no parallelism, a slow filesystem blocks timers and other work for the op's length,
  and a loop of awaited ops runs on microtasks alone, never returning to the event loop, so a timer waits for the whole loop.
- `fs` keeps no [deny overlays](glossary.md#deny-overlays) ([designed](#designed)),
  so a program can read the project's `.env` files and any file inside a directory the run reads,
  and write under `.git` and `node_modules` inside a directory it writes.
  In a run of `gro <command>` or a `gro run` in its box, the box refuses such a write to the project's own `.git` and `node_modules` at the kernel, outside the command's [tool directories](glossary.md#tool-directory) and what a grant flag names,
  as an `FsError` of kind `permission_denied` whose cause names where the box lets the command write and what stays read-only
  ([box](box.md#when-a-command-hits-a-wall)), and leaves the `.env` files readable.
- A kernel below Linux 5.6, which lacks `openat2`, fails every op alike with a plain `Error`.

[Case by case](#case-by-case) has the rest, op by op: the reads and what they resolve with, a listing, options given through a getter or a proxy,
`write` with `atomic`, the order and errors of `rename` and `copy`, `copy`'s modes and `recursive`, and `fs.temp_dir`'s directory.

## Search

`fs_search` (`@fuzdev/gro/fs_search.ts`) is library code over a handle,
finding the files beneath a directory through `list`, recursively.
A symlink is a result like a file, never followed, its `kind` telling them apart,
and a missing directory finds nothing.
Its results are sorted by path segment by segment, each compared by code point, the order of its UTF-8 bytes:
`list`'s order taken depth-first, so a directory's files come where `list` puts the directory (`a/z.ts` before `a-b.ts`),
and a search lists in one order on every machine whatever its locale; `sort: false` leaves them in the order found:
each directory's entries in `list`'s order, but sibling directories are searched concurrently,
so the order across directories isn't fixed.
It's a module of Gro's library, not a builtin, so gro loads it from its own copy of Gro's library, granted nothing
([resolver](resolver.md#gros-library)):
it reaches only the handle it's given, through `stat` and `list`.
Gro's own sweeps, like `gro format`'s, act on regular files only and skip a symlink, as tsv's walk does.

## Invariants

The fs module keeps these in the Node implementation, and the runtime's builtin module keeps them too, making its confinement decisions natively ([native requirements](host_modules.md#native-requirements)):

- Handles come only from `fs` and other handles.
  Each constructor checks a key only the module holds, so a handle's `constructor` makes nothing.
- A handle's state lives in private fields, and every op reads it from there,
  so an op called on a borrowed receiver, any object but a handle, throws `TypeError`.
- Handles, their prototypes and the methods on them, `fs` and its functions, and `FsError` with its prototype are frozen,
  so no holder of a handle leaves a value on a method another holder calls,
  and so is `list`'s own `prototype`, from which every listing's iterator inherits.
  Handles, `fs`, an `FsPaths`, and the opened paths it returns are null-prototype,
  so none of them is thenable, even with a polluted `Object.prototype.then`.
- `remove` and `rename` refuse the handle's own directory.
- A path's `..` segments resolve lexically, before any symlink, and never climb above the handle.
  A path is a string without a NUL byte or a lone surrogate, which would encode as U+FFFD
  and name a different entry than it spells, else a `TypeError`.
- An absolute symlink is `outside_root`, and so is a relative one that climbs above the handle,
  even when it would land back inside. A component a path passes through must be a directory.
- `fs.temp_dir` takes only a string prefix, so no `toString` of the caller's names the directory.
- `set_mode` refuses a mode outside `0..0o777`, and `write`, `open_write`, and `mkdir` mask their `mode` to `0o777`,
  so no op sets a setuid, setgid, or sticky bit.
- `set_times` reads each time once and refuses anything but a finite number from `0` to `8.64e15`,
  so no value becomes "now" or "unchanged" on the way to the kernel.
- `symlink` checks its target as a path is checked, a non-empty string without a NUL byte or a lone surrogate,
  and never resolves it, so creating a link reaches nothing beyond its parent directory.

## The Node implementation's gaps

Beside [those every host module shares](host_modules.md#the-node-implementations-gaps):

- Confinement is a check, then an open: a path is walked beneath the handle's directory,
  reading each symlink, then the op runs. A symlink swapped in between escapes, since Node has no `openat2`.
  A recursive `remove` hands the whole tree to Node, and a recursive `copy` takes it entry by entry, both by path.
  `read_link`, `set_times`, `set_mode`, and `symlink` run by path too, so a swap retimes, rechmods,
  reads, or links through what the swapped-in link leads to.
- The walk that follows a path's symlinks is synchronous, in the async ops too, so it blocks the event loop for those lookups,
  on a network or FUSE filesystem for however long the server takes.
- `set_times` hands Node seconds as a double, which libuv truncates to a step:
  a microsecond on libuv 1.51 (Node 24.14), a nanosecond on 1.52.1 (Node 26.13),
  and the implementation treats any libuv below 1.52 as the microsecond step.
  The seconds aim half a step past the time, so the truncation lands on the step nearest it
  wherever the double's spacing is finer than the step.
  On the microsecond step an integer millisecond is stored exactly through 2242
  (`2 ** 33` seconds), and any other time within a microsecond.
  On the nanosecond step a time is stored within half the double's spacing, plus half a nanosecond:
  exactly before 1970-04-08, within 119ns from 2004 to 2038, 238ns to 2106, and 477ns to 2242.
  `stat` shows an integer millisecond exactly but where the seconds' double is coarser than the milliseconds',
  from each power of two seconds to the next power of two milliseconds,
  such as 2004-01-10 to 2004-11-03 and 2038-01-19 to 2039-09-07,
  where about half come back one step of their own double off,
  and from 1970-04-08 to 1972-02-16, where some come back a nanosecond or a few off.
  Past 2242 the double itself is the limit on either step.
  The runtime's builtin module stores a time to the nearest nanosecond.
- Intrinsics stay pollutable. Code that patches `String.prototype`, `Array.prototype`, `Promise`,
  `Error`, `TextDecoder`, or `Reflect` after the module loads runs inside its ops,
  and the module refuses only a path component forged with a `/` in it, as `outside_root`, and calls the Node functions it copied at load,
  so `syncBuiltinESMExports` can't rebind them.
- A handle opened on `/proc` follows its magic links (`/proc/self/fd/1`, `/proc/self/root`),
  which the kernel resolves without a path the walk can check.
- `open_read`, `open_write`, and `write` confine the path, then open it, with `O_NOFOLLOW` where a final symlink isn't followed,
  so a symlink swapped in on the way between escapes as any op's does; the file held from then on is the one opened.
  A `copy` reads the entry at `to`, then opens it by its path, so a symlink swapped in at `to` between is written through.
  A file collected open is closed through a `FinalizationRegistry` holding Node's handle, so Node never closes one itself and warns.
  A `read` waits for the calls made before it, so its buffer can be detached first, a `TypeError`,
  where the runtime's has already filled it.
- `fs.open_dir` and `fs.real_path` take any absolute path, checked against no grant,
  so no op throws `not_granted`, which the runtime's throws for a reach outside the run's grants.

## Case by case

The runtime's, op by op.

- `fs.real_path` returns a path inside its root; an entry that left the root while it was opened is `io_error`.
- `stat` works on any entry, a FIFO or a socket among them, and never waits.
- A read never waits on its file, and refuses anything but a regular file before a byte is read:
  a directory is `is_a_directory`, as on Node, and a FIFO, a socket, or a device is `io_error`,
  where the Node module waits on a FIFO until a writer closes it, `process.exit` included, and reads a device like `/dev/zero` without end.
  A regular file is read to its end, never trusting the size it reports to end it (a `/proc` file reports 0),
  and one longer than `2 ** 31 - 1` bytes, the most Node's `readFile` reads, or that reports more, is `io_error`,
  a size past it refused before a byte is read, as on Node.
- `read` and `read_if_exists` resolve with a `Uint8Array` of a plain `ArrayBuffer` of its own, which the program owns.
  A read whose bytes can't be allocated, V8's buffer after collecting all it can or the bytes `read_text` decodes, rejects with `io_error`,
  and so does an open file's `read_all`,
  its cause Node's message, as the Node module's cause is Node's `RangeError` (`ERR_MEMORY_ALLOCATION_FAILED`).
  A decoded string past the heap's room ends the process as out of memory, as Node's does.
  `read_text` decodes as Node's does: each malformed sequence a U+FFFD, a BOM kept.
  As a promise fulfilled with any object does, the bytes' promise looks their `then` up through the realm's prototypes,
  so a `then` a program put on `Object.prototype` runs there, as on Node.
- `list` returns its listing at once and reads nothing, as the Node module's async generator does:
  the first `next()` checks the receiver and the path, reads the whole directory, and sorts it,
  so a missing directory, a path that's no string, or a borrowed receiver rejects that `next()`, never the call.
  A listing holds no open directory, only its entries, so one abandoned, returned from, or thrown into leaves nothing to close.
  A failure ends the listing, as `return` and `throw` do, and every later `next()` is done.
- A listing is a frozen handle of the host's with `next`, `return`, `throw`, and `[Symbol.asyncIterator]`, TypeScript's `AsyncIterableIterator`,
  not an async generator: its results have a null prototype, as `stat`'s record does, its `next` declares no argument,
  and `return(value)` settles with `value` as given, never awaiting it, so a rejected promise given to it is left unhandled, which fails the run. Its entries are plain objects, as on Node.
- `stat` resolves with a null-prototype record, where the Node module's is a plain object.
- An option given through a getter or a proxy is a `TypeError`, since an op runs no code of a caller's,
  and so is a time of `set_times`' given so; `times` that isn't an object reads no time, a `TypeError` naming `mtime_ms`, where the Node module's message is the engine's.
- `write` takes a string, written as UTF-8 with each lone surrogate a U+FFFD, or a `Uint8Array`, else a `TypeError`, as on Node.
  A view of a detached buffer is a `TypeError` too, and a view is copied when `write` is called, so a later change to its buffer doesn't reach the file.
  With `follow: true` it follows a final symlink beneath the handle, as on Node, a dangling one making its target,
  and it never waits on its target, refusing anything but a regular file:
  a directory is `is_a_directory`, as on Node, and a FIFO or a device is `io_error`, where the Node module waits on a FIFO's reader and writes to a device.
  The file is emptied as it opens, before the write, so a write that fails can leave it empty or short, as Node's `writeFile` can, but for one with `atomic`.
- `write` with `atomic` replaces a file whole or not at all, the same on Node and on gro:
  a fresh file beside it, named `.`, the name cut to 200 bytes, `.`, six random letters or digits, and `.tmp`, made exclusively with no symlink followed, is written, flushed to storage, and renamed over it,
  then the directory is flushed, so a reader, and the file after a crash, sees the old contents or the new. A step that fails removes the fresh file, best effort.
  The new file has `mode` (less the umask) where it's given, else the bits of the file it replaces, set as they are, so a `0o600` file stays one.
  The fresh file is made with those bits, or narrower by the umask, so it's never wider than the bits it ends with, even for a moment.
  The directory is opened for its flush first, so a directory that can't be read fails before anything is made, and only the flush's own I/O error can follow the rename.
  The path's entry is a regular file or nothing: a final symlink is `io_error`, never followed nor replaced, a directory `is_a_directory`, and a FIFO, a socket, or a device `io_error`, never opened.
  The rename replaces the name alone, so a hard link's other names keep the old contents, and the new file is the process's, its owner and group, with none of the old one's ACLs or extended attributes. With `create_new`, it's a `TypeError`.
  The fresh file is a new entry in the file's directory, so in the run's box a file at the project's top level can't be replaced so:
  it fails `permission_denied`, as a new top-level entry does ([box](box.md)), and a file in a directory beneath it, or in one a flag names, can.
- `mkdir` with `recursive` makes each missing directory by its name, passing only a directory, a symlink to one followed,
  so a dangling symlink on the way is `not_a_directory`, where the Node module's confinement makes the path the link names.
- A recursive `remove` removes a symlink inside the tree, never following it, and its error names the path removed, never an entry inside it; a tree deeper than the process may hold descriptors open fails with `io_error`, where Node's removes it.
  A mount inside the tree is emptied as any directory is.
- A `rename` takes the way to `from`, then the way to `to`, then the entries, and a `copy` opens `from` before the way to `to`, the kernel's order,
  so where both ends are refused the error is the source's, a missing source of a `rename` found after the way to `to`, as on Node.
  A `rename` from a directory the run can't search is `permission_denied` naming `from`, as the kernel's walk of the source's directory meets it first, when the destination's directory is missing, a directory, or a file named with no symlink on the way;
  a file reached through a symlink, or a non-directory before it, is `not_a_directory` naming `from`, and any other failure on the way to it, a loop among them, names `to`, as Node's confinement of the destination refuses first.
- A `rename` the kernel refuses between two directories (`EXDEV`, which two mounts make, and so can a sandbox the process inherited) is `io_error`, its cause the kernel's words, where Node's is the same kind.
  Of a missing entry or a non-directory, which could be either end's, the error names the destination when the source is there and the source when it isn't, as on Node;
  any other failure names the source, the kernel's refusal of the move at the destination included, but one opening the destination's directory, or reading its real path where the rule for a root's directory judges it, which names the destination.
  The cause of a failure the OS reports, `EXDEV`'s included, names both ends before the OS's words, `<from> -> <to>: …`, where Node's cause is `<from> -> <to>` with the OS's error as its own cause;
  a path leaving the handle is `outside_root` with its own cause, as on Node.
- `copy` opens both ends beneath the handle, a final symlink at `from` followed and one at `to` only with `follow: true`, and copies a regular file only, never waiting:
  a FIFO, a socket, or a device at either end, or inside a tree, is `io_error`, on Node too, refused by its kind before it's opened.
  A file it makes or writes over takes its source's permission bits less the setuid, setgid, and sticky bits, as `write`'s mode does, on Node too, and a directory it makes takes them once its entries are in.
  Until then, and when the copy fails, on Node too, that directory has all its owner's bits, and none for anyone else that its source lacks.
  No copy takes its source's owner or group, on Node too: a file it makes gets them as any file the process makes, so the directory's group in a setgid one, and one it writes over keeps its own.
  A copy that fails after it opens `to`, on Node too, leaves that file emptied or part written, or as it was when the process can't set its bits.
  With `recursive`, a tree is copied entry by entry, on Node too: a missing parent of `to` made, a directory merged into one there,
  a symlink copied as the link, an entry over a directory or a directory over a file refused `io_error`, and a tree into itself refused, by real paths.
  A tree that meets itself through a mount is refused `io_error` where it does, by device and inode, before it copies a directory it's filling or fills one it's copying, and what it copied until then stays.
  One directory of the tree mounted at another's copy isn't refused, and its files can be overwritten.
  A file at `from` is copied as without `recursive`, written in place over a file, so a file held open sees it, while a file inside the tree is made anew over what's there, removed once the source's file is open, so a copy that then can't make the new one, as with no descriptor left, leaves nothing there;
  a dangling symlink at `from` is copied as the link, over a symlink at `to` too;
  and a file copied with `recursive` and `follow: true` to a dangling symlink makes the link's target, or is `not_found` when the target's parent is missing.
  Its error names `from` or `to`, never an entry inside, as on Node: a missing entry or a non-directory, which could be either end's, names `to` when `from` is there, else `from`;
  any other failure on the way to `to`, a path leaving the handle, a loop, a name too long, or a directory it can't search, names `to`,
  the way ending at `to`'s directory without `recursive` when a `/` follows `to` and for a dangling symlink at `from` when none does,
  and at `to` itself, a symlink there kept, where the copy wasn't asked to follow one, which it then refuses, naming `to`;
  any other failure names `from`, any other refusal at `to` included;
  its cause names both ends as a `rename`'s does.
- `set_times` and `set_mode` act on the entry a final symlink leads to beneath the handle, opened as a path and changed through it, never by a path the kernel resolves again;
  `set_times` with `follow: false` acts on the link itself, in the run's box too, which allows it ([designed](#designed) has its refusal).
  `set_times` sets a time to the nearest nanosecond, where Node passes seconds as a double its libuv truncates ([the gaps](#the-node-implementations-gaps)).
  `set_mode` on a root's own directory changes its bits and nothing of the roots, as on Node.
- `symlink` makes its link by its name in the parent opened beneath the handle, never following it.
- `fs.temp_dir` needs `--allow-temp` (or `-A`): without it it's `not_granted`, listed, naming the prefix, never the temporary directory, with a hint naming the flag.
  In the run's kernel box `TMPDIR` names the run's private directory under the OS's temporary directory, so its directories are made there, and a later run sweeps one never disposed of once the run is gone.
  The temporary directory is `TMPDIR`, `TMP`, or `TEMP`, the first set and not empty, else `/tmp`, as Node's `os.tmpdir()` names it, read as the run starts, and only when the run grants it,
  a relative one resolved against the working directory, so an error names it absolute, by its real path, where Node's names it as given.
  It's held to its real path then (where it can't be resolved then, to its path with its `.` and `..` resolved by their text):
  a symlink on that path, at its last name or before it, as a run that writes there can make one since, is `io_error`, never followed, where Node follows it.
  Its directory is made beneath a descriptor on the temporary directory, by a name of the prefix and six random letters or digits from the OS's random source, mode `0o700`, as `mkdtemp`'s,
  and is a root the run reads and writes, which the rule keeping a root's directory in place keeps where it is.
  Disposing of the handle (`await using`, or its `[Symbol.asyncDispose]()`) removes the directory and everything in it beneath the root's own descriptor, then retires the root:
  every op through a handle on it or beneath it is `io_error` after, where the Node module's finds nothing there (`exists` false, `stat` null, the rest `not_found`),
  its path is no root, and disposing again does nothing, as Node's forced `rm` does.
  A disposal that fails rejects with an `FsError` naming the directory, as on Node, and keeps the root, so a later one can try again.
  A directory never disposed of stays after the run, as on Node.

## Designed

- Refuse, in the remove ops themselves, to remove `$HOME` and the working directory, each resolved by the host
  as the run starts, as the roots' rule already refuses the project's directory. The read grant on `$HOME`
  that an `FsRemovablePaths`' guard takes on gro goes only once its boundary stops resolving `$HOME` itself.
- Bound `set_times` and `chmod` in the run's box. Landlock gates neither at any ABI, and the box allows both
  ([box](box.md#seccomp)), so code that escapes V8 can retime and rechmod any file your user owns that it can name, one it can't open included.
  The descriptor forms (`utimensat(fd, NULL, …)` and `fchmod(fd)`) are ones seccomp could pin, but the built ops pass a path through `/proc/self/fd`,
  since `fchmod` can't reach a file whose mode denies its owner an open. Mounting everything but the write roots read-only in the box would bound every form, where user namespaces are allowed.
- Refuse `set_times` with `follow: false` in the run's box with `permission_denied`, unless that mount bounds it.
  A link's own times take `utimensat` on a name in the link's parent, which seccomp can't read, so nothing pins that form to the handle.
  Refusing it closes nothing until the box pins `utimensat` to the descriptor form and refuses `utime`, `utimes`, and `futimesat`.
- Refuse reads of `.env*` and credential files and writes under `.git` and `node_modules`, the [deny overlays](glossary.md#deny-overlays), which `-A` lifts.
- Refuse a read that reaches a denied file through another name (a hard link), by the rule [box](box.md#open) settles on.
