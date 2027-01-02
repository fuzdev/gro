# host modules

> the imports that reach the OS, `fs`, `spawn`, `net`, `watch`, and the process modules (`env`, `args`, `exit`,
> `stdin`, `stdout`, `stderr`, `cwd`, `pid`, `runtime_version`), and `blake3` and `tsv`, which reach nothing:
> how to import them, hand them down, and what the Node implementation does and doesn't guarantee

Host modules are Gro's own modules under `@fuzdev/gro/*`.
Each is an import, so what a module can reach shows in its imports.
To give other code less, hand it a narrower handle:

```ts
import {fs} from '@fuzdev/gro/fs.ts';
import {env} from '@fuzdev/gro/env.ts';

const src = fs.project.dir('src').readonly(); // reads `src/`, and writes nothing
await use_library({src, env: env.narrow(['CI'])}); // the library imports neither module
```

> **status**: every host module exists as the Node implementation in Gro's npm package.
> On gro each is a [builtin module](glossary.md#builtin-module), resolved ahead of package lookup.
> [Native requirements](#native-requirements) and [designed](#designed) are about the runtime. The other sections describe the Node implementation, except where they say gro.

[fs](fs.md), [spawn](spawn.md), and [the process modules](process_modules.md) have pages of their own, and the rest are here.
[status](status.md) lists what's built, and [runtime](runtime.md) is the hub of the runtime's docs.

## The modules

Every host module is `@fuzdev/gro/<module>`.
This table is the reference for the grant each needs on gro, and a test holds it to the runtime's own.

| module               | what it reaches                         | on gro                 |
| -------------------- | --------------------------------------- | ------------------------- |
| `fs.ts`              | the filesystem, through handles         | built, the `fs` grant     |
| `spawn.ts`           | programs, as child processes            | built, the `spawn` grant  |
| `net.ts`             | the network, by host                    | built, the `net` grant    |
| `env.ts`             | the environment                         | built, the `env` grant    |
| `args.ts`            | the script's arguments                  | built, the `args` grant   |
| `exit.ts`            | how the run ends                        | built, the `exit` grant   |
| `stdin.ts`           | standard input                          | built, the `stdin` grant  |
| `stdout.ts`          | standard output                         | built, the `stdout` grant |
| `stderr.ts`          | standard error                          | built, the `stderr` grant |
| `cwd.ts`             | nothing: the working directory, a value | built, no grant           |
| `pid.ts`             | nothing: the process's id, a value      | built, no grant           |
| `runtime_version.ts` | nothing: the runtime's name, a value    | built, no grant           |
| `blake3.ts`          | nothing: BLAKE3 hashing over bytes      | built, no grant           |
| `tsv.ts`             | nothing: tsv's formatters and parses    | built, no grant           |
| `watch.ts`           | nothing but the directory handle it's passed | built, no grant |
| `env_error.ts`       | nothing: `env`'s error class            | built, no grant           |
| `fs_error.ts`        | nothing: `fs`'s error class             | built, no grant           |
| `spawn_error.ts`     | nothing: `spawn`'s error class          | built, no grant           |
| `net_error.ts`       | nothing: `net`'s error class            | built, no grant           |
| `stdio_error.ts`     | nothing: the streams' error class       | built, no grant           |

### Their errors

Each host module's errors are one class, exported by its error module with a guard.
An error has a `kind` and names a target: `FsError`'s `path`, `SpawnError`'s `program`, and the others' `target`.

```ts
import {is_fs_error} from '@fuzdev/gro/fs_error.ts';
import {format_error_detail} from '@fuzdev/gro/error_detail.ts';

try {
	await src.read_text('a.txt');
} catch (error) {
	if (is_fs_error(error, 'not_found')) console.error('no a.txt');
	else console.error(format_error_detail(error)); // the message and its chain of causes, on one line
}
```

The `message` is exactly `kind: target`, on both runtimes and every filesystem.
So a program that prints `message` prints the same text wherever it runs.
The constructor is `new XError(kind, target, options?)`, and takes no message.

What the OS or the module said of a failure is the error's `cause`:

- **The module has an explanation of its own.** The `cause` is a plain `Error` holding it,
  like `../x climbs above /p` for an `outside_root`, or `tool at /p/tool can't be read` for a `not_executable`.
  When the failure came from another error, that one is the explanation's own `cause`:
  Node's error, an abort's reason, or the `FsError` a spawn lookup met.
  For a launch that failed because no directory can be reached at its `cwd`, it's an explanation naming the directory.
- **The module has nothing to add.** The `cause` is the error the failure came from, unchanged, like an fs op's Node error or a stream's error.
- **There's nothing to say beyond the kind and target.** There's no `cause`, as for `env`'s `not_granted`, a walk's `not_found` or `not_a_directory`, and `watch.dir` on a missing directory.

To show a failure to a person, print the chain of causes too, as `format_error_detail` does.
It prints the message, then each cause's in parentheses, with control, separator, and format characters escaped (`@fuzdev/gro/escape_controls.ts`).

Gro prints the chain in its warnings, and when:

- a task fails, a task or genfile module fails to import, or a genfile fails
- a deploy's build fails
- an error goes uncaught
- a program can't be started, or a path can't be read

Where it prints a stack, the chain comes after it.

## net

```ts
import {net} from '@fuzdev/gro/net.ts';

const res = await net.fetch('https://api.example.com/items');

const api = net.narrow({hosts: ['api.example.com']}); // a handle limited to that host
const {fetch} = api; // the bare name, in one module
await use_library({fetch}); // any library taking an injected `fetch`
```

The network is an import rather than a global, and `net.fetch` is the only way to it from a handle.
There's no bare `fetch` export, so a module using the network shows `net` in its imports.

There's one exception. A module that starts a program reaches the loopback that program listens on without importing `net`.
It does so through the `SpawnChild`'s [`child.net`](spawn.md#a-childs-net), the same handle over fewer hosts, built on gro too.
The loopback is the run's own in gro's box, and the machine's on Node and under `gro run -A`.

What follows holds on both runtimes, except where it names one. [On gro](#net-on-gro) has the rest of gro's.

### Fetching

`net.fetch(input, init?)` takes what `fetch` takes, `string | URL | Request` and an init, and is assignable to `typeof globalThis.fetch`.

- It's an own frozen closure, so it destructures and hands down as a bare function, and a receiver can't change what it reaches.
- It builds one `Request` from the input, checks that object's URL, and sends from it.
  So a stateful `toString` can't differ between the check and the send.
- Only `http:` and `https:` are sent. `data:`, `blob:`, and every other scheme are `not_granted`, on the root handle too.
- The ports the Fetch standard blocks, like 25, are a `TypeError`, as from any `fetch`, whatever the handle allows.
- On Node, any `dispatcher` given in `init` or carried on a `Request` is replaced, so it can't send a request around the check.
  undici's versioned global dispatcher still runs every send, so a proxy from `setGlobalDispatcher` keeps working.

### Narrowing to hosts

`net.narrow({hosts})` is a handle limited to `hosts`. It only shrinks, as [`env.narrow`](process_modules.md) limits names.
An empty list reaches nothing.

What the root handle allows:

- On Node, every host, as the root `Env` allows every name.
- On gro, the hosts [`--allow-net=`](run.md#the-grant-flags) names.
  For a package it's those of them its entry in the [policy file](authority.md#the-policy-files-rules) holds too.

**A host** is `hostname`, any port, or `hostname:port`. It's normalized through `URL` (lowercase, IDNA, the IPv4 and IPv6 forms) with one trailing dot dropped.
So `example.com.` is `example.com`, and `127.1` is `127.0.0.1`.
A default port is compared as a number, so `example.com:443` covers `https://example.com/` and not `http://example.com/`.

**`*.example.com`** is every name under `example.com`, at any depth, and not `example.com` itself.
It's on any port or, as `*.example.com:443`, on one.
It narrows to a name or a longer `*.` under it, like `api.example.com` or `*.api.example.com`, and no name narrows to one.
Under a shared domain, like `*.github.io`, anyone can own a name.

**`*` alone** is every host, which only a handle on every host narrows to, and it joins with what's beside it.

- On gro that's every host at a public address. A local one, like `localhost:3000`, is reached only where it's named beside the `*`, and the handle narrowed reaches it.
  Under `--allow-net='*',localhost:3000`, `net.narrow({hosts: ['*']})` doesn't reach that port.
  Under `-A` a name beside the `*` is reached at any address.
- Node checks a hostname and not its address, so there `*` keeps out no local one.

**Any other `*`** is a `TypeError`: elsewhere in a host, like `a.*.com`, with a port, as `*:443`, or spelled another way, like `%2a`.
So is anything but a host, like a scheme, a path, userinfo, an empty port, or a `*.` before an address.
That `TypeError` repeats a host with a `*` out of place, and no other value, which could be a URL holding a credential.

### What a fetch rejects with

- **A refused host or scheme** is a `NetError` of kind `not_granted`.
  Its `target` is the scheme, or the host with its port. When `narrow` refuses a host given without a port, it's the host alone. It's never a whole URL, which can carry a token.
  Match one with `is_net_error(error, kind?)` from `@fuzdev/gro/net_error.ts`, apart from the host module, so matching one grants nothing and on gro takes no grant.
- **A network failure** stays a `TypeError`, as from any `fetch`.
  A server that says nothing for 300 seconds is one ([spawn](spawn.md#how-long-it-waits) has what's counted).
- **A request's URL that's invalid or holds credentials** is a `TypeError` that leaves the URL out, and so is an invalid `referrer`.
- **Any other fault in the input or `init`** has `Request`'s own error, which can repeat the value at fault, an invalid header value included.

### Redirects

Redirects are the escape a host check has to close, so a handle follows them itself.
It resolves each `Location` against its response, and checks it against the handle's hosts before anything is sent to it.
A refused host rejects with `not_granted`, its `cause` saying a redirect led there, and no request is sent to it.

A caller's `redirect: 'manual'` or `'error'` passes through unchanged, so a `manual` caller sees the response and decides.

Following does what `fetch` does on a redirect, compared against native follow case by case:

- `authorization`, `cookie`, and `proxy-authorization` are dropped when the origin changes. A `host` header the caller gives is never sent, on any request.
- A 301 or 302 POST, and any non-GET/HEAD 303, become GET, losing the body and its `content-*` headers.
- A 307 or 308 replays the body, its length kept. A body given as a stream is a `TypeError` on any status but 303.
- At most 20 redirects are followed.
- A missing `Location` returns the 3xx response as-is. An invalid one is a `TypeError`, as is one holding credentials.
- `signal`, `credentials`, `mode`, `cache`, and `referrer` carry across hops.
- The final response has its own `url`, and `redirected` is `true` on it and any `clone()` of it.

An `https` to `http` redirect follows on Node when the host is granted, as `fetch` does.
A grant is by host and port, not scheme, and the origin changing drops the credentials above.
gro's own `net.fetch` refuses one, a `TypeError`, since anyone on the way can read what it sends.

The module's TSDoc has each op's contract.

### `net` on gro

`--allow-net=` names the hosts the project's modules reach and says which addresses each is reached at ([run](run.md#the-grant-flags)), and `-A` grants every host at any address.
A package imports `net` only where the [policy file](authority.md#the-policy-file) accepts it, and reaches the hosts both its entry and the flag hold.
A refused address is `not_granted`, its `cause` saying what the name resolved to, like `a.example resolved to 10.0.0.5, a private address`.

**Who connects.** A boxed run opens no socket past its own loopback.
A second process of gro's, the [network helper](glossary.md#network-helper), looks each name up, checks the address, connects to that address, makes the TLS connection, and relays the bytes:

- Its check of the host and the address is a [boundary](glossary.md#boundary) against the run's code, an exploit of V8 among it, for every host and address the run isn't granted.
  It doesn't hold what the run says to a host it's granted: a run whose V8 is taken over can name another site in `Host` on a server the two share.
- Under `-A`, or with no box under `GRO_FALLBACK=all`, the run's own process connects by the same rules, which hold the run's JS and nothing past it.
- It looks names up in the hosts file and by DNS alone, so a name only another service answers, like some `.local` ones, fails to look up. In a run in no box a name resolves as the system resolves it.
- It isn't started again. A run whose helper ended goes on, and each fetch after rejects.
- Where `/etc/resolv.conf` is a file of its own rather than a link into `/run`, and something replaces it during a run, lookups fail until the run is started again.

**`localhost`** is the machine's loopback, not the run's own.
In a boxed run granted a program, a fetch that finds nothing listening on it says so in its `cause`: `failed to connect to localhost:3000 at 127.0.0.1: Connection refused (os error 111), on the machine's loopback, not the run's own`.
A server the run started is reached by [its child's `net`](spawn.md#a-childs-net).

**What a server that takes over the helper reaches.** The helper parses DNS answers and TLS, so a flaw there is what a hostile server would use, and its box, the kernel's, is what's left to hold it. It reaches:

- TCP to any address, your network's and the machine's own among them, on the ports the grant names and on 53, or on every port where a host is granted with none, as `'*'` is
- UDP to any address and port, which a lookup takes
- whether a path exists, with its size, owner, and times

It reads no file but the ones a lookup reads and the certificate authorities, writes nothing, starts no program, listens on nothing, and signals no process.
Naming a port, like `--allow-net=api.example.com:443`, narrows the first of these.

**Requests and responses** differ from Node's as [a child's `net`](spawn.md#a-childs-net) says, its 300-second waits, codings, headers, and what keeps a run open among them. Beyond those:

- A request has `accept: */*` and `accept-encoding: gzip, deflate, br` unless `headers` has its own, a `referer` when the program gives a `referrer`, and what the `cache` modes `no-store`, `reload`, and `no-cache` ask of caches on the way. gro keeps no cache.
- A stream given as a body gives `Uint8Array` chunks alone. A string or another view in one fails the fetch, where Node sends it.
- It's HTTP/1.1, over a connection of its own, and no proxy is used, whatever the environment names.
- A body that declares no length ends as the server closes. Over `https:` the server must close with TLS's `close_notify`, or the read rejects, since a cut would look the same.
- A whole read, like `text()` or `json()`, stops at 1 GiB. A stream has no limit.
- A 421 is given to the program and not retried, where the Fetch standard lets a client try again over a new connection.

**`https:`.** The server is known by its certificate, which must name the host asked for, be in date, and come from an authority in the system's bundle:

- Nothing turns that off or adds an authority: `SSL_CERT_FILE` and `NODE_EXTRA_CA_CERTS` aren't read.
- A certificate's `keyUsage` isn't checked, where Node refuses one that leaves out signing, and neither is whether it was revoked.
- A failure is a `TypeError` whose `cause` says what was wrong and has no `code`. On a machine with no bundle every `https:` fetch fails.
- It needs a CPU with AVX2, ADX, and AES-NI, and fails saying so on one without.

**Limits:**

- Looking up, connecting, and the TLS handshake have 10 seconds together. When a name has several addresses, the next is tried 250 ms after the last.
- A boxed run has at most 256 connections open, a body not read to its end holding one. The next fetch waits for one to end, and rejects when none has for 60 seconds.
  In a run in no box nothing caps them but the limit on open descriptors, which the program's files and children share.
- The helper ends with the run, so a run that exits while a request's last bytes are on the way can lose them. Await the response before exiting.

## watch

```ts
import {fs} from '@fuzdev/gro/fs.ts';
import {watch} from '@fuzdev/gro/watch.ts';

const crates = fs.project.dir('crates').readonly(); // watching needs only a read-only handle
await using watcher = await watch.dir(crates, {recursive: true}); // resolves once it's watching

for await (const event of watcher) {
	if (event.kind === 'rescan' || (event.kind !== 'delete' && event.path.endsWith('.rs'))) {
		await rebuild(); // events queue meanwhile, and debouncing is the caller's
	}
}
```

`watch.dir(dir, options?)` watches the directory an fs handle is on, and resolves once the watch is in place.
Nothing already there is reported, so a caller that needs the starting state reads it through the handle.

**The handle is the grant.** A read-only handle is enough, and nothing outside it is watched or reported:
a narrowed `dir.dir('sub')` sees nothing of its siblings.

**It rejects** with:

- the `FsError` listing the directory would throw (`not_found`, `not_a_directory`, `permission_denied`, `outside_root`, `io_error`)
- an `FsError` when the directory is removed or replaced before the watch is in place
- a `TypeError` when `dir` isn't a handle this copy of `fs` made, like a forged object or another copy's handle, as for `spawn`'s `cwd`

Errors are `FsError` from `@fuzdev/gro/fs_error.ts`, so watch has no error module of its own.

### Events

An event is `{kind: 'add' | 'update' | 'delete', path, is_directory}` or `{kind: 'rescan', path, error?}`.

- Its `path` is relative to the handle and `/`-separated, so it goes straight back to the handle's ops.
- `update` is a non-directory's contents or metadata changing. A directory's changes show as its entries' events.
- `rescan` says changes beneath `path` may have been missed, `''` for everything, so its state is to be read again.
  Its `error` says a directory isn't being watched, and why. Without one, reading again once is enough.
- `recursive` watches the directories beneath. Without it a subdirectory shows only as its own `add` and `delete`.
- A symlink is an entry like a file, `is_directory: false`, never followed, as [`fs_search`](fs.md#search) treats one.
  What it points at isn't watched, so a change there reports nothing, and replacing the link reports the link.

**Events are hints to act on, not a log to replay.** They follow the rules the native watch, inotify per directory, can keep:

- A rename is a `delete` and an `add`, unpaired. A file replaced by a rename over it, an atomic save, may be an `update`, or a `delete` then an `add`.
- One directory's events arrive in the order they happened, and across directories there's no order.
- Consecutive `update`s of one entry that you haven't read yet may arrive as one.
  On gro they do, and so do a directory's consecutive `rescan`s, with the first `error` among them.
- A directory created or moved in is an `add`, then an `add` for each entry found once its own watch is in place.
  So an entry created and removed before then is never seen, and one created as the watch lands may be reported twice.
- Reading the tree, as the watch starts or after a `rescan`, can find an entry whose directory's `add` is still to come, and one gone by then brings no `delete`.
  So a program that keeps a copy of the tree drops what it holds beneath a directory at each `add` of it: what's there follows.
- A directory removed or moved out is a `delete`, and its entries may or may not have their own.

### Reading and ending

The watcher is an async iterable, read once, and a second iteration is a `TypeError`.

**Events not yet read** buffer up to `max_pending`, 4096 by default.
Past it they're dropped for one `rescan` of `''`, as a kernel's queue overflows.
Later events are dropped until that `rescan` is read, since reading the tree then sees them.
It has an `error` only when one of those it stands for had one, and it keeps the first.

**A directory that can't be watched**, like one this user can't read or one past the system's watch limit, is a `rescan` with an `error`.
The watch goes on for everything else, and nothing is thrown or printed.
**A program that ignores the `error` may miss later changes there**, since those beneath it may go unreported for the rest of the watch.

- It's of the nearest directory the failure names, and of `''` when it names none.
- The `error` is an `FsError`, its `path` that directory's, absolute as in the handle's other errors.
  For a directory whose name isn't UTF-8 it's the one holding it ([on gro](#watch-on-gro)).
- Past the watch limit it's an `io_error` whose cause names `fs.inotify.max_user_watches`, since Linux's own text, "No space left on device", reads as a full disk.

**A watcher ends** on `close()`, `await using`, leaving its `for await`, or `signal` aborting, which drop the events not yet read.
A `signal` already aborted rejects the call with its reason.

- On Node so does one that aborts before `watch.dir` resolves.
- On gro the watch is in place once the call returns, so an abort after that ends the watcher, and the call still resolves to it.

When the watched directory is removed, moved, or replaced by another directory or a symlink,
the iteration delivers what was queued and then throws `FsError` `not_found`.

An open watcher keeps the process alive, as a listening server does. Once it has ended nothing of it does.

The module's TSDoc has the contract.

### `watch` on gro

The builtin module is over inotify: each watcher is an inotify instance of its own, with one watch on each directory it covers.

**It needs no grant, since the handle it's passed is one.** So any package may import it, with no entry in the policy file, and it watches only what a handle it was given reads.

- That's a boundary for the run's JS, which learns no name or change outside its handles through `watch`,
  but for one made in a directory as it's moved out, in the moment between the move and the kernel's telling of it.
  Each directory is opened beneath the handle's root with every symlink refused, and watched through that descriptor, so a symlink swapped in is never watched through.
- It's none for a native program the run starts, which can [call inotify itself](authority.md#what-holds-today-asset-by-asset).

**Starting a recursive watch blocks the event loop** while it opens, watches, and lists every directory beneath, as fs's ops block it.
So does a directory moved in, for what's beneath it, and beginning again once the kernel dropped events.

**The kernel's limits** are per user, and both are sysctls:

- Past `fs.inotify.max_user_instances`, `watch.dir` rejects with `io_error`, its cause naming that limit.
  Each watcher takes one until it's closed, so code passed a handle can take all of them, and the user's other programs then can't watch.
  Past the process's own limit of open files it's an `io_error` too, with the OS's cause.
- Past `fs.inotify.max_user_watches`, a directory beneath is a `rescan` with an `error`, and the watched directory itself rejects with `io_error`, each cause naming that limit.

**Where it takes less than Node:** an option given through a getter or a proxy is a `TypeError`, where the Node module runs it.
So is a `signal` that only inherits from an `AbortSignal`.

**Where it says more than Node:**

- When the kernel drops events, the watcher begins again and reports one `rescan` of `''`, with an `error` only when a directory directly in it has a name that isn't UTF-8. A directory it can't watch then is a `rescan` of its own, with one.
- A name that isn't UTF-8 is a `rescan` of the directory holding it, with no `error` for a file.
  A recursive watch doesn't watch a directory so named, and its `rescan` has an `error` naming it.
- A directory unmounted from beneath is a `rescan` of it, with an `error` only when what's at its path then can't be watched.
- A directory mounted at more than one path beneath is watched at one, and is a `rescan` at each other, with an `error`.
  So is the watched directory mounted beneath itself, and one holding it mounted there.
- The iteration throws `io_error` when the kernel's events can't be read, or the watcher can't begin again.

**What it doesn't see:**

- The watched directory removed or moved while the directory holding it, or one further up to the handle's root, can't be read by this user.
- A move of a directory above the handle's root, or of the root itself where the directory holding it can't be read or the root had moved before the watch began.
  An fs handle stays with its root too.
- A change made by another machine on a network filesystem, or behind a FUSE one, and one made in the lower layer of an overlay.
- A write through a memory mapping, and one through a hard link in another directory.
- A filesystem mounted beneath once the watch began, and what changes in it.

## blake3

```ts
import {create_hasher, hash} from '@fuzdev/gro/blake3.ts';

const digest = hash(bytes); // 32 bytes, a new Uint8Array

const hasher = create_hasher(); // constant memory, however long the stream
for await (const chunk of stream) hasher.update(chunk);
const streamed = hasher.finalize();
```

- `hash(data)` is BLAKE3's digest of `data`, 32 bytes.
- `create_hasher()` makes a hasher for the same digest over input given in parts.
- `create_keyed_hasher(key)` makes one for the keyed hash, a MAC, of a 32-byte key.
- `create_derive_key_hasher(context)` makes one for key derivation in a context string. The derived key is the digest of the key material.

A hasher's `update(data)` adds to its input. `finalize()` returns the digest of the input so far, and leaves the hasher as it was.

**What they take.** Bytes are a `Uint8Array`, its subclasses included.
Anything else is a `TypeError`: a proxy of one, an array of numbers, another view, and a string among them.
So nothing a caller passes is converted or iterated. Encode a string first.

- A view is read as it is when the call runs. One of a detached buffer is a `TypeError`, as `@fuzdev/blake3-wasm` throws for one.
  A fixed-length view that a resize left out of its buffer's bounds is empty, where that package throws.
- A context is a string, encoded as UTF-8 with each lone surrogate replaced by U+FFFD, as `TextEncoder` encodes it.
- A key that isn't 32 bytes is a `RangeError`.

**A hasher** holds BLAKE3's state, not its input, and lives as long as it can be reached, with no call to end it.
It's frozen and null-prototype, and its methods throw a `TypeError` called on any other object.

**It needs no grant**, since the module reaches nothing. On gro the project's modules and every package's import it alike.
`@fuzdev/blake3-wasm` maps its API onto it through its `gro` export condition.
So code hashing through that package runs unchanged on gro, fuz_util's `hash_blake3` included.

On gro the module is the native `blake3` crate's.
A hasher's state is the host's, dropped once the hasher is collected, and counted toward V8's external memory while it lives, so collections keep pace with it.
Its digests are the Node module's, held to the official test vectors' inputs by the differential cases.

## tsv

```ts
import {create_ignore_stack, format_typescript, parse_imports_svelte} from '@fuzdev/gro/tsv.ts';

const result = format_typescript(source); // {ok: true, code} or {ok: false, error}
if (!result.ok) throw new Error(`${result.error.message}\n${result.error.frame}`);

const parsed = parse_imports_svelte(component); // {ok: true, hasModuleSyntax, records} or {ok: false, error}

const stack = create_ignore_stack();
stack.push_gitignore('', gitignore);
stack.is_ignored('dist/app.js', false);
```

### Formatting and parsing

`format_typescript`, `format_svelte`, and `format_css` format a source.
`parse_imports_typescript` and `parse_imports_svelte` return a source's module requests in source order.
What a function concludes about the source is returned, never thrown:

- A formatter returns `{ok: true, code}`.
- A parse returns `{ok: true, hasModuleSyntax, records}`.
  Each record has its `kind`, span, `specifier` (its decoded `value` and span, `null` for a computed `import()`), `typeOnly`, `phase`, and `attributes`.
- Both return `{ok: false, error}` for a source that doesn't parse. The error's `kind` is `'parse'`, or `'too_deep'` past tsv's depth limits.
- `format_svelte` alone can also return one of kind `'refused'`, for a source it won't print because printing would change its meaning (a lone CR inside an in-tag `//` comment).

The results, error texts, and offsets are those of tsv's binding, `@fuzdev/tsv`:

- An error's `message` is one line, and its `frame` the excerpt and caret under it.
- Every offset is a UTF-16 one, of the source with a leading byte-order mark removed for a Svelte or CSS document.
- A formatter's `code` drops a leading byte-order mark, kept only ahead of a U+FEFF that begins a Svelte or CSS document's content.
  So `gro format` removes one from a file it formats, and `gro format --check` reports the file.

**What they take.** A source is a well-formed string, and options are `undefined`, `null`, or an object.

- TypeScript's functions take `sourceType`, `'script'` or `'module'`. It's exact when set, and otherwise a module is retried as a script.
- The Svelte and CSS functions take no key, except a `sourceType` of `undefined`, so one bag can be passed to any of them.
- Anything else is a `TypeError` of tsv's own text, a key it doesn't take among it. So is a proxy, refused as options that aren't an object.
- A `sourceType` that's a getter is a `TypeError` of Gro's own text. Options are read as data, so no code of a caller's runs.

### Matching ignore files

`create_ignore_stack()` makes a matcher of gitignore-style layers, each anchored at a directory relative to the stack's root (`''` the root).

- `push_gitignore` pushes a layer, and `pop_gitignore` pops one.
- `push_formatignore` and `push_prettierignore` push override layers, applied after every `.gitignore` one. `pop_override` pops one.
- `is_ignored(path, is_dir)` matches a `/`-separated path relative to the root. `is_dir` marks a directory, so a pattern ending in `/` applies.

**Push layers shallowest-first**, since precedence is push order.
A deeper layer pushed before a shallower one loses to it, where git would have the deeper one win.
A debug build of the binary aborts on such a push (`tsv_ignore` asserts the order there).

A stack lives as long as it can be reached, with no call to end it.
It's frozen and null-prototype, and its methods throw a `TypeError` called on any other object.

### Who uses it, and tsv on gro

The module reaches nothing, so it needs no grant, and on gro the project's modules and every package's import it alike.
Gro's own modules format, read import requests, and match ignore files through it, never `@fuzdev/tsv`.
The exception is the Node loader's type strip, which gro does natively.

On gro the module is tsv's own crates, `tsv_ts`, `tsv_svelte`, `tsv_css`, and `tsv_ignore`, at the version of the Node package.
Its results are the Node module's, held to them by the differential cases on Gro's own files and sources of every kind.

- **A stack's state** is the host's, dropped once the stack is collected.
  It's counted toward V8's external memory by its size and its layers' text, not the rules parsed from it, with nothing subtracted for a pop.
  Nothing bounds a stack's memory but the process's.
- **A call** runs on the run's thread, sized to tsv's stack contract. So input nested past tsv's depth limits is a returned error, never a stack overflow.
- **A panic in tsv**, which only a bug of tsv's is, ends the process, where the Node binding throws it as an error.
  The release build aborts on a panic, and a debug one can't unwind out of the host's callback.

## Where to import them

**Import host modules at the [composition root](glossary.md#composition-root)**, the task or entry module where authority enters.
As designed, inference proposes a grant for every entry whose graph links the importing module, whether or not that entry calls the code that uses it.
So importing at the roots keeps each entry's grants to what it wires, and review reads a few files.

**Library code takes capabilities as parameters**, through small dependency interfaces, the way a function takes its dependencies:

```ts
import type {FsReadDir} from '@fuzdev/gro/fs.ts'; // a type, so the library imports no capability

export const count_files = async (dir: FsReadDir): Promise<number> => {
	let count = 0;
	for await (const entry of dir.list()) if (entry.kind === 'file') count++;
	return count;
};
```

- Tests pass real handles on a temp directory, or plain-object mocks, with no module mocking.
- A library given fs needs no policy entry of its own, since handing is delegation, not a new grant.
- The library stays runtime-neutral. One that imports a host module runs only where that specifier resolves.
  One that takes a `fetch` or a handle's interface as a parameter runs wherever its caller can supply one.

**Name a handle's type with `import type`**, never `import {type FsDir}`.
Under `verbatimModuleSyntax` the second form keeps the import, so the host module still links and the library looks like it reaches fs.

**Hand down the narrowest handle** (`dir.dir('sub')`, `dir.readonly()`) rather than the module, so narrowing happens at the root, where review sees it.

### Paths from outside

A path that arrives from outside becomes a handle at one boundary, an `FsPaths` (`@fuzdev/gro/fs_paths.ts`).
That's a CLI arg, a config value, or one of Gro's well-known paths.

```ts
const fs_paths = create_fs_paths(fs); // at the root, passed down
const {dir, path} = await fs_paths.open_path(args[0]!); // a handle, and the path beneath it
const text = await dir.read_text(path);
const out = await fs_paths.open_dir_path('out'); // `null` when nothing is there
```

A composition root builds one from the root `fs` and passes it down. It opens any path, so nothing builds one from a handle.

It resolves a relative path against `fs.project`, then follows the path's symlinks the way `fs.open_dir` does, the same inside and outside the project.

- `open_path` hands back `fs.project` for a real path beneath the project, or else a handle on the path's parent, or on the parent's nearest existing ancestor.
- `open_dir_path` returns that directory's own handle, `null` when nothing is there.
- Its other ops open the directory they act in by its own real path, with `fs.open_dir`, and the project's own as `fs.project`.

So on gro, write a directory a narrow flag grants, like `--allow-write=out`, through `open_dir_path`.
`fs.project`, and an `open_path` result beneath the project, hold only what the project's root does.

**An `FsPaths` removes nothing**, so code that takes one can't remove through it.
A root that removes builds an `FsRemovablePaths`, `create_fs_paths(fs, {cwd: cwd(), home: env.get('HOME')})`.
It reads the working directory and `$HOME` through their host modules, for the directories its removals refuse.

- `remove_path` and `empty_dir_path` refuse `/`, the project, the working directory, `$HOME` as given and as its real path, and an ancestor of any of them.
- They fail before they act when `$HOME`'s real path can't be read, unless it's missing.
- So on gro any removal or emptying through one given a `$HOME` takes `--allow-read` on `$HOME`, or on its nearest existing ancestor when it's missing.
  On `gro run`, reading `HOME` to give it takes `--allow-env=HOME` too (`gro <command>` reads `HOME` natively).

### In place of a Node builtin

When the runtime refuses a Node built-in, it names the host module from this table ([resolver](resolver.md#a-node-built-ins-refusal)):

| Node builtin                                                               | host module      |
| -------------------------------------------------------------------------- | ---------------- |
| `node:fs`, `node:fs/promises`                                              | fs               |
| `node:child_process`                                                       | spawn            |
| `node:process`                                                             | the process modules |
| `node:net`, `node:http`, `node:https`, `node:dns`, `node:tls`, `node:dgram` | net              |

### In Gro's own code

How Gro's own `src/lib` follows these rules, module by module.

**Specifiers and paths:**

- Gro's own code imports its host modules relatively (`./fs.ts`), like the rest of its `src/lib`.
  `@fuzdev/gro/fs.ts` is the specifier for every other package.
- It reaches every path it names through an `FsPaths`, its well-known paths like `build/` and `.gro/` too.
  It resolves beneath a handle only what it got from that handle, like a listing's entries, so confinement applies to those.
- A function that reads files outside the directory it's named for takes an `FsPaths` rather than a handle, like `library_load_from_repo({fs_paths, git}, repo_dir)`.
  A repo's `package.json`, `tsconfig.json`, or `.gro/` can be a symlink out of it, which a handle on the repo would refuse.
- Where a directory's files come from its own listing or search, Gro opens the directory once, and reads and writes them beneath its handle.
- The boundary's machinery (`internal/fs_boundary.ts`) resolves symlinks through the `Fs` it's built from,
  `fs.real_path` and a handle's `read_link`, so an `FsPaths` reaches nothing that `Fs` doesn't.

**Who imports `fs`.** Every library module that reaches the filesystem takes an `FsPaths` or a narrow handle as a parameter. Only roots import `fs` and build one:

- the CLI's entry (`invoke.ts`)
- the builtin tasks that declare no grants, in the bodies their task modules import when they run
- genfiles
- the [generated entry](glossary.md#generated-entry) of `gro <command>`, which imports `fs` and hands it to `binary_main`, which builds the run's
- the rendered `$app/env/public` and `$app/env/private` modules, when they run.
  They import `fs` and `create_fs_paths` to read the `.env` files, and `env` for the ambient env.
  So a module importing `$app/env/*` shows those reads in its import graph, while the loader that renders them, on its worker, never loads the host module.

The default config and Gro's plugins take theirs from the plugin context's `host`, which `gro dev` and `gro build` open ([plugin.md](plugin.md)), so loading the config imports none.

**A builtin whose task declares `grants` is no root.**
It imports no granted host module, since Gro's tasks are exported and a granted import would lend its grant to every importer.
It takes its handles from its `host`, cut from the CLI entry's ([task.md](task.md#a-builtins-host-and-grants)).

**The process modules follow the filesystem's rule.**

- The roots that import `fs`, and the CLI's bootstrap (`gro.ts`), import `env`, `args`, `exit`, and the streams.
- Library code takes what it needs as parameters: a plain record, a `cwd` string, the CLI args, or a stream.
  So `fs_paths.ts` reads nothing of the process and imports no host module.
- The observations (`cwd`, `pid`, `runtime_version`) need no grant and lend none.
  So a builtin that declares `grants` may import one, as `gen`'s task imports `cwd`.

**The run's handles.** The CLI's entry opens them, its `FsPaths` among them, as the `GroHandles` of the `InvokeTaskDeps`
that `invoke_task` takes first and carries to the tasks a task invokes.

- They never go on a task's context whole. A builtin's `host` holds them cut by its grants ([task.md](task.md#a-builtins-host-and-grants)).
- The config loads through a host cut the same way, by the CLI's own grants.

**Finding Gro itself.** Nothing imports Gro's `package.json`.
Only `internal/node_platform.ts` reads its own module's URL, to find the running Gro
([task](task.md) has the `GroPlatform` that carries it, in the run's `InvokeTaskDeps`).
The Node-only bootstrap and loader are apart from that rule
(`internal/node_gro_module_path.ts`, `loader.ts`, and its worker's `internal/loader_worker.ts` and `internal/loader_worker_client.ts`).

**What stays on Node's own modules.** Gro's library and task code otherwise reaches the filesystem only through the fs host module,
and starts programs only through the spawn host module, so it can run unchanged where the modules are builtin modules.

- On `node:fs`, all of it Node-only machinery:
  - the loader, and the modules it and its worker run (`resolve_specifier.ts`, `svelte_config.ts`, `sveltekit_shim_app_env_vars.ts`)
  - the Filer family and the Node module graph
  - the spawn module's `PATH` walk and pin (`internal/spawn_resolve.ts`)
  - the watch host module (`watch.ts`, over chokidar)
  - the check of the working directory that `fs.project` and `paths` load from (`internal/cwd.ts`)
  - the Node CLI's exec of a `gro run` script (`internal/node_run_script.ts`)
  - the bootstrapping that finds the Gro install to spawn `node` with (`internal/node_gro_module_path.ts`)
- On `node:child_process`, only the spawn module (`spawn.ts` and `internal/spawn_children.ts`).
- On `@fuzdev/tsv` itself, the tsv host module (`tsv.ts`) and the Node loader's type strip (`loader.ts`).
  Gro's code formats, reads import requests, and matches ignore files through the host module.
- On the `process` global, only the host modules' Node implementations and the Node-only machinery,
  since the rest of Gro's code reads the process through the process modules. The machinery is:
  - the CLI's handlers and the spawn module's internals, for `process.on`, `once`, and `kill`, which no module has
  - the loader, for the cwd and the Node options its worker starts with
  - that worker, for the cwd, the env the Vite config reads, and its `process.on` handlers

The runtime has no `process` global, so every use of it stays on the Node side.

## Hardening

What the Node implementation of `net` and `watch` keeps.
gro's are its own ([net](#net-on-gro), [watch](#watch-on-gro)).
[fs](fs.md#invariants), [spawn](spawn.md#invariants), and [the process modules](process_modules.md#invariants) have theirs on their pages.

### net's invariants

- Handles come only from `net`, a `SpawnChild`, and `narrow`, through a module-private key, and hold their hosts in private fields,
  so `narrow` called on any other object throws `TypeError`. `fetch` is a closure, so a receiver can't reach or replace a handle's hosts.
- `net`, a narrowed handle, its `fetch`, their prototypes, and the methods on them are frozen, and the prototypes are null-prototype.
- One `Request` is built per call, its URL read back from that `Request`, so no caller `toString` runs between the check and the send.
- Every redirect's target is checked before it's sent to, in the one loop `fetch` goes through unless the caller chose `manual` or `error`.
- `narrow` reads `hosts` by own property and by index with its length read once, and a host it doesn't allow throws `not_granted`.
- Every send names its `redirect` and dispatcher, and the request's own fields a polluted key would replace,
  since undici's init dictionary reads a key the init doesn't own through `Object.prototype`, even for a null-prototype init.
  It's no defense against pollution generally, as the [gaps](#the-node-implementations-gaps) for net say.

### watch's invariants

- Watchers come only from `watch.dir`, through a module-private key, and hold their state in private fields,
  so a method called on any other object throws `TypeError`, or for an iterator's `return` rejects with it.
- `watch` and its `dir`, watchers, their iterators, their prototypes, and the methods on them are frozen, and the prototypes are null-prototype.
- Events and iterator results are frozen null-prototype records, so a polluted `Object.prototype.then` isn't consulted on the way to the reader.
- The handle is checked against the handles this copy of `fs` made, read once, for its `path`,
  and its directory listed through the handle before anything watches it.
- Options are read once, by own property.

## The Node implementation's gaps

The types are the runtime's, and the Node implementation runs the same ops, but Node can't enforce what the runtime does.
Its checks are a [guardrail](glossary.md#guardrail) against mistakes, not a boundary, and each gap is documented here rather than the API weakened to match.

Where a gap says what the runtime does, that's built.

- Any module can import the `node:` builtin a host module stands for, and the `process` global and the global `fetch` stay.
  So a narrowed handle of any module holds only the code that uses it.
- `fs.project`, spawn's project root, and `cwd()` are the working directory when their module loads,
  so importing any of them throws in a removed or non-UTF-8 working directory.
  The runtime's `fs.project` is the entry's [project root](glossary.md#project-root), and spawn's project root with it,
  so the working directory carries no authority.

[fs](fs.md#the-node-implementations-gaps), [spawn](spawn.md#the-node-implementations-gaps), and [the process modules](process_modules.md#the-node-implementations-gaps) have their own gaps on their pages.

### net

**What's checked:**

- The hostname is checked, not the address it connects to.
  So a granted name resolving to a private range, or rebinding between requests, isn't refused, and `*` holds a local host as any other.
- The root handle allows every host, where the runtime's holds only the accepted ones.

**A child's `net`** is over the machine's loopback, so any server on the machine answers it.

- Node's resolver gives `localhost`'s addresses, in its order, where gro looks nothing up.
- A proxy carries these requests too, headers and body, as it does the global `fetch`'s, unless `NO_PROXY` names the loopback.
  That's one from `setGlobalDispatcher`, or from the environment under `NODE_USE_ENV_PROXY=1`, and it takes them off the machine where the proxy is elsewhere.

**What it relies on:**

- Following relies on Node exposing a `manual` response's status and `Location`, where the Fetch standard filters them behind an `opaqueredirect`.
- A dispatcher placed at undici's global key reroutes every send, as for the global `fetch`. A missing one rejects rather than sends past it.

**Errors.** Three of `Request`'s errors are replaced, since each holds the whole URL: `a request's URL holds credentials`,
`a request has an invalid URL`, and `a request's referrer is an invalid URL`.
None has a `cause`, where native `fetch` gives an invalid URL one with the code `ERR_INVALID_URL`.

**Following differs from native follow** in these ways:

- A response after a cross-origin hop has `type` `basic`, not `cors`, and a `no-cors` one isn't opaque, since each hop is its own request.
- A `Request` carrying a stream body is buffered and replayed, where native follow rejects, since a `Request`'s source isn't observable from JS.
  It buffers whether or not a redirect comes. So stream a large upload through `init`, where a stream is refused as native follow refuses one.
- A redirected request with `integrity` rejects unless every hop's body matches, since the integrity check runs on each hop's response, not only the last.
- A `Location` with a scheme other than HTTP(S) is `not_granted` rather than a `TypeError`.
- A `Location` holding credentials is refused in every `mode`, where native follow refuses it only in `cors`.
  Each hop is a `Request`, which takes none in its URL.
- A redirect's own `Referrer-Policy` isn't applied to the next hop, since no consumer needs it, while the caller's own `referrer` and policy carry.

**Intrinsics stay pollutable.** `fetch`, `Request`, `Headers`, `URL`, and `Object`'s functions are copied at load,
so a `fetch` replaced before the module loads is the one called.
Code that patches their prototypes after the module loads runs inside these ops, and a `Response` is a real one, so awaiting it adopts a polluted `then`.

**`Object.prototype` stays reachable.**
undici's init dictionary reads a key the init doesn't own through it, and undici's `Client` and `net.connect` read their connection options through it.
So a polluted `Object.prototype` can change the connection, including its destination, through options like `socketPath` and `lookup`.

- That's part of this module being advisory: any holder of a handle can already call the global `fetch` or `node:net`, and no list of polluted keys could be complete.
- Every send names `redirect` and the dispatcher, so an ordinary option or a `Request` can't reroute or follow.

### tsv

The module is over the N-API binding, `@fuzdev/tsv`, which loads a native addon through `node:module`.
It reads its options as data before handing the binding a bag of its own.
So a proxy and a getter are refused on both runtimes, where the binding alone would run them.

### blake3

The module is over `@fuzdev/blake3-wasm`, so a hasher's state is in the WASM module's memory.
The package's `FinalizationRegistry` releases it when the hasher is collected.
Each input is copied into that memory to be hashed, where the builtin module reads it in place.

### watch

**What the watch is bound to:**

- `watch.dir` tells a real handle by the registry in `internal/fs_handles.ts`, as `spawn` does,
  so code importing that file by its path can register any object and watch the path it names.
  The runtime's builtin module tells a handle by the brand the host gave it.
- The watch is bound to the directory's path, as an fs handle is, so a moved watched directory ends the watch as a removed one does.
- The root is told apart by device and inode, which a filesystem can reuse.
  On ext4 a watched directory removed and another made at once at its path usually gets its inode.
  The watch then goes on in the new one, the directory the handle's path names, before the watch is in place or after.

**A swapped symlink escapes.** Chokidar checks an entry with `lstat` and then watches and reads it by path, so a directory swapped for a symlink in between is watched through the link.
The watcher checks each path before chokidar descends into it and before reporting it:
the root is still the directory the watch started on (by device and inode), and each directory on the way is still a directory, not a symlink.
That's a check then a use, as fs's walk is, so a swap between the two escapes. Chokidar can be left watching:

- the directory a swapped-in link points at, never beneath it
- the directories beneath one renamed away for the link, their events dropped

**What can go unreported or arrive wrong:**

- An entry replaced at once by one of another type can go unreported, with no `rescan`.
  - A file or symlink replaced by a directory brings neither its own `delete` nor an `add` for the directory, and what's made in it later isn't reported.
  - A directory replaced by a symlink, or without `recursive` by a file, is only an `update` of the new entry, with nothing for the entries it held.
- The watched directory moved away with a symlink made at its path at once can go unnoticed until something in it changes.
- One directory's events can arrive out of order when they happen close together. Creating one file and then deleting another can report the `delete` first.
- Chokidar gives the watcher's check a path with each `\` made a `/`.
  So a directory with a `\` in its name can go unreported and unwatched, and so can a file `a\b` beside a symlink `a`.
  For the same reason `watch.dir` refuses a directory whose own path holds a `\` with `io_error`.
- Node decodes names as UTF-8. A name that isn't UTF-8 may go unreported, or arrive with `U+FFFD` in place of its bytes, naming no entry the handle reaches.
  Listing its directory through the handle fails with `io_error`.
- Node exposes no kernel overflow, so a `rescan` comes only from `max_pending` and a directory that couldn't be watched, never from events the kernel dropped.
- When the watched directory itself can't be watched, past a limit, `watch.dir` resolves and the failure is a `rescan` of `''` with an `error`, where gro rejects.
- Node can't tell the user's limit of inotify instances from the process's limit of open files, so the cause of either is Node's own `EMFILE` error, which names neither.
- When an OS watch fails once it's running, chokidar reports the failure and may watch the directory again, so that `rescan`'s `error` can be of one that's watched.
- A directory that can't be read when the watch starts stays unwatched after it's readable, though an entry already in it may arrive as an `add`.

## Native requirements

Each handle holds a native resource of its own, and every confinement decision is the host's. `fs` makes each in the op that acts.

The builtin module's JS reads nothing and decides nothing.
It reaches intrinsics only through the runtime's own references, taken before any user code ran, and hands on only what the host made natively.
So code that patches an intrinsic changes nothing a builtin module holds.

It shares no source with the Node implementation. The cases run under both runtimes hold the two to one behavior.

**When memory runs out.** Where the host copies a string or a `Uint8Array` handed to a builtin module before it acts on it,
a copy whose memory can't be had throws or rejects with a `RangeError` the program can catch, and the run goes on.
A string `fs` writes is an `io_error` instead ([case by case](fs.md#write)).

That holds where memory is refused, at a data limit (`ulimit -d`), and it's no bound on what a run takes:

- A kernel that grants more memory than there is ends the process as it's used.
- What else an operation allocates can end the process when it can't be had, a formatter's output or the text of what a program printed among it.

### How a builtin module is made

A builtin module is no part of the startup snapshot.
Its exports are made natively when a run first imports it, by a script that only asks the host for them, run from V8's cache of it that a snapshot build carries.
So a run that imports none pays for none, and `gro eval`, which imports none, never does.

That first import can come after user code has patched the intrinsics, which change nothing the module holds and are never called by it ([native requirements](#native-requirements)).

**Its types are the Node module's**, and it declares none of its own. For every builtin module, a test holds its exports to that module's declarations:

- the same names, each the same kind of member (a function, data, a handle, a class)
- each kind of handle's methods, those of the Node interface its handles implement
- each function's `length`, one its declaration allows

**Its values are held to the Node module's** by a set of cases run under both runtimes:
their shapes, property descriptors, and what throws, except where a case names a difference by design.

A builtin module's namespace has a `default` export of `undefined`, where a Node module has none.

### Error classes on gro

On gro an error module's class and guard are the runtime's own, made the first time a run needs them, never at a start that doesn't.
The runtime holds them, so the module exports the class its host module's operations throw.

**An instance is what the Node class's is:**

- It's an `Error` (`Error.isError`, a stack, `structuredClone` and JSON as an `Error`'s), with its own `name`, `kind`, and target, and `cause` when the options give one.
- Its `message` is `kind: target`, as on Node, and the constructor takes no message ([their errors](#their-errors)).
- The target is what its module's page or section says: for an `EnvError`, the variable's name, never its value. The detail of a failure, when it has one, is its `cause`.
- Its class and prototype are frozen, and inherit from the realm's own `Error`, whatever the global of that name has become. A class of the program's can extend it.

**The constructor** converts its kind and target to strings, and reads its options' `cause`, as the Node class does. It differs in two ways:

- A `new.target` that is a proxy (from `Reflect.construct`) has its `prototype` read once more, first, before the arguments are converted.
- A subclass's constructor frames stay in the instance's stack, where Node leaves them out.

**The guard** (`is_env_error`) recognizes an instance of the class, or of a class of the same name, by its prototype chain, as on Node. But it runs no code of a caller's:

- A proxy is no error of the family, nor is a value with a proxy on its prototype chain or on its constructor's. Node runs their traps, and throws for a revoked one.
- It reads `constructor`, the constructor's `name`, and `kind` only as data properties. So an accessor there is no match, where Node calls the getter.
- It's frozen, as every function of a builtin is, its `length` and `name` not configurable, where Node's isn't.

The class's and the guard's source text are native code's.

## Designed

What the runtime's host modules don't have yet. [status](status.md) has a row for each thing built or not, naming the doc that owns it.
The [policy file](authority.md#the-policy-file) accepting `env` and `spawn` for a package is designed too.

### net

- Name the address a host is reached at in the flag, so a machine on the local network is reached by its name with nothing looked up.
