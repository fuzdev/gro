# host modules

> the imports that reach the OS, `fs`, `spawn`, `net`, `watch`, and the process modules (`env`, `args`, `exit`,
> `stdin`, `stdout`, `stderr`, `cwd`, `pid`, `runtime_version`), and `blake3` and `tsv`, which reach nothing:
> how to import them, hand them down, and what the Node implementation does and doesn't guarantee

> **status**: every host module exists as the Node implementation in Gro's npm package.
> On gro each is designed as a [builtin module](glossary.md#builtin-module), resolved ahead of package lookup, and [the table below](#the-modules) marks the ones built.
> [fs](fs.md), [spawn](spawn.md), and [the process modules](process_modules.md) have pages of their own, and the rest are here.
> [Native requirements](#native-requirements) and [designed](#designed) are the runtime's, and the rest is the Node implementation's but where it says gro.
> [status](status.md) is the one table of what's built, and [runtime](runtime.md) the hub of the runtime's docs.

Host modules are Gro's own modules under `@fuzdev/gro/*`.
Each is an import, so what a module can reach shows in its imports,
and narrowing it means handing down a narrower handle.

## The modules

Every host module, each `@fuzdev/gro/<module>`, and whether it's a builtin module on gro yet.
This table is the reference for what's on gro, held to the runtime's own by a test.

| module               | what it reaches                         | on gro                 |
| -------------------- | --------------------------------------- | ------------------------- |
| `fs.ts`              | the filesystem, through handles         | built, the `fs` grant     |
| `spawn.ts`           | programs, as child processes            | built, the `spawn` grant  |
| `net.ts`             | the network, by host                    | built, the `net` grant    |
| `watch.ts`           | changes under a directory handle        | not yet                   |
| `env.ts`             | the environment                         | built, the `env` grant    |
| `args.ts`            | the script's arguments                  | built, the `args` grant   |
| `exit.ts`            | how the run ends                        | built, the `exit` grant   |
| `stdin.ts`           | standard input                          | not yet                   |
| `stdout.ts`          | standard output                         | built, the `stdout` grant |
| `stderr.ts`          | standard error                          | built, the `stderr` grant |
| `cwd.ts`             | nothing: the working directory, a value | built, no grant           |
| `pid.ts`             | nothing: the process's id, a value      | built, no grant           |
| `runtime_version.ts` | nothing: the runtime's name, a value    | built, no grant           |
| `blake3.ts`          | nothing: BLAKE3 hashing over bytes      | built, no grant           |
| `tsv.ts`             | nothing: tsv's formatters and parses    | built, no grant           |
| `env_error.ts`       | nothing: `env`'s error class            | built, no grant           |
| `fs_error.ts`        | nothing: `fs`'s error class             | built, no grant           |
| `spawn_error.ts`     | nothing: `spawn`'s error class          | built, no grant           |
| `net_error.ts`       | nothing: `net`'s error class            | built, no grant           |
| `stdio_error.ts`     | nothing: the streams' error class       | built, no grant           |

A module that isn't on gro yet is refused there by its specifier, in either spelling, never loaded from the npm package.

Each host module's errors are one class, exported by its error module with a guard, typed by `kind` and naming a target
(`FsError`'s `path`, `SpawnError`'s `program`, the others' `target`).
Its `message` is exactly `kind: target`, on both runtimes and every filesystem, and its constructor is `new XError(kind, target, options?)`, taking no message.
What the OS or the module said of a failure is its `cause`, by one rule:
where the module has an explanation of its own, the `cause` is a plain `Error` holding it,
like `../x climbs above /p` for an `outside_root` or `tool at /p/tool can't be read` for a `not_executable`,
whose own `cause` is the error the failure came from, when there is one (Node's error, an abort's reason, the `FsError` a spawn lookup met,
or, for a launch that failed because no directory can be reached at its `cwd`, an explanation naming it);
where the module has nothing to add, the `cause` is that error, unchanged (an fs op's Node error, a stream's error);
and an error with nothing to say beyond its kind and target has no `cause`, like `env`'s `not_granted`, a walk's `not_found` or `not_a_directory`, and `watch.dir` on a missing directory.
So a program that prints `message` prints the same text wherever it runs, and one that shows a failure to a person prints the chain of causes too,
as `format_error_detail` from `@fuzdev/gro/error_detail.ts` does: the message, then each cause's in parentheses, control, separator, and format characters escaped (`@fuzdev/gro/escape_controls.ts`).
Gro prints the chain when a task fails, a task or genfile module fails to import, a genfile fails, a deploy's build fails, an error goes uncaught, a program can't be started, a path can't be read, and in its warnings, after the stack where it prints one.

## net

```ts
import {net} from '@fuzdev/gro/net.ts';

const res = await net.fetch('https://api.example.com/items');

const api = net.narrow({hosts: ['api.example.com']}); // a handle limited to that host
const {fetch} = api; // the bare name, in one module
await use_library({fetch}); // any library taking an injected `fetch`
```

The network is an import rather than a global, and `net.fetch` is the only way to it from a handle.
There's no bare `fetch` export, so a module using the network shows `net` in its imports,
but for the loopback a program it starts listens on, which a module holding a `SpawnChild` reaches by [`child.net`](spawn.md#a-childs-net), the same handle over fewer hosts and built on gro.
That loopback is the run's own in gro's box, and the machine's on Node and under `gro run -A`.

What follows holds on both, but where it names one; [on gro](#net-on-gro) has the rest of gro's.

- On Node, any `dispatcher` given in `init` or carried on a `Request` is replaced, so it can't send a request around the check.
  undici's versioned global dispatcher still runs every send, so a proxy from `setGlobalDispatcher` keeps working.
- `net.fetch(input, init?)` takes what `fetch` takes, `string | URL | Request` and an init,
  and is assignable to `typeof globalThis.fetch`.
  It's an own frozen closure, so it destructures and hands down as a bare function,
  and a receiver can't change what it reaches.
  It builds one `Request` from the input, checks that object's URL, and sends from it,
  so a stateful `toString` can't differ between the check and the send.
- `net.narrow({hosts})` is a handle limited to `hosts`, and it only shrinks,
  as [`env.narrow`](process_modules.md) limits names.
  The root handle allows every host on Node, as the root `Env` allows every name, and on gro the ones [`--allow-net=`](run.md#the-grant-flags) names, or for a package those of them its entry in the [policy file](authority.md#the-policy-files-rules) holds too.
  An empty list reaches nothing.
- A host is `hostname`, any port, or `hostname:port`, normalized through `URL`
  (lowercase, IDNA, the IPv4 and IPv6 forms) with one trailing dot dropped, so `example.com.` is `example.com`
  and `127.1` is `127.0.0.1`. A default port is compared as a number, so `example.com:443` covers `https://example.com/`
  and not `http://example.com/`.
- `*.example.com` is every name under `example.com`, at any depth, and not `example.com` itself, on any port or, as `*.example.com:443`, on one.
  It narrows to a name or a longer `*.` under it, like `api.example.com` or `*.api.example.com`, and no name narrows to one.
  Under a shared domain, like `*.github.io`, anyone can own a name.
- `*` alone is every host, which only a handle on every host narrows to, and it joins with what's beside it.
  On gro that's every host at a public address, and a local one, like `localhost:3000`, is reached only where it's named beside the `*` and the handle narrowed reaches it:
  under `--allow-net='*',localhost:3000`, `net.narrow({hosts: ['*']})` doesn't reach that port. Under `-A` a name beside the `*` is reached at any address.
  On Node, which checks a hostname and not its address, `*` keeps out no local one.
- Any other `*` is a `TypeError`: elsewhere in a host, like `a.*.com`, with a port, as `*:443`, or spelled another way, like `%2a`.
  So is anything but a host, like a scheme, a path, userinfo, an empty port, or a `*.` before an address.
  That `TypeError` repeats a host with a `*` out of place, and no other value, which could be a URL holding a credential.
- Only `http:` and `https:` are sent. `data:`, `blob:`, and every other scheme are `not_granted`, on the root handle too.
  The ports the Fetch standard blocks, like 25, are a `TypeError`, as from any `fetch`, whatever the handle allows.
- Errors are `NetError`, of kind `not_granted`, its `target` the refused host, with its port unless `narrow` was given none, or scheme, and never a whole URL, which can carry a token.
  Match one with `is_net_error(error, kind?)`, in `@fuzdev/gro/net_error.ts`, apart from the host module,
  so matching one grants nothing, and on gro takes no grant.
  A network failure stays a `TypeError`, as from any `fetch`, a server that says nothing for 300 seconds included ([spawn](spawn.md) has what's counted).
- A request's URL that's invalid or holds credentials is a `TypeError` that leaves the URL out, and so is an invalid `referrer`.
  Any other fault in the input or `init` has `Request`'s own error, which can repeat the value at fault, an invalid header value included.
- Redirects are the escape a host check has to close, so a handle follows them itself:
  each `Location` is resolved against its response and checked against the handle's hosts before anything is sent to it,
  and a refused host rejects with `not_granted`, its `cause` saying a redirect led there, no request sent to it.
  A caller's `redirect: 'manual'` or `'error'` passes through unchanged, so a `manual` caller sees the response and decides.
- Following does what `fetch` does on a redirect, compared against native follow case by case:
  `authorization`, `cookie`, and `proxy-authorization` are dropped when the origin changes, and a `host` header the caller gives is never sent, on any request;
  a 301 or 302 POST and any non-GET/HEAD 303 become GET, losing the body and its `content-*` headers;
  a 307 or 308 replays the body, its length kept, and a body given as a stream is a `TypeError` on any status but 303;
  at most 20 redirects are followed; a missing `Location` returns the 3xx response as-is;
  an invalid one is a `TypeError`, as is one holding credentials; `signal`, `credentials`, `mode`, `cache`, and `referrer` carry across hops.
  The final response has its own `url`, and `redirected` is `true` on it and any `clone()` of it.
- An `https` to `http` redirect follows on Node when the host is granted, as `fetch` does:
  a grant is by host and port, not scheme, and the origin changing drops the credentials above.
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

- `watch.dir(dir, options?)` watches the directory an fs handle is on and resolves once the watch is in place.
  Nothing already there is reported, so a caller that needs the starting state reads it through the handle.
  It rejects with the `FsError` listing the directory would throw (`not_found`, `not_a_directory`, `permission_denied`, `outside_root`, `io_error`),
  and with one when the directory is removed or replaced before the watch is in place.
- The handle is the grant. A read-only handle is enough, and nothing outside it is watched or reported:
  a narrowed `dir.dir('sub')` sees nothing of its siblings.
  `dir` must be a handle this copy of `fs` made, as `spawn`'s `cwd` must, so a forged object or another copy's handle is a `TypeError`.
- An event's `path` is relative to the handle and `/`-separated, so it goes straight back to the handle's ops.
  `recursive` watches the directories beneath, and without it a subdirectory shows only as its own `add` and `delete`.
- Events are `{kind: 'add' | 'update' | 'delete', path, is_directory}` and `{kind: 'rescan', path}`.
  `update` is a non-directory's contents or metadata changing; a directory's changes show as its entries' events.
  `rescan` says changes beneath `path` may have been missed, `''` for everything, so its state is to be read again.
- A symlink is an entry like a file, `is_directory: false`, never followed, as [`fs_search`](fs.md#search) treats one.
  What it points at isn't watched, so a change there reports nothing, and replacing the link reports the link.
- Events are hints to act on, not a log to replay, on the rules the native watch, inotify per directory, can keep:
  - a rename is a `delete` and an `add`, unpaired, and a file replaced by a rename over it, an atomic save, may be an `update` or a `delete` then an `add`;
  - one directory's events arrive in the order they happened, and across directories there's no order;
  - a directory created or moved in is an `add`, then an `add` for each entry found once its own watch is in place,
    so an entry created and removed before then is never seen, and one created as the watch lands may be reported twice;
  - a directory removed or moved out is a `delete`, and its entries may or may not have their own.
- The watcher is an async iterable, read once, a second iteration a `TypeError`.
  Events not yet read buffer up to `max_pending`, 4096 by default. Past it they're dropped for one `rescan` of `''`,
  as a kernel's queue overflows, and later events are dropped until that `rescan` is read, since reading the tree then sees them.
  A directory that can't be watched, like one this user can't read or one past the system's watch limit, is a `rescan`,
  of the nearest directory the failure names and of `''` when it names none, and changes beneath it may go unreported for the rest of the watch.
- A watcher ends on `close()`, `await using`, leaving its `for await`, or `signal` aborting, which drop the events not yet read.
  A `signal` that aborts before `watch.dir` resolves rejects the call with its reason.
  When the watched directory is removed, moved, or replaced by another directory or a symlink,
  the iteration delivers what was queued and then throws `FsError` `not_found`.
  An open watcher keeps the process alive, as a listening server does, and once it has ended nothing of it does.
- Errors are `FsError` from `@fuzdev/gro/fs_error.ts`, so watch has no error module of its own.

The module's TSDoc has the contract.

## blake3

```ts
import {create_hasher, hash} from '@fuzdev/gro/blake3.ts';

const digest = hash(bytes); // 32 bytes, a new Uint8Array

const hasher = create_hasher(); // constant memory, however long the stream
for await (const chunk of stream) hasher.update(chunk);
const streamed = hasher.finalize();
```

- `hash(data)` is BLAKE3's digest of `data`, 32 bytes. `create_hasher()` makes a hasher for the same digest over input given in parts,
  `create_keyed_hasher(key)` one for the keyed hash, a MAC, of a 32-byte key,
  and `create_derive_key_hasher(context)` one for key derivation in a context string, the derived key being the digest of the key material.
  A hasher's `update(data)` adds to its input and `finalize()` returns the digest of the input so far, leaving the hasher as it was.
- Bytes are a `Uint8Array`, its subclasses included; anything else is a `TypeError`, a proxy of one, an array of numbers,
  another view, and a string among them, so nothing a caller passes is converted or iterated: encode a string first.
  A view is read as it is when the call runs: one of a detached buffer is a `TypeError`, as `@fuzdev/blake3-wasm` throws for one,
  and a fixed-length view a resize left out of its buffer's bounds is empty, where that package throws.
  A context is a string, encoded as UTF-8 with each lone surrogate replaced by U+FFFD, as `TextEncoder` encodes it,
  and a key that isn't 32 bytes is a `RangeError`.
- A hasher holds BLAKE3's state, not its input, and lives as long as it can be reached, with no call to end it.
  It's frozen, null-prototype, and its methods throw a `TypeError` called on any other object.
- The module reaches nothing, so it needs no grant, and on gro the project's modules and every package's import it alike.
  `@fuzdev/blake3-wasm` maps its API onto it through its `gro` export condition, so code hashing through that package,
  fuz_util's `hash_blake3` among it, runs unchanged on gro.

On gro the module is the native `blake3` crate's, and a hasher's state is the host's, dropped once the hasher is collected
and counted toward V8's external memory while it lives, so collections keep pace with it.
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

- `format_typescript`, `format_svelte`, and `format_css` format a source, returning `{ok: true, code}`,
  or `{ok: false, error}` for one that doesn't parse, its `kind` `'parse'`, or `'too_deep'` past tsv's depth limits, or, from `format_svelte` alone, that it refuses to print
  because printing would change its meaning (a lone CR inside an in-tag `//` comment).
  `parse_imports_typescript` and `parse_imports_svelte` return a source's module requests in source order,
  each record's `kind`, span, `specifier` (its decoded `value` and span, `null` for a computed `import()`),
  `typeOnly`, `phase`, and `attributes`, with `hasModuleSyntax`, or the same `{ok: false, error}`.
  The results, error texts, and offsets are tsv's binding's, `@fuzdev/tsv`: an error's `message` is one line
  and its `frame` the excerpt and caret under it, and every offset is a UTF-16 one, of the source with
  a leading byte-order mark removed for a Svelte or CSS document.
  A formatter's `code` drops a leading byte-order mark, kept only ahead of a U+FEFF that begins a Svelte or CSS document's content,
  so `gro format` removes one from a file it formats and `gro format --check` reports the file.
  What a function concludes about the source is returned, never thrown.
- A source is a well-formed string, and options are `undefined`, `null`, or an object.
  TypeScript's functions take `sourceType`, `'script'` or `'module'`, exact when set and otherwise a module retried as a script,
  and the Svelte and CSS functions take no key, but a `sourceType` of `undefined`, so one bag can be passed to any of them.
  Anything else is a `TypeError` of tsv's own text, a key it doesn't take among it, and so is a proxy, refused as options that aren't an object;
  a `sourceType` that's a getter is a `TypeError` of Gro's own text: options are read as data, so no code of a caller's runs.
- `create_ignore_stack()` makes a matcher of gitignore-style layers, pushed shallowest-first, each anchored at a directory
  relative to the stack's root (`''` the root): `push_gitignore`, and the override layers `push_formatignore` and
  `push_prettierignore`, applied after every `.gitignore` one, each popped by `pop_gitignore` and `pop_override`.
  `is_ignored(path, is_dir)` matches a `/`-separated path relative to the root, `is_dir` marking a directory,
  so a pattern ending in `/` applies.
  Precedence is push order: a deeper layer pushed before a shallower one loses to it, where git would have the deeper one win,
  and a debug build of the binary aborts on such a push (`tsv_ignore` asserts the order there).
  A stack lives as long as it can be reached, with no call to end it; it's frozen, null-prototype,
  and its methods throw a `TypeError` called on any other object.
- The module reaches nothing, so it needs no grant, and on gro the project's modules and every package's import it alike.
  Gro's own modules format, read import requests, and match ignore files through it, never `@fuzdev/tsv`,
  but for the Node loader's type strip, which gro does natively.

On gro the module is tsv's own crates, `tsv_ts`, `tsv_svelte`, `tsv_css`, and `tsv_ignore`, at the version of the Node package,
and a stack's state is the host's, dropped once the stack is collected and counted toward V8's external memory
by its size and its layers' text, not the rules parsed from it, with nothing subtracted for a pop;
nothing bounds a stack's memory but the process's.
A call runs on the run's thread, sized to tsv's stack contract, where input nested past tsv's depth limits is a returned error, never a stack overflow.
A panic in tsv, which only a bug of tsv's is, ends the process, where the Node binding throws it as an error:
the release build aborts on a panic, and a debug one can't unwind out of the host's callback.
Its results are the Node module's, held to them by the differential cases on Gro's own files and sources of every kind.

## Where to import them

- Import host modules at the [composition root](glossary.md#composition-root),
  the task or entry module where authority enters.
  Inference is designed to propose a grant for every entry whose graph links the importing module,
  whether or not that entry calls the code that uses it,
  so importing at the roots keeps each entry's grants to what it wires, and review reads a few files.
- Library code takes capabilities as parameters, through small dependency interfaces,
  the way a function takes its dependencies.
  Tests then pass real handles on a temp directory or plain-object mocks, with no module mocking,
  and a library given fs needs no policy entry of its own, since handing is delegation, not a new grant.
  It also stays runtime-neutral: a library that imports a host module runs only where that specifier resolves,
  and one that takes a `fetch` or a handle's interface as a parameter runs wherever its caller can supply one.
- Name a handle's type with `import type`, never `import {type FsDir}`.
  Under `verbatimModuleSyntax` the second form keeps the import,
  so the host module still links and the library looks like it reaches fs.
- Hand down the narrowest handle (`dir.dir('sub')`, `dir.readonly()`) rather than the module,
  so narrowing happens at the root, where review sees it.
- A path that arrives from outside, like a CLI arg, a config value, or one of Gro's well-known paths,
  becomes a handle at one boundary, an `FsPaths` (`@fuzdev/gro/fs_paths.ts`).
  A composition root builds one from the root and passes it down, `create_fs_paths(fs)`;
  it opens any path, so nothing builds one from a handle.
  It resolves a relative path against `fs.project`, follows the path's symlinks the way `fs.open_dir` does,
  the same inside and outside the project; then its `open_path` hands back `fs.project` for a real path beneath the project,
  or else a handle on its parent, while its other ops open the directory they act in by its own real path
  with `fs.open_dir`, the project's own `fs.project`.
  Its `open_dir_path` returns that directory's handle, `null` when nothing is there,
  so on gro a directory a narrow flag grants, like `--allow-write=out`, is written through it,
  while `fs.project` and an `open_path` result beneath the project hold only what the project's root does.
  It removes nothing: a root that removes builds an `FsRemovablePaths`,
  `create_fs_paths(fs, {cwd: cwd(), home: env.get('HOME')})`, the working directory and `$HOME` read
  through their host modules for the directories its removals refuse,
  and code that takes an `FsPaths` can't remove through one.
  Its `remove_path` and `empty_dir_path` refuse `/`, the project, the working directory, `$HOME` as given and as its real path, and an ancestor of any of them,
  and fail before they act when `$HOME`'s real path can't be read, unless it's missing.
  So on gro any removal or emptying through one given a `$HOME` takes `--allow-read` on `$HOME`, or on its nearest existing ancestor when it's missing,
  and on `gro run` reading `HOME` to give it takes `--allow-env=HOME` too (`gro <command>` reads `HOME` natively).

- The runtime names the host module from this table when it refuses a Node built-in ([resolver](resolver.md#a-node-built-ins-refusal)):

  | Node builtin                                                               | host module      |
  | -------------------------------------------------------------------------- | ---------------- |
  | `node:fs`, `node:fs/promises`                                              | fs               |
  | `node:child_process`                                                       | spawn            |
  | `node:process`                                                             | the process modules |
  | `node:net`, `node:http`, `node:https`, `node:dns`, `node:tls`, `node:dgram` | net              |

### In Gro's own code

How Gro's own `src/lib` follows these rules, module by module.

- Gro's own code imports its host modules relatively (`./fs.ts`), like the rest of its `src/lib`;
  `@fuzdev/gro/fs.ts` is the specifier for every other package.
- Gro's own code reaches every path it names through an `FsPaths`, its well-known paths like `build/` and `.gro/` too,
  and resolves beneath a handle only what it got from that handle, like a listing's entries,
  so confinement applies to those.
- Every library module that reaches the filesystem takes an `FsPaths` or a narrow handle as a parameter,
  and only roots import `fs` and build one: the CLI's entry (`invoke.ts`),
  the builtin tasks that declare no grants, in the bodies their task modules import when they run, and genfiles, while the [generated entry](glossary.md#generated-entry) of `gro <command>` imports `fs` and hands it to `binary_main`, which builds the run's. The default config and Gro's plugins take theirs from the plugin context's `host`,
  which `gro dev` and `gro build` open ([plugin.md](plugin.md)), so loading the config imports none.
- A builtin whose task declares `grants` is no root: it imports no granted host module, as Gro's tasks are exported
  and a granted import would lend its grant to every importer,
  and takes its handles from its `host`, cut from the CLI entry's ([task.md](task.md#a-builtins-host-and-grants)).
- The process modules follow the filesystem's rule: the roots that import `fs`, and the CLI's bootstrap (`gro.ts`),
  import `env`, `args`, `exit`, and the streams, and library code takes what it needs as parameters,
  a plain record, a `cwd` string, the CLI args, or a stream,
  so `fs_paths.ts` reads nothing of the process and imports no host module.
  The observations (`cwd`, `pid`, `runtime_version`) need no grant and lend none, so a builtin that declares `grants` may import one, as `gen`'s task imports `cwd`.
- The CLI's entry opens the run's handles, its `FsPaths` among them, as the `GroHandles` of the
  `InvokeTaskDeps` that `invoke_task` takes first and carries to the tasks a task invokes.
  They never go on a task's context whole; a builtin's `host` holds them cut by its grants
  ([task.md](task.md#a-builtins-host-and-grants)).
  The config loads through a host cut the same way, by the CLI's own grants.
- The rendered `$app/env/public` and `$app/env/private` modules are roots too,
  importing `fs` and `create_fs_paths` to read the `.env` files, and `env`
  for the ambient env, when they run, so a module importing `$app/env/*` shows those reads in its import graph,
  while the loader that renders them, on its worker, never loads the host module.
- Nothing imports Gro's `package.json`, and beside the Node-only bootstrap and loader
  (`internal/node_gro_module_path.ts`, `loader.ts`, and its worker's `internal/loader_worker.ts` and `internal/loader_worker_client.ts`), only `internal/node_platform.ts` reads its own
  module's URL, to find the running Gro ([task](task.md) has the `GroPlatform` that carries it, in the run's `InvokeTaskDeps`).
- A function that reads files outside the directory it's named for takes an `FsPaths` rather than a handle,
  like `library_load_from_repo({fs_paths, git}, repo_dir)`,
  since a repo's `package.json`, `tsconfig.json`, or `.gro/` can be a symlink out of it,
  which a handle on the repo would refuse.
  Where a directory's files come from its own listing or search, Gro opens the directory once
  and reads and writes them beneath its handle.
- The boundary's machinery (`internal/fs_boundary.ts`) resolves symlinks through the `Fs` it's built from,
  `fs.real_path` and a handle's `read_link`, so an `FsPaths` reaches nothing that `Fs` doesn't.
- Gro's library and task code otherwise reaches the filesystem only through the fs host module,
  and starts programs only through the spawn host module, so it can run unchanged where the modules are builtin modules.
- The rest that stays on `node:fs` is Node-only machinery: the loader and the modules it and its worker run
  (`resolve_specifier.ts`, `svelte_config.ts`, `sveltekit_shim_app_env_vars.ts`), the Filer family and the Node module graph,
  the spawn module's `PATH` walk and pin (`internal/spawn_resolve.ts`), the watch host module (`watch.ts`, over chokidar),
  the check of the working directory that `fs.project` and `paths` load from (`internal/cwd.ts`),
  the Node CLI's exec of a `gro run` script (`internal/node_run_script.ts`),
  and the bootstrapping that finds the Gro install to spawn `node` with (`internal/node_gro_module_path.ts`).
- The spawn module (`spawn.ts` and `internal/spawn_children.ts`) is the only code on `node:child_process`.
- Gro's code formats, reads import requests, and matches ignore files through the tsv host module,
  and beside that host module (`tsv.ts`) the Node loader's type strip (`loader.ts`) is the one module importing `@fuzdev/tsv` itself.
- Gro's code reads the process through the process modules.
  Only the host modules' Node implementations and the Node-only machinery read the global:
  the CLI's handlers and the spawn module's internals for `process.on`, `once`, and `kill`, which no module has,
  and the loader for the cwd and the Node options its worker starts with, and that worker for the cwd, the env the Vite config reads, and its `process.on` handlers.
  The runtime has no `process` global, so all of these stay on the Node side.

## Hardening

What the Node implementation of `net` and `watch` keeps. gro's `net` is its own ([above](#net-on-gro)), and `watch` isn't on gro yet. [fs](fs.md#invariants), [spawn](spawn.md#invariants), and [the process modules](process_modules.md#invariants) have theirs on their pages.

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

Where a gap below says what the runtime does, that's built for the modules on gro ([the table](#the-modules)) and the design for the rest.
The types are the runtime's, and the Node implementation runs the same ops,
but Node can't enforce what the runtime does.
It documents each gap rather than weakening the API to match, and its checks are a [guardrail](glossary.md#guardrail) against mistakes, not a boundary:

- Any module can import the `node:` builtin a host module stands for, and the `process` global and the global `fetch` stay,
  so a narrowed handle of any module holds only the code that uses it.
- `fs.project`, spawn's project root, and `cwd()` are the working directory when their module loads,
  so importing any of them throws in a removed or non-UTF-8 working directory.
  The runtime's `fs.project` is the entry's [project root](glossary.md#project-root), and spawn's project root with it,
  so the working directory carries no authority.

[fs](fs.md#the-node-implementations-gaps), [spawn](spawn.md#the-node-implementations-gaps), and [the process modules](process_modules.md#the-node-implementations-gaps) have their own gaps on their pages.

### net

- The hostname is checked, not the address it connects to, so a granted name resolving to a private range, or rebinding between requests, isn't refused, and `*` holds a local host as any other.
- The root handle allows every host, where the runtime's holds only the accepted ones.
- A child's `net` is over the machine's loopback, so any server on the machine answers it.
  Node's resolver gives `localhost`'s addresses, in its order, where gro looks nothing up,
  and a proxy, from `setGlobalDispatcher` or from the environment under `NODE_USE_ENV_PROXY=1`, carries these requests too,
  headers and body, off the machine where the proxy is elsewhere, as it does the global `fetch`'s, unless `NO_PROXY` names the loopback.
- Following relies on Node exposing a `manual` response's status and `Location`, where the Fetch standard filters them behind an `opaqueredirect`.
- A dispatcher placed at undici's global key reroutes every send, as for the global `fetch`, and a missing one rejects rather than sends past it.
- Three of `Request`'s errors are replaced, since each holds the whole URL: `a request's URL holds credentials`,
  `a request has an invalid URL`, and `a request's referrer is an invalid URL`.
  None has a `cause`, where native `fetch` gives an invalid URL one with the code `ERR_INVALID_URL`.
- Beside native follow, following differs in these ways, each for the reason given:
  - a response after a cross-origin hop has `type` `basic`, not `cors`, and a `no-cors` one isn't opaque, since each hop is its own request;
  - a `Request` carrying a stream body is buffered and replayed, where native follow rejects, since a `Request`'s source isn't observable from JS.
    It buffers whether or not a redirect comes, so a large upload streams through `init`, where a stream is refused as native follow refuses one;
  - a redirected request with `integrity` rejects unless every hop's body matches, since the integrity check runs on each hop's response, not only the last;
  - a `Location` with a scheme other than HTTP(S) is `not_granted` rather than a `TypeError`;
  - a `Location` holding credentials is refused in every `mode`, where native follow refuses it only in `cors`, since each hop is a `Request`, which takes none in its URL;
  - a redirect's own `Referrer-Policy` isn't applied to the next hop, since no consumer needs it, while the caller's own `referrer` and policy carry.
- Intrinsics stay pollutable. `fetch`, `Request`, `Headers`, `URL`, and `Object`'s functions are copied at load,
  so a `fetch` replaced before the module loads is the one called, but code that patches their prototypes after the module loads runs inside these ops,
  and a `Response` is a real one, so awaiting it adopts a polluted `then`.
- `Object.prototype` stays reachable. undici's init dictionary reads a key the init doesn't own through it, and undici's `Client` and `net.connect` read their connection options through it,
  so a polluted `Object.prototype` can change the connection, including its destination, through options like `socketPath` and `lookup`.
  That is part of this module being advisory, as any holder of a handle can already call the global `fetch` or `node:net`, and no list of polluted keys could be complete.
  Every send names `redirect` and the dispatcher, so an ordinary option or a `Request` can't reroute or follow.

### tsv

- The module is over the N-API binding, `@fuzdev/tsv`, which loads a native addon through `node:module`,
  and reads its options as data before handing the binding a bag of its own,
  so a proxy and a getter are refused on both runtimes, where the binding alone would run them.

### blake3

- The module is over `@fuzdev/blake3-wasm`, so a hasher's state is in the WASM module's memory,
  released when the hasher is collected, by the package's `FinalizationRegistry`, and each input is copied into that memory to be hashed,
  where the builtin module reads it in place.

### watch

- `watch.dir` tells a real handle by the registry in `internal/fs_handles.ts`, as `spawn` does,
  so code importing that file by its path can register any object and watch the path it names.
  The runtime's builtin module tells a handle by the brand the host gave it.
- The watch is bound to the directory's path, as an fs handle is, so a moved watched directory ends the watch as a removed one does.
- Chokidar checks an entry with `lstat` and then watches and reads it by path, so a directory swapped for a symlink in between is watched through the link.
  The watcher checks each path before chokidar descends into it and before reporting it: the root still the directory the watch started on (by device and inode),
  and each directory on the way still a directory, not a symlink.
  That's a check then a use, as fs's walk is, so a swap between the two escapes,
  and chokidar can be left watching the directory a swapped-in link points at, never beneath it,
  and the directories beneath one renamed away for the link, their events dropped.
- The root is told apart by device and inode, which a filesystem can reuse: on ext4 a watched directory removed and another made at once at its path usually gets its inode,
  and the watch then goes on in the new one, the directory the handle's path names, before the watch is in place or after.
- An entry replaced at once by one of another type can go unreported, with no `rescan`:
  a file or symlink replaced by a directory brings neither its own `delete` nor an `add` for the directory, and what's made in it later isn't reported,
  and a directory replaced by a symlink, or without `recursive` by a file, is only an `update` of the new entry, with nothing for the entries it held.
- One directory's events can arrive out of order when they happen close together: creating one file and then deleting another can report the `delete` first.
- Chokidar gives the watcher's check a path with each `\` made a `/`, so a directory with a `\` in its name can go unreported and unwatched,
  and so can a file `a\b` beside a symlink `a`.
  `watch.dir` refuses a directory whose own path holds a `\` with `io_error`, as chokidar would watch the path with each `\` made a `/`.
- Names are decoded as UTF-8 by Node, so a name that isn't UTF-8 may go unreported, or arrive with `U+FFFD` in place of its bytes,
  naming no entry the handle reaches, and listing its directory through the handle fails with `io_error`.
- Node exposes no kernel overflow, so a `rescan` comes only from `max_pending` and a directory that couldn't be watched, never from events the kernel dropped.
  A directory that can't be read when the watch starts stays unwatched after it's readable, though an entry already in it may arrive as an `add`.

## Native requirements

Each handle holds a native resource of its own, and every confinement decision is the host's; `fs` makes each in the op that acts.
The builtin module's JS reads nothing and decides nothing: it reaches intrinsics only through the runtime's own references,
taken before any user code ran, and hands on only what the host made natively.
So code that patches an intrinsic changes nothing a builtin module holds.
It shares no source with the Node implementation: the cases run under both runtimes hold the two to one behavior.

Where the host copies a string or a `Uint8Array` handed to a builtin module before it acts on it,
a copy whose memory can't be had throws or rejects with a `RangeError` the program can catch, and the run goes on
(a string `fs` writes is an `io_error`, [case by case](fs.md#case-by-case)).
That holds where memory is refused, at a data limit (`ulimit -d`), and it's no bound on what a run takes:
a kernel that grants more memory than there is ends the process as it's used,
and what else an operation allocates, a formatter's output or the text of what a program printed among it, can end the process when it can't be had.

### How a builtin module is made

A builtin module is no part of the startup snapshot: its exports are made natively, by a script that only asks the host for them,
run when a run first imports the module, from V8's cache of it that a snapshot build carries,
so a run that imports none pays for none, and `gro eval`, which imports none, never does.
That first import can come after user code has patched the intrinsics, which change nothing the module holds and are never called by it ([native requirements](#native-requirements)).
A builtin module declares no types of its own: its types are the Node module's, and a test holds each one's exports to that module's declarations, the same names, each the same kind of member (a function, data, a handle, a class), each kind of handle's methods those of the Node interface its handles implement, and each function of a `length` its declaration allows, for every builtin module.
A set of cases run under both runtimes holds each builtin module's values to what the Node module's are,
their shapes, property descriptors, and what throws, but where a case names a difference by design.
A builtin module's namespace has a `default` export of `undefined`, where a Node module has none.

### Error classes on gro

On gro an error module's class and guard are the runtime's own, made the first time a run needs them, never at a start that doesn't,
and held by the runtime, so the module exports the class its host module's operations throw.
An instance is what the Node class's is: an `Error` (`Error.isError`, a stack, `structuredClone` and JSON as an `Error`'s),
with its own `name`, `kind`, and target, and `cause` when the options give one, whose class and prototype are frozen
and inherit from the realm's own `Error`, whatever the global of that name has become, and which a class of the program's can extend.
Its `message` is `kind: target`, as on Node, and the constructor takes no message ([the modules](#the-modules));
the target is what its module's page or section says (for an `EnvError`, the variable's name, never its value), and the detail of a failure, when it has one, is its `cause`.
The constructor converts its kind and target to strings, and reads its options' `cause`, as the Node class does,
but a `new.target` that is a proxy (from `Reflect.construct`) has its `prototype` read once more, first, before the arguments are converted,
and a subclass's constructor frames stay in the instance's stack, where Node leaves them out.
The guard (`is_env_error`) recognizes an instance of the class, or of a class of the same name, by its prototype chain, as on Node,
but it runs no code of a caller's: a proxy is no error of the family, nor is a value with a proxy on its prototype chain or on its constructor's,
where Node runs their traps (and throws for a revoked one),
and it reads `constructor`, the constructor's `name`, and `kind` only as data properties, so an accessor there is no match, where Node calls the getter.
The class's and the guard's source text are native code's.
The guard is frozen, as every function of a builtin is, its `length` and `name` not configurable, where Node's isn't.

## Designed

What the runtime's host modules don't have yet. [status](status.md) is the one table of what's built and what isn't, each row naming the doc that owns it.
The [policy file](authority.md#the-policy-file) accepting `env` and `spawn` for a package is designed too.

### net

- Name the address a host is reached at in the flag, so a machine on the local network is reached by its name with nothing looked up.

### watch

- Watch the handle's directory by a descriptor opened beneath its root's, opening each subdirectory beneath its parent's descriptor
  (`O_DIRECTORY | O_NOFOLLOW`) and adding its watch through that descriptor, never a path (`IN_DONT_FOLLOW`, `IN_ONLYDIR`),
  and name each event by the watch it came from, so a symlink swapped in is never watched through and nothing is resolved after the scan.
- Keep watching a watched directory that's moved, as the watch's descriptor keeps it, and end on its removal (`IN_DELETE_SELF`).
- Report `IN_Q_OVERFLOW` as a `rescan` of `''`, and a subdirectory whose watch can't be added as a `rescan` of it.
- Scan a new subdirectory once its watch is added, reporting an `add` for each entry found, so a directory filled before its watch lands still reports its entries.
- Read names as bytes, a name that isn't UTF-8 a `rescan` of its directory rather than a lossy path.
