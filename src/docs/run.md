# run

> `gro run <file>`: what it loads, what the global scope holds,
> how a run fails, and the exit codes

> **status**: built; the reference for gro as built.
> [Install](runtime.md#install) says how to install the binary,
> the README's [Develop](../../README.md#develop) section how to build it,
> and [runtime](runtime.md) has the design it grows into.

The sections up to [case by case](#case-by-case) are the contract, what a run reaches, loads, and reports.
That section holds each rule's cases and where a run differs from Node, and [designed](#designed) what isn't built.

## Usage

```bash
gro run <file> [args...]   # a .js, .mjs, .ts, or .mts module, relative to the working directory or absolute
gro run --allow-env=HOME,NO_COLOR <file>   # the env host module, with these two variables
gro run --allow-read=../data --allow-write=out <file>   # fs reads ../data, and out/ is a write root
gro run --allow-temp <file>   # fs.temp_dir makes fresh directories under the OS's temporary directory
gro run --allow-net=api.example.com,localhost:3000 <file>   # net.fetch reaches these hosts, the second the machine's own port 3000
gro run --allow-net='*' <file>   # net.fetch reaches every host at a public address
gro run --allow-run=git,node --allow-run-env='APP_*' <file>   # spawn makes these programs, each may be passed what APP_* covers when its pass_env names it
gro run --allow-write=target --allow-run-in=target <file>   # spawn.program_in runs what the run builds in target/
gro run --allow-run=cargo --allow-run-write=cargo:target <file>   # cargo writes target/, and runs what it builds there, from a kernel box of its own
gro run -A <file>          # unconfined: every grant at its widest
gro --version              # the version, the git commit, the V8 version, and whether a startup snapshot is embedded
```

`run` reads its own options up to the entry file, the first argument that is neither `help` nor starts with `-`,
and every argument after the file is the script's, passed as written, `--` and `--help` included.
Its options are `--help` (or `help`, as for every command) and the grant flags, in Deno's spelling,
and any other before the file is a usage error, `--allow-all` among them (`-A` is the one spelling).

`gro` keeps these first arguments as its own words:

- `run` and `eval`
- `policy`, which lists the [policy file](authority.md#listing-it)
- `trust` and `untrust`, this machine's trust of the directories outside a project its boxed runs read ([box](box.md#machine-trust))
- `--version`, `--help`, and `help`
- the internal `make-snapshot`, `make-embed`, and `make-script-cache`

Every other command line runs a command of Gro's ([task](task.md#a-command-on-gro)), whether its first argument is a flag, a path, or `--`, or it has none (`gro` alone and `gro -v` alone are answered natively, running no JS).
[The command line](#the-command-line) has `--version`'s line, how a usage error prints, and where a grant flag is refused.

## What a run reaches

A run grants the project's own modules `args`, `exit`, `stdout`, `stderr`, and `fs`, whose root reads the project's tree and writes nothing.

An entry in no project reads and writes its own directory only as a flag names it ([an entry in no project](#an-entry-in-no-project)).
The grant flags widen a run's grants, for that run only, each as [usage](#usage) shows it, and [the grant flags](#the-grant-flags) has each one's rules.

The script reads its arguments as `args`, from `import {args} from '@fuzdev/gro/args.ts'`,
one of the [builtin modules](glossary.md#builtin-module) built so far ([host modules](host_modules.md#the-modules) lists them),
and ends the run or sets its exit code with `exit` and `set_exit_code`, from `@fuzdev/gro/exit.ts` ([below](#errors-and-exit-codes)).
User code can't read stdin (there is no `process` global, `Deno`, or `Bun`) and reads the environment only through `@fuzdev/gro/env.ts`, the variables `--allow-env=` or `-A` grants;
it reads the filesystem only through `@fuzdev/gro/fs.ts`, beneath the project's root, the directories `--allow-read=` names, and those `fs.temp_dir` makes under `--allow-temp` (everything under `-A`),
and writes only beneath the directories `--allow-write=` names and those `fs.temp_dir` makes under `--allow-temp`;
it starts only the programs `--allow-run=` names and those found beneath what `--allow-run-in=` names, through `@fuzdev/gro/spawn.ts` (any under `-A`);
and it reaches the network only through `@fuzdev/gro/net.ts`, the hosts `--allow-net=` names (any under `-A`), and the loopback its programs listen on through a child's `net` ([spawn](spawn.md#a-childs-net)): the run's own, or under `-A` the machine's.
Its packages match the `development` condition unless `NODE_ENV` is `production` ([resolver](resolver.md#specifiers)),
which gro reads as the run starts and grants to no code, so the script learns only which file loaded.

Those are the runtime's own checks. Under them the run is in a kernel box, where an exploit of the engine lands.
It needs Linux with Landlock at ABI 6 (Linux 6.12) or later and a snapshot build.
[box](box.md#gro-run) says what it reads and writes, and what it leaves open, `.env*` in the project among it.
When a run fails after a program it started did, it ends with a note naming the walls, since one may be why ([box](box.md#when-a-command-hits-a-wall)).
`-A` runs in no box and says nothing.
Each program a run in its box starts runs in a kernel box of its own inside the run's, and reaches what that box holds,
since most programs can be made to run code by their arguments or environment, a shell, git, and cargo among them ([the grant flags](#the-grant-flags)).

Where the box can't go up, the run is refused, exit 2, before anything runs:

`error: gro run refuses to run in no kernel box, where only the runtime's own checks hold its grants, unless GRO_FALLBACK=all: <why>`

Under `GRO_FALLBACK=all` it runs in no box after a `note:` that says why, and the programs it starts run in none either.
A `GRO_FALLBACK` naming no policy is refused, as for a command of Gro's, except under `-A`, which doesn't read it.

There are no resource limits, the JIT is on,
and console output reaches the terminal unescaped: it's the program's own, and can imitate gro's lines, an `error:` or a `hint:` among them.

The event loop drains before the run ends, so timers and pending promises complete,
and a top-level `await` on a promise nothing settles or waits on ends the run as an error, not a hang;
a call's child is waited on until it ends, so a run awaiting a child that never ends waits for it, as on Node.
When the run ends, by `exit`, an uncaught error, or its event loop's end, every child it started and hasn't reaped is killed, with the process group the child leads.

Linux x86_64 only.
[Before anything runs](#before-anything-runs) has what else is refused there, and [the process](#the-process) its descriptor limit and its diagnostic variables,
one of which, in a run in no box, names a file the process writes outside every grant.

## What loads

- `.mjs`, `.ts`, and `.mts` modules, and `.js` modules under a `package.json` with `"type": "module"`.
  A `.js` file without one is refused, never sniffed.
  A module larger than 16 MiB is refused as it's read, before any of it is parsed or stripped.
  A world-writable directory (other-write, like `/tmp`) ends the search for it, and for every `package.json`:
  no `package.json` or `node_modules` in it is read,
  and a package installed through one is refused ([resolver](resolver.md#departures-from-node) lists the reads it refuses).
  TypeScript is stripped of its types in process ([typescript](typescript.md)).
- Relative and absolute specifiers with their full extension,
  and bare specifiers through a package's `"exports"` in `node_modules`,
  searched from the importer up to its project root ([resolver](resolver.md)).
  Every module stays inside its project's or package's root, checked on its real path,
  and each refusal names the path, the root, and a fix
  ([resolver](resolver.md#departures-from-node) has the rules,
  and [roots and origins](resolver.md#roots-and-origins) an entry inside `node_modules`).
  A module's `import.meta.url` is its real path, after symlinks.
- The [builtin modules](glossary.md#builtin-module), `@fuzdev/gro/<name>.ts`, which gro resolves ahead of package lookup:
  `args`, `exit`, `stdout`, `stderr`, and `fs`, granted to the project's own modules by every run, `env`, `net`, and `spawn`, granted only by a flag,
  and `cwd`, `pid`, `runtime_version`, `blake3`, `tsv`, and the error modules, which need no grant.
  A package's import of one that needs a grant is refused when the graph links, unless the run is under `-A` or the [policy file](authority.md#the-policy-file) accepts it,
  which it can for `args`, `exit`, `stdout`, `stderr`, `fs`, and `net` alone.
  Another specifier of `@fuzdev/gro` loads a module of Gro's library from the binary's own copy, never from a package, or is refused naming why
  ([the builtin modules and Gro's library](#the-builtin-modules-and-gros-library) has each).
- A `./x.js` specifier whose file is missing while `./x.ts` exists is refused with a hint naming the sibling,
  as is `.mjs` beside `.mts`, and an extensionless specifier gets a hint naming the file it likely meant.
- A `.json` file, imported `with {type: 'json'}`, as a JSON module ([import attributes](#import-attributes)).
- Refused with the reason are
  any other extension (`.cjs`, which is CommonJS; `.wasm`, [not yet](#designed)), `.cts`, `.tsx`, declaration files, Svelte modules,
  `node:`, `npm:`, `jsr:`, `https:`, every other scheme but `file:`, and a `#` import that maps to a package or builtin module rather than a file
  ([resolver](resolver.md#imports)).
  The host's own modules (`ext:`) and the builtin modules' URLs (`builtin:`) are among the refused schemes:
  none loads into user code by a static `import`, `import()`, or `import.meta.resolve`.
  A Node built-in's bare name, like `fs`, is refused as its `node:` specifier is, ahead of any package of that name, as Node resolves it ahead of `node_modules` ([resolver](resolver.md#specifiers)).
- An `import()` inside code compiled from a string is refused, whatever it names ([code compiled from a string](#code-compiled-from-a-string)).

## The global scope

The ECMAScript globals, including `Intl`, `Temporal`, and `WebAssembly`, plus these web globals:

- `console`, `queueMicrotask`, `structuredClone`, `performance`
- `setTimeout`, `clearTimeout`, `setInterval`, `clearInterval`
- `URL`, `URLSearchParams`, `URLPattern`
- `TextEncoder`, `TextDecoder`, `TextEncoderStream`, `TextDecoderStream`, `atob`, `btoa`
- `ReadableStream`, `WritableStream`, `TransformStream`, their readers, writers, controllers, and queuing strategies
- `Blob`, `File`, `CompressionStream`, `DecompressionStream`
- `Headers`, `Request`, `Response`, and `FormData`
- `AbortController`, `AbortSignal`, `Event`, `EventTarget`, `CustomEvent`, `ErrorEvent`, `PromiseRejectionEvent`, `DOMException`
- `crypto`, with `crypto.getRandomValues`, `crypto.randomUUID`, and `crypto.subtle.digest` alone, for SHA-1, SHA-256, SHA-384, and SHA-512

Absent by design are the [authority globals](glossary.md#authority-globals), `fetch`, `WebSocket`, and `EventSource` among them,
which would reach outside the run ([designed](#designed) has where each goes).
Absent until a consumer needs them, with no grant involved, are, among others, the rest of Web Crypto (`SubtleCrypto` past `digest`),
`self`, `navigator`, `location`, `reportError`, `MessageChannel`,
`MessagePort`, and `FileReader`.
The global object isn't an `EventTarget`, so there's no `addEventListener('unhandledrejection')` or `addEventListener('error')`.
The global object is extensible, so a program can install a global of its own, and a free `fetch` is a plain `ReferenceError`,
which the run's report follows with a hint naming the import ([a hint for another runtime's global](#a-hint-for-another-runtimes-global)).

`crypto.getRandomValues` and `crypto.randomUUID` draw from the operating system's random source, as V8's own seeds do, with no grant, as `Math.random` needs none:
randomness reaches nothing outside the run, so it's on the determinism axis, which [eval](eval.md#determinism) denies, and not a grant.

`import.meta` has `url`, `main`, `resolve` (one argument), `filename`, and `dirname`.
`import.meta.resolve` runs the same strict resolver as an import,
so unlike the web's it throws a `TypeError` for a file that's missing or refused.

[The globals](#the-globals) has when a group's code loads, where `Headers`, `Request`, `Response`, `FormData`, and `WebAssembly`'s streaming functions differ from the web's and Node's, where events, `Math`, `structuredClone`, and `crypto` differ from Node, and what `import.meta.resolve` returns for a package.

## Errors and exit codes

Errors print to stderr prefixed `error:`.
An uncaught error prints `Uncaught Error: message`, read `Uncaught (in promise)` for a module's top-level throw
or an unhandled rejection, then V8's frames as `at file:///path:line:column`,
then each `cause` as `Caused by:` with its frames.
[The report](#the-report) has which error is reported when several are pending, how an `AggregateError` prints, and what's escaped.

A module that fails to resolve, load, or strip prints its reason without `Uncaught`
(`error: cannot resolve '…' from …`), and a refused TypeScript construct names itself, a fix, and its position.
A dynamic `import()` of such a module rejects with an error the code can catch, a `TypeError` with the `code` `'ERR_MODULE_NOT_FOUND'`,
an I/O failure reading the resolved file's included.

A refusal fails the run: when gro refused an `import()` by one of its rules, or a builtin module refused a call for a grant its handle doesn't hold,
the run exits 1 where it would have exited 0, whether or not the program caught the refusal.
After the run's own error, stderr lists the first refusals and counts the rest, then hints at what would let one through, where a flag, a policy entry, or a change to the code would.
A refusal because nothing is there to load, or because a feature isn't supported, fails nothing, so probing for an optional dependency still exits 0
([a refusal fails the run](#a-refusal-fails-the-run) has which is which, the list, and the hints).

`gro` applies no source maps, as Node doesn't by default, so a position always names the code that ran,
in a stack, a report, and a failed import's position alike (its vendored `deno_core` is patched to apply none).
TypeScript needs none, since the type strip blanks types to whitespace,
so every line and UTF-16 column is the source's.

`console.log` and `console.info` write to stdout, `console.warn` and `console.error` to stderr,
inline, through the path `@fuzdev/gro/stdout.ts` and `stderr.ts` write by, so the run's output keeps program order across them ([the console](#the-console)).

| exit           | when                                                                                                                                                         |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 0              | the module ran to completion with no code set, or called `exit()` with none set, or `--help` or `--version`                                                  |
| the program's  | the code given to `exit(code)`, or the one `set_exit_code` set when the module then ran to completion or called `exit()` with none: an integer from 0 to 255 |
| 1              | the module threw, rejected a promise no one handled, left a top-level `await` unsettled, an import failed to resolve, load, or strip, or the runtime failed to start, or a run that grants a program couldn't make ready to start one, whatever code `set_exit_code` set; or an `import()` was refused by one of gro's rules, or a call for a grant its handle lacks, caught or not, in a run that would have exited 0 |
| 2              | a refusal before anything runs, a usage error, or an entry that doesn't resolve, each listed in [exit 2](#exit-2) |

A command line that starts with none of gro's own words, but for the grant flags [the command line](#the-command-line) refuses before those words, runs a command of Gro's ([task](task.md#a-command-on-gro)),
in the run's kernel box, and exits with Gro's code as a run does,
`2` when it's refused before anything runs, `1` when it can't start or a step of its box fails,
and the Node gro's code when it falls back ([box](box.md#how-it-goes-up) lists each case).

A program's code passes as it is, so `1` and `2` are shared between the program and gro's own failures.
[Exit codes and signals](#exit-codes-and-signals) has the rest.

## Case by case

### The command line

`--version` prints one line, `gro <version> (commit <sha>, V8 <version>, snapshot)`.
The version is Gro's, the `version` of its `package.json`, which `cargo xtask build` stamps,
and a binary from a plain `cargo build` names Cargo's `0.0.0`, which never moves.
The commit is the full SHA the binary was built from, with `-dirty` appended when the working tree differed from it,
untracked files included and the bench's history file excepted;
`cargo xtask build` embeds it, and a binary from a plain `cargo build` embeds none (`commit unknown`).
The last part is `no snapshot` for a build without a startup snapshot.

A usage error that names an argument, an unknown option or one that isn't UTF-8, prints it only up to its first `=`, marked `=…`,
one that starts with `--allow-net` only up to where the flag's name ends, `=` or not,
with control characters, the line and paragraph separators, and format characters (Unicode's `Cf`: zero-width ones, the soft hyphen, the byte order mark, the bidirectional controls) escaped as `\u{…}`,
so what follows a `=`, which could be a value, never reaches the terminal, and neither does a raw control character
(a name `--allow-env=` or `--allow-run-env=` can't grant is echoed only for a `*`, escaped, and never when it holds a `=`;
a name `--allow-run=` can't grant is a program's, echoed escaped).
Arguments the command-line parser refuses before `run` reads its own, an unknown flag of `eval` or one after `gro --version`, `--help`, or `help` among them, print as
`error: invalid arguments to gro eval: <the arguments>` (or `to gro:`) and `Run gro eval --help for more information.`,
the first 16 arguments each printed by that rule and cut past 80 characters, then a count of the rest, and no other text, so the message doesn't say which argument was wrong;
`eval` given no module, with nothing else wrong, prints `error: a module to evaluate is required` instead of that first line;
a file whose name starts with `-` goes after `--`.

A grant flag (`-A`, or any argument starting `--allow-`) before one of gro's own words is refused, exit 2.
Before any word except `run`, none of which takes one, it's refused before anything reads the project, printing as
``error: -A comes before the command, and `gro eval` takes no grant flags``, the first flag printed by that rule.
Before `run`, as in `gro -A run x.ts`, the command line is a command of Gro's, whose pre-pass refuses it, exit 2,
saying grant flags go after the command word, like `gro run -A` ([box](box.md#how-it-goes-up)), or, for a flag that takes a list and has no `=`, that it takes one.
`gro policy`, `gro trust`, and `gro untrust` take no arguments and no flag but `--help`, each refused as argh's refusals are, `error: invalid arguments to gro <the word>: <the arguments>`.

### Before anything runs

A project root that is or holds the home directory, found by a `package.json` or a `node_modules` at or above the entry (a stray `~/package.json`),
is refused before anything runs, short of `-A`, naming what made it the root;
an entry in no project is never refused, its own directory read, by the run and by every program it starts, only as a flag names it.

A binary from a plain `cargo build`, with no snapshot, runs only from its build tree, refuses every command of Gro's it would run in its box, and refuses `gro run` but under `GRO_FALLBACK=all`, which runs it in no box, saying so ([develop](/README.md#develop) has the build).

### An entry in no project

An entry in no project is one with no `package.json` at or above it, short of a world-writable directory ([type markers](glossary.md#type-marker), which only mark a module type, don't count).
Its own directory is its root, which it reads and writes only as a flag names it (`--allow-read=.` from that directory, which a refusal there hints).
Its modules load from the import graph the run reads before it starts, each module an import names by a string literal, static or `import()`.
So an `import()` of a name built at run time or of a module no string literal names, and a JSON module, which that read never takes, load only from a directory `--allow-read=` names, and are refused otherwise, failing the run, with that hint.

### The grant flags

These flags widen a run's grants, for that run only.
Each but `--allow-temp` and `-A` takes a list after `=` (`--allow-run-write` after its program's `:`), separated by commas, and is repeatable, its lists joined.
One of these given bare, an empty list, an empty item (`--allow-env=A,`), and an item holding a NUL byte are usage errors.
`~` isn't expanded, and most shells leave it as written after a flag's `=`, where a directory named `~` would be `./~`:
a path or a program's name that is `~` or starts with `~/` is a usage error too.
Name the home directory in a path as `$HOME`, like `--allow-read=$HOME/data`, and grant a program under it by its directory, like `--allow-run-in=$HOME/bin`.

#### --allow-env

`--allow-env=A,B` grants `@fuzdev/gro/env.ts` to the project's modules, its root handle reading exactly those variables.

- Each name is exact and case-sensitive, held to the rule the module's `narrow` holds a name to:
  not empty, no NUL byte, no `=`, and no `*`, which names no glob. A name breaking it is a usage error.
- A bare `--allow-env` is never Deno's grant of every name.
- `gro` reads the granted variables once, as the run starts, before any of the run's code, and never again.
  A value that isn't UTF-8 is read with U+FFFD in place of each invalid sequence, as Node reads one.

#### --allow-read and --allow-write

`--allow-read=a,/b` grants `@fuzdev/gro/fs.ts` reading these directories, and `--allow-write=a,/b` writing them,
beside the project's root, which `fs` reads with neither (but [an entry's in no project](#an-entry-in-no-project)) and writes only when a directory holding it is written.

- **A path** is relative to the working directory or absolute, and one holding a comma can't be listed.
  Each must be a directory when the run starts, under `-A` too:
  a path missing, a file, or one gro can't look at is a usage error naming it as resolved, before anything runs.
- **A path through a symlink**, one whose real path isn't its text resolved against the working directory with `.` and `..` read by their text, is noted on stderr before the program runs:
  `note: --allow-read=<as typed> grants <real path>`, both escaped, since a path copied from a refusal is the program's text and can lead elsewhere through a symlink.
  Every symlink is noted, a symlinked home's included.
  The working directory is read as its real path, so a relative path through no symlink notes nothing, and `-A` notes nothing.
- **`/proc` is the run's own.** `--allow-read=/proc`, or of a directory in it or holding it like `/`, gives the run a [process list of its own](box.md#the-runs-process-list), which is what `/proc` then shows.
  Where the machine refuses it one, the flag is refused, exit 2 ([how a machine allows it](box.md#how-a-machine-allows-the-list)); `-A` reads the machine's.
- `fs` opens each, by the real path it had as the run started, when the run first imports `fs`,
  and every op through one moved or replaced before then fails ([fs](fs.md#on-gro)).
- **Write doesn't imply read.** A directory only written is read by no read op, though `fs.open_dir`, `dir()`, and a write can still tell whether something is there,
  and a handle's `path`, its real path, where a directory symlink in it leads.
  A directory written inside one read is read too.
- **Write through a handle opened there.** A handle reads and writes as the directory it was opened on, never more,
  so a program writes a granted directory through a handle `fs.open_dir` makes on it, never through `fs.project` or a handle made from it ([fs](fs.md#scopes)).
  The exception is a grant of the project's root itself, `--allow-write=.`, when `fs.project` and the handles made from it write the project.
  One holding the root, like `--allow-write=..` from it, is refused in the run's box, exit 2.
- **A move between two written directories fails** in the run's box where the host allows it [mounts of its own](box.md#the-runs-mounts), `io_error` with the kernel's `EXDEV`, where neither holds the other, since each is one. A `copy` works.

#### --allow-temp

`--allow-temp` grants `fs.temp_dir` making fresh directories under the OS's temporary directory,
each a root the run reads and writes, added as the run goes, and nothing else of the temporary directory, which the run neither reads nor writes.

- In the run's box each is made in the run's private directory there (`$TMPDIR/gro-<pid>-<start>/`, the pid the run's in its own process list where it has one, or with `-1` and on after it where that name is taken), which `TMPDIR` names to the run,
  and one never disposed of stays until a later run that makes its own private directory sweeps it
  ([fs](fs.md#case-by-case) has the directory's lifecycle).
- It takes no value: `--allow-temp=` with anything after it is a usage error, its value never echoed.
- `gro` reads the temporary directory as Node's `os.tmpdir()` names it, the first of `TMPDIR`, `TMP`, and `TEMP` set and not empty, else `/tmp`,
  once as the run starts and only for a run that grants it, so a run that doesn't learns nothing of where it is.
  `gro` holds that directory to the real path it had then, so a symlink a run makes on its way is refused, never followed.

#### --allow-net

`--allow-net=api.example.com,localhost:3000` grants `@fuzdev/gro/net.ts` to the project's modules, its root handle reaching exactly these hosts ([net](host_modules.md#net-on-gro)).

- **A host** is a hostname, which is every port of it, or `hostname:port`, and grants `http:` and `https:` alike.
  It's that name alone, so `example.com` doesn't cover `www.example.com`, and it's normalized as a URL's is (case, IDNA, the forms of an IP address, one trailing dot).
  An IPv6 address goes in brackets, `[::1]:3000`.
- **`'*.example.com'`** is every name under `example.com`, at any depth, on every port, or on one as `'*.example.com:443'`. It isn't `example.com` itself, which is named beside it.
  The `*` is the whole first part, before a name and not an address: any other `*` in a host, like `a.*.com` or `*github.com`, is a usage error, but for `'*'` alone. Quote it, as `'*'` is.
  Under a shared domain, like `*.github.io`, anyone can own a name, so a grant of it reaches whoever takes one, and `*.com` is wider still.
- **A name reaches public addresses only**, whatever it resolves to: loopback, private networks like `10.0.0.0/8`, link-local ones, a cloud's `169.254.169.254` among them, and every other range that isn't globally routable are refused.
  `localhost` is the exception, and reaches loopback alone. No `*` names it, `*.localhost` included.
  Any other address is reached only as itself, named in the flag, like `--allow-net=192.168.1.20:8080`.
- **`localhost` is the machine's loopback**, never the run's own, so it doesn't reach a server the run started: that takes the child's `net` ([spawn](spawn.md#a-childs-net)).
  It doesn't cover `127.0.0.1` or `[::1]`, which are hosts of their own.
- **`'*'`** is every host at a public address, on every port. Quote it, since some shells expand it or refuse it bare.
  It joins with what else is named: `--allow-net='*',localhost:3000` adds one port of the machine's loopback.
  A refusal's `cause` says what a name resolved to, so a run granted `'*'` can learn which names your network's DNS gives a private address, and which address.
- A host given with a scheme, a path, or credentials is a usage error, and so are one holding a `=` and a port the Fetch standard blocks, like 25.
- **A host it names can be sent whatever the run reads**, and a run in a project reads all of it, its `.env*` files included, with no other flag. So name only hosts you'd trust with those.
  Beside a program, that's also whatever the program prints, and it reads more than the run does: `/etc`, and `git` your git config with any token in it ([box](box.md#what-a-commands-box-admits)).
- **A server the run asks can send it to any other host named**, by a redirect, and the run reads the answer: under `--allow-net='*',localhost:3000` any server it asks can have it ask that port.
  `net.narrow` holds a fetch and its redirects to fewer hosts, and to public ones alone with `net.narrow({hosts: ['*']})`.
- **Beside a program**, by `--allow-run=` or `--allow-run-in=`, and in a project whose root is `/`, it needs the run's own process list, and is refused, exit 2, on a machine that makes none ([box](box.md#namespaces) has when, and [how a machine allows it](box.md#how-a-machine-allows-the-list)). `-A` asks for none.
- **The programs the run starts get none of it**: each still reaches the run's own loopback at most ([box](box.md#namespaces)).
- **A package's modules get none of it by the flag alone**: one reaches the hosts named both here and by its entry in the [policy file](authority.md#the-policy-files-rules), `localhost` and any address that isn't public among what both have to name.
  Without an entry, the project's code hands one a narrowed handle or its `fetch`. `-A` grants a package every host.

#### --allow-run

`--allow-run=git,./bin/tool` grants `@fuzdev/gro/spawn.ts` to the project's modules, its root handle making programs of exactly those names.

- **A name** is exact, as a program asks for it:
  a bare one is found on `PATH`, absolute entries only and never a `node_modules/.bin`, and one holding `/` beneath the project's root.
  A `*`, an absolute name, and one holding `/` that climbs above the project's root by `..` are usage errors.
  A program under the home directory runs from an exec root, like `--allow-run-in=$HOME/bin`, through `spawn.program_in`.
- **Each name is pinned** as the run starts, once the entry has resolved and before any module evaluates, to the file it finds and that file's real path ([spawn](spawn.md#pins)),
  a script at a `node_modules/.bin` name with the `node` it runs under, read from its `#!` line, which must name `node` through `/usr/bin/env`.
  A name that finds nothing is no error, and `find` returns `null` for it.
- **What a child may be given** is read then too, once, and only for a run that grants a program:
  `PATH`, `HOME`, `TMPDIR`, `TERM`, `NO_COLOR`, `FORCE_COLOR`, what `--allow-run-env=` names,
  and what `git`, `cargo`, and a rustup program may each be passed with no flag.
- **Each program runs in a kernel box of its own** inside the run's ([box](box.md#gro-run)):
  - it writes only a temporary directory of its own and what `--allow-run-write=` names for it;
  - it reads what the run's box reads, except that the directory of an entry in no project, the program's working directory included, is read only as a flag names it (`--allow-read=.` from there);
  - git's home config is read only when `--allow-run=` names `git`, cargo's files only when it names `cargo`,
    and rustup's only when a program it names is rustup's, like a rustup `cargo`;
  - any other program installed under the home directory reads its own files only as a flag names them.
- **A granted program reaches what its box holds**, since most can be made to run code by their arguments or environment, a shell, git, and cargo among them,
  and the root's `env` values set any variable for a program. Hand library code a narrowed root, which refuses `env` values.

`cargo` needs only its writes named, `--allow-run=cargo --allow-run-write=cargo:target`, rustup's `cargo` too:

- The box reads its config files, its registry and git checkouts, and rustup's toolchains, never its `credentials.toml`,
  and runs the build scripts and tests it builds ([box](box.md#what-git-cargo-and-rustup-read), [a box for each tool](box.md#a-box-for-each-tool)).
- The directories must exist as the run starts, and the registry is read only, so a dependency must be unpacked there already.
  `Cargo.lock` must be there and current too, since a flag naming `target` alone doesn't let cargo write it.
- A build directory cargo's config puts outside the project (`build.build-dir`, `build.target-dir`) is a write too, and cargo fails naming it until `--allow-run-write=cargo:` does.
  One other projects share, named whole, lets this project's build scripts write what their builds run.
- To keep `build.build-dir`'s files in the project instead, set `CARGO_BUILD_BUILD_DIR` in the `env` the script passes cargo to the target directory the flag already names,
  like `spawn.program('cargo', {env: {CARGO_BUILD_BUILD_DIR: 'target'}})`, relative to cargo's working directory. That build reuses nothing from the directory outside.

#### --allow-run-in

`--allow-run-in=target,../tools` grants `@fuzdev/gro/spawn.ts` to the project's modules with these directories as exec roots, listed as `--allow-read=` lists its own:
`spawn.program_in(dir, name)` and `find_in` find a program beneath an fs handle's directory that lies beneath one, and refuse any other directory `not_granted`.

- Each is checked to be a directory as the run starts, then opened by its real path, beside the pins, and held to the directory it named then,
  so one replaced between is refused ([spawn](spawn.md#programs-beneath-an-exec-root)).
- One that is also a directory `--allow-write=` grants runs what the run writes there, so a run granted both can write a program and run it.
- A program found beneath one runs in a box of its own, as `--allow-run=`'s do.

#### --allow-run-env

`--allow-run-env=A,CARGO_*` lets the programs `--allow-run=` grants, and those found beneath what `--allow-run-in=` grants, be passed these variables, when a program's `pass_env` names them.

- Each is an exact name, or a `PREFIX_*` glob, which covers every name it starts and lets `pass_env` name a glob within it.
  A `=`, a `*` before a name's end, and `*` alone, which would pass every variable without saying so, are usage errors.
- It's a usage error without `--allow-run=` or `--allow-run-in=`.
- `gro` reads each exact name by name, and the whole environment only when a glob is granted, as `GIT_*` is to a run granted `git`, keeping what a glob covers,
  so the run hands its code no variable it could pass no child, though its process's environment keeps every variable it started with ([box](box.md#the-environment)).
- A script reads none of them: the spawn module gives a child what its program's options name, and no member returns a value.
- A variable of the base set needs no grant: `pass_env` may name one exactly, since every child is given it.
- Neither do these, for that program alone, granted by `--allow-run=`:
  - `GIT_*`, `XDG_CONFIG_HOME`, and `SUDO_UID` for `git`. `GIT_*` covers more than git's paths:
    a command like `GIT_SSH_COMMAND`, and a config value like `GIT_CONFIG_VALUE_0`, which can hold a token, and the run's code can have git print what it's passed.
  - `CARGO_HOME` and `CARGO_TARGET_DIR` for `cargo`.
    A `CARGO_*` glob still takes the flag, since it covers the registry tokens (`CARGO_REGISTRY_TOKEN`), which every build script would then see.
  - `RUSTUP_HOME` and `RUSTUP_TOOLCHAIN` for a program on `PATH` whose file is rustup, as a rustup `cargo` is.

#### --allow-run-write

`--allow-run-write=cargo:target,out` names one program `--allow-run=` grants, then `:`, then directories as `--allow-write=` lists them,
which that program writes from its own box, as under a command of Gro's ([box](box.md#a-programs-write-directories)), and which `cargo` also executes from its own.
It grants the project's modules nothing.

- Each names one program, the directories of a program joined across flags.
  The value splits at its first `:`, so a directory may hold one and a program's name can't.
- A rename or hard link from one of them to another, where the host allows the run mounts of its own and neither holds the other, or to the program's temporary directory, fails with `EXDEV`, and a copy works ([box](box.md#the-runs-mounts)).
- It's a usage error with no `:`, nothing before or after it, or a `,` before it, which would name two programs;
  for a program's name `--allow-run=` couldn't grant; for a directory as `--allow-write=` refuses one;
  without `--allow-run=`; and for a program no `--allow-run=` lists.
- Under `-A` it's checked, still beside `--allow-run=`, and adds nothing and says nothing.

#### -A

`-A` runs unconfined, in no box, the one flag that grants beyond what it names:
every builtin module to every module of the run, a package's included, and every grant at its widest.

- `env`'s root handle reads every variable gro started with
  (each whose name is UTF-8 and holds no `=`, each value read as `--allow-env=` reads one).
- `fs` reads and writes every directory under it, one root at `/` that resolves an absolute path as the kernel does, and makes temporary directories.
- `net`'s root reaches every host at any address, private ones and the machine's own among them.
- `spawn`'s root makes any program, found when it's asked for, as Node's does, passed any variable, `pass_env: 'all'` included.
- Names, directories, and `--allow-temp` given beside it are still checked, and add nothing.
- It lifts no rule but a grant: a host module not built yet, a reserved specifier, a package's import of the project,
  and an `import()` in code compiled from a string stay refused, and it adds no global.

### The process

A run keeps the signal dispositions and mask it inherits, so `nohup` and a shell's `trap ''` hold, where Node resets them.
Gro changes some itself: `SIGPIPE`, which every run ignores, as Node does,
`SIGINT`, `SIGTERM`, and `SIGHUP`, which it handles once a run starts a child, or from its start as the first process of a container, unless they're ignored ([exit codes and signals](#exit-codes-and-signals)),
and `SIGCHLD`, which a run in its box, or one in no box that may start a program, puts back at its default ([box](box.md#how-it-goes-up)).

The vendored `deno_core` reads three diagnostic variables of its own, which a run in the box removes and a run in no box leaves in place
(`gro eval` clears its environment):
`DENO_STARTUP_PHASES` and `DENO_LOG_LAZY_LOAD` print startup timings and lazy loads to stderr,
and `DENO_SNAPSHOT_IMPORT_GRAPH` names a file every module's static imports and each lazy load are appended to, a write outside every grant,
the process ending on a panic at the first one when the file can't be opened.

A run in its box, or one in no box that may start a program, raises its soft limit on open descriptors to the hard one as it starts, as Node does, so many children with their pipes fit,
and each child inherits the raised limit; a raise the kernel refuses leaves the limit as it was and the run going, as on Node.

### The builtin modules and Gro's library

[Host modules](host_modules.md#the-modules) lists the builtin modules, and [fs](fs.md), [spawn](spawn.md), and [the process modules](process_modules.md) have pages of their own. How a run grants and loads them:

- **Granted to the project's own modules by every run:** `args`, `exit`, `stdout`, `stderr`, and `fs`.
  gro resolves each ahead of package lookup, reading no `package.json`.
  A module of an installed or linked package is refused it when the graph links, the message naming the grant and the package,
  unless the project's [policy file](authority.md#the-policy-file) accepts it for that package or the run is under `-A` ([resolver](resolver.md#builtin-modules)).
  A package's module importing the project's own modules by name is refused too, so it can't reach the grant through one.
- **Granted to the project's own modules only by a flag:** `env` by `--allow-env=`, `net` by `--allow-net=`, and `spawn` by `--allow-run=` and `--allow-run-in=`. Under `-A` every module has all three.
- **Needing no grant, so a package's modules import them as the project's do:** `cwd`, `pid`, `runtime_version`, `blake3`, `tsv`,
  and the error modules, `@fuzdev/gro/env_error.ts`, `@fuzdev/gro/fs_error.ts`, `@fuzdev/gro/spawn_error.ts`, `@fuzdev/gro/stdio_error.ts`, and `@fuzdev/gro/net_error.ts`,
  each a class and its guard, made by the runtime ([error classes](host_modules.md#error-classes-on-gro)).
- **A call past the grant fails the run, caught or not**: a name outside an `env` handle's set (`EnvError`), a path outside every root or an op the handle's scope lacks (`FsError`),
  a program, a directory, or a `pass_env` variable the root isn't granted (`SpawnError`), and a host outside a `net` handle's (`NetError`), each `not_granted`.
  A handle's reach outside its own directory is `outside_root`, which doesn't ([a refusal fails the run](#a-refusal-fails-the-run)).
- **The console isn't gated**, so the `stdout` and `stderr` grants bound raw writes, not what reaches the terminal.
  Both write through the path the console writes by, so output keeps program order ([the process modules](process_modules.md#stdout-and-stderr)).
- **A builtin module's script runs the first time a run imports it.**
  A first `import()` made with less than 96 KiB of stack left runs the script from the event loop instead,
  so it settles after the current turn's microtasks and before a 0 ms timer.
  A first `import()` runs none of its caller's queued jobs inside the call, as Node orders an `import()` of one of its builtins.
  Near the stack's limit the `import()` can reject with the engine's `RangeError`, as any can.

Some specifiers of `@fuzdev/gro` are refused ahead of package lookup, naming the specifier to import, the modules to import instead, or that the module isn't on gro yet,
and never loaded from the npm package's Node implementation:

- a builtin module's `.js` spelling (`@fuzdev/gro/args.js`)
- the host modules not on gro yet (`@fuzdev/gro/watch.ts` and `stdin`, either spelling)
- `@fuzdev/gro/process.ts` and `process_error.ts`, which Gro has none of (either spelling)
- a respelling of these or of a builtin module's specifier (`@fuzdev/gro/arg%73.ts`)

Any other, like `@fuzdev/gro/task_args.ts`, is a module of Gro's library, which the binary carries ([resolver](resolver.md#gros-library)):

- It loads from the binary's own copy, never from a package, at its `gro:` URL,
  granted no builtin module that needs a grant by its own imports, whatever the run grants.
- Its own imports of packages resolve from the project root's `node_modules`, each one of Gro's peer dependencies
  at a version in the range Gro declares, or refused naming the install that fixes it.
- One under `internal/`, one of Gro's modules that run only on Node, and a path naming no module of Gro's are refused, naming it.

### Import attributes

Import attributes follow the language's rule: `type` is the one key supported.
A file's `type` is checked when it loads, against its name, before it's read, and no value makes a file load another way.
Each refusal is a `TypeError`, a static import's included, where the language specifies a `SyntaxError` (Node's is a `TypeError` too).
Each row is held by the test it names, in `gro_runtime`'s `src/run/tests/attributes.rs`, `json.rs`, or `builtins.rs`, or by none.

| where | what happens | held by |
| --- | --- | --- |
| an attribute under any key but `type`, for a static import or `import()`, of a file or a builtin module | refused before anything resolves, naming the key, ahead of any refusal the specifier itself would get, but after the refusal of an `import()` in code compiled from a string ([below](#code-compiled-from-a-string)) | `a_static_import_with_another_key_is_refused_before_it_resolves`, `an_import_call_with_attributes_follows_the_same_rules` |
| an import of a builtin module with any attribute | refused before its grant is checked | `an_import_of_a_builtin_with_attributes_is_refused` |
| a `.json` file, exactly that extension, imported `with {type: 'json'}` | loads as a JSON module, its one export the `default` that V8's JSON parse makes | `a_json_module_loads_with_type_json` |
| a `.json` file imported without that attribute | refused, naming the attribute | `a_json_module_is_refused_without_type_json` |
| a `type` of `'json'` on any other file | refused, where Node loads a `.ts` file as a TypeScript module, ignoring the type | `a_static_import_of_a_file_with_type_is_refused_when_it_loads`, for a JS file; none for a `.ts` one |
| any other `type` value | refused on every file | `a_static_import_of_a_file_with_type_is_refused_when_it_loads`, `a_json_module_is_refused_without_type_json` |
| a JSON module that fails to parse | a `SyntaxError` naming its path first, as Node's is | `a_json_module_that_fails_to_parse_names_its_path` |
| a file whose name doesn't load as a module, like `x.txt` or `.env`, imported with `type: 'text'` | refused as without it | `an_import_call_with_attributes_follows_the_same_rules` |

### Code compiled from a string

An `import()` inside code compiled from a string (an `eval`, direct or indirect, a `Function` constructor, its async and generator ones included,
or a string passed to `setTimeout` or `setInterval`) is refused with a `TypeError`, whatever it names, wherever the code is called from.
V8 names the function that compiled it as its importer, but for a string timer, which it names the runtime's own timer script,
so gro refuses them all alike rather than give string code its caller's imports.
This refusal comes before every other check of the `import()`, its attributes' included, so no message about it names a module.
A function defined in a module imports as that module, whatever code calls it.
The fix is to call `import()` in a module and hand what it returns to the compiled code.

### The globals

Each row is held by the test it names, in the file of `gro_cli`'s `tests/` or `gro_runtime`'s `src/` beside it, or by none.

| where | what happens | held by |
| --- | --- | --- |
| `URLPattern`, the streams, `Blob` and `File` (with `URL.createObjectURL` and `URL.revokeObjectURL`), the compression streams, `Headers`, `Request`, and `Response`, and `FormData` | accessors until a run first gets or sets one of a group, which loads its code and makes each of the group a data property | `a_lazy_global_is_an_accessor_until_its_first_use` (`tests/run/basics.rs`) |
| one of these the program changed before its group's code loads | one made non-configurable, by freezing or sealing its owner, stays the accessor, and a static on `URL` that was deleted or redefined stays as the program left it | `a_lazy_script_s_load_leaves_what_the_program_changed`, `a_hardened_realm_keeps_the_lazy_globals_working` (`tests/run/basics.rs`) |
| a use that first loads a group's code, a blob's first `stream()` and the first `body` of a request or a response among them | runs it on the caller's stack: with too little stack left it throws a `RangeError`, as a call past the stack's limit does, and loads nothing | `a_web_script_s_first_load_short_of_stack_throws_and_a_later_one_works` (`tests/run/basics.rs`) |
| `WebAssembly.compileStreaming` and `WebAssembly.instantiateStreaming` | gro's own: each reads the whole `Response`, then compiles it, so a compile starts when the last byte has arrived, and V8's error for bytes that are no module names `WebAssembly.compile` or `WebAssembly.instantiate`; a source that never settles ends the run, as any promise nothing settles does | `wasm_streaming_is_nodes_but_where_it_says`, `a_streaming_compile_whose_source_never_settles_ends_the_run` (`tests/run/fetch_classes.rs`) |
| a stream reader's `closed` after its `releaseLock()` | rejects with a `TypeError` whose `stack` names the release where `closed` was read before it on an open stream, and otherwise the first read of `closed` after it, which makes the error; Node rejects every reader's with the one error its first release made | `a_stream_reader_s_release_is_nodes_but_where_it_says` (`tests/run/streams.rs`) |
| the streams, in some corners | `ReadableStream.from` refuses a string; `pipeTo` writes a chunk within the `enqueue()` that delivers it; and a readable side's `cancel()` can resolve though the transformer's `cancel()` errored the stream. Node does otherwise in each | `the_web_platform_tests_pass_but_the_ones_listed` (`tests/wpt.rs`), whose list has each case |
| `Set-Cookie` in a `Response`'s headers | an ordinary header, where the web's `Response` drops it: a server sets cookies with it, as on Node | the same |
| a relative URL given to `Response.redirect` or `new Request` | refused, with no base URL to resolve it against, as on Node | `the_fetch_classes_are_nodes_but_where_it_says` (`tests/run/fetch_classes.rs`), `a_request_is_nodes_but_where_it_says` (`tests/run/fetch_request.rs`) |
| a `Request`'s fields | `method`, `url`, `headers`, `body`, `bodyUsed`, `redirect`, and `signal`, and none of those that tell a browser how to fetch: `mode`, `credentials`, `cache`, `referrer`, `referrerPolicy`, `integrity`, `keepalive`, `destination`, `duplex`, `isReloadNavigation`, and `isHistoryNavigation` are `undefined` | `a_request_is_nodes_but_where_it_says` (`tests/run/fetch_request.rs`) |
| one of those in a `Request`'s `init` | ignored once its type is checked, but for `cache`, `referrer`, and `referrerPolicy`, which `net.fetch` sends its headers by, and for the values that ask for a check gro doesn't make, each a `TypeError`: a non-empty `integrity`, a `mode` of `same-origin`, and a `cache` of `only-if-cached`; a `mode` of `navigate`, a `window` that isn't `null`, and a `referrer` that's no absolute URL are too, the last as on Node. So `no-cors` limits neither the method nor the headers | the same, with `the_web_platform_tests_pass_but_the_ones_listed` (`tests/wpt.rs`) for `no-cors` |
| a `Request`'s headers | none is refused or dropped, where the web's `Request` drops the ones a page can't set, such as `Cookie` and `Host`; Node keeps them too | the same |
| a URL a `Request` or `Response.redirect` refuses, or a value that's none of a `Request`'s `init` member's | the error prints none of it, since it can hold a credential, where Node prints it whole | the same, with `the_fetch_classes_are_nodes_but_where_it_says` (`tests/run/fetch_classes.rs`) for `redirect` |
| a URL `new URL` or a `URL`'s `href` setter refuses | a `TypeError` that says `Invalid URL` and nothing else, since the text and its base can each hold a credential, where Node's error has the same message, a `code` of `ERR_INVALID_URL`, and the text and the base as `input` and `base`, which its console prints | `an_invalid_url_s_error_prints_none_of_it` (`tests/run/fetch_classes.rs`) |
| an async iterable that isn't a `ReadableStream`, as the body of a `Request` or a `Response` | read as a stream, as on Node, where a browser sends its `toString()`: each chunk a `Uint8Array` or a string, and anything else fails the read, where Node also takes an `ArrayBuffer`, another view, an array, or a string object. None of it runs until the body is read or cancelled, where Node opens it at once, and Node 26 asks for a chunk ahead of each read. Cancelling calls the iterator's `return` and fails as that does, as on Node 24, where Node 26 hides the failure. A BYOB reader reads its stream, as on Node 24, where Node 26's refuses one. An object whose `[Symbol.asyncIterator]` isn't a function is a string, where, unless it's `null` or `undefined`, Node 26 throws and a read on Node 24 never settles | `an_async_iterable_body_is_nodes_but_where_it_says` (`tests/run/fetch_request.rs`) |
| a `SharedArrayBuffer`, or a view on one, as the body of a `Request` or a `Response` | refused with a `TypeError`, where Node makes text of it, `[object SharedArrayBuffer]` for the buffer itself | `the_fetch_classes_are_nodes_but_where_it_says` (`tests/run/fetch_classes.rs`), `a_request_is_nodes_but_where_it_says` (`tests/run/fetch_request.rs`) |
| a header name or value that isn't one | refused with a `TypeError` that never prints the bad text, which can be a credential, where Node's can print it; a bad name's error gives its first bad character and that one's place, and a bad value's gives its header's name | the same |
| `Headers`, `Request`, and `Response`, in some corners | text that starts with two byte order marks keeps the second, where Node drops both; a blob of several parts streams as one chunk, where Node gives one for each; a function given to `Headers` as a record gives no `length` or `name`, where Node's does; a body that only inherits from a stream, as `Object.create(stream)` does, is refused with a `TypeError`, where Node reads the stream it inherits from; and one that only inherits from a blob is a string, where Node reads the blob | the same, with `two_responses_of_one_body_share_its_state` for the blob of several parts and `a_body_that_only_inherits_is_a_string_or_refused` for what inherits |
| `FormData`'s errors | in gro's, webidl's, or V8's words, never the value given, where Node prints a string given with a filename | `form_data_is_nodes_but_where_it_says` (`tests/run/form_data.rs`) |
| a `FormData` given an object that only inherits from a blob, as `Object.create(blob)` does | a string, or refused when a filename is given with it, where Node makes a file of the blob it inherits from | the same |
| a `FormData` as a body, written out | each has a boundary of its own, from the operating system's random source, where Node 26 uses one for every body of the same form; a file with an empty name has `filename=""`, as the HTML spec has it, where Node leaves the filename out, which makes it a string to whoever reads it; and a file's name is its own, whatever property a program defined over it | the same, with `nothing_of_the_program_s_runs_while_a_form_is_written_or_read` for a name |
| `formData()` on a `Request` or a `Response` | refuses, with a `TypeError` that says why and quotes none of the body, a `multipart/form-data` body written as no browser writes one, such as one whose `Content-Type` gives two boundaries, one with a part that gives two names, a boundary that isn't on a line of its own, or a header line that ends in anything but CRLF. Node, Deno, and Bun read many of those differently. It's a guardrail for a program behind a proxy or a filter that reads the form too, against a client that sends a body the two read differently, and holds as far as that filter reads what's left as gro does. One that takes the `\"` in `name="a\"; filename="f"` for an escaped quote doesn't: gro reads a backslash as a character of the name, as HTML writes one | `reading_a_form_is_nodes_but_where_it_says` (`tests/run/form_data.rs`), and the parser's own (`src/form_data/multipart/tests.rs` in `gro_runtime`) |
| the size of a form `formData()` reads | at most 1,000,000 entries, and a `RangeError` past it, where Node has no limit | `a_form_of_too_many_entries_is_refused` (`tests/run/form_data.rs`) |
| the files of a form `formData()` read | each a view of the body until something asks for it, so the whole body stays in memory until each of its files has been read, deleted, or replaced, or the form is let go of. One asked for again is the same `File`, with its own copy of its bytes | `a_read_form_lets_go_of_its_body_once_its_files_are_made` (`tests/run/form_data.rs`) |
| a `Response` given to a streaming function whose type is `application/wasm` in another case, or a blob's with a blank after it | compiled, where Node refuses it | `wasm_streaming_is_nodes_but_where_it_says` (`tests/run/fetch_classes.rs`) |
| an event listener's throw in a dispatch in a microtask, as at the top level of a module in the entry's graph or after an `await` | reported as an uncaught error where Node reports it, from a next tick queued at the throw, the listeners after it running and `dispatchEvent` returning, and the run stops once the microtask queue is empty, so the microtasks queued after the dispatch and the code after a later `await` run first | `a_listener_s_throw_is_reported_after_its_dispatch`, `a_listener_s_throw_is_reported_where_node_reports_it` (`tests/run/reports.rs`) |
| an event listener's throw in a callback the event loop calls, such as a timer's | the same, but the run stops as the callback returns, before any microtask it queued runs | `a_listener_s_throw_is_reported_where_node_reports_it` (`tests/run/reports.rs`) |
| an event listener's throw in the evaluation of a module an `import()` loads | reported before the microtasks that evaluation queued, where Node runs them, and the importer's code after the `import()`, first | none |
| `Math`'s transcendental functions (`tan`, `log`, `exp`, `sin`, `cos`, `atan`, `cbrt`, and the like) | the engine's correctly rounded ones, where Node's can be off by an ulp, so a result can differ from Node's in its last bit, and output that rounds such a value near a boundary, a genfile's under `gen --check` included, can differ between gro and the Node gro | none |
| `import.meta.resolve` of an installed package | a URL that is only a path, since it admits no package and records nothing, so `import(import.meta.resolve('foo'))` is refused as a path into `node_modules`, with the fix to import `foo` by name, and that refusal fails the run even when caught ([below](#a-refusal-fails-the-run)) | `imports_stay_inside_their_root` (`tests/run/resolution.rs`) |
| `import.meta.resolve` of a linked package | a path like any other, an in-tree one loading as the project's file, since its package was never admitted around it, and an out-of-tree one outside the project's root, refused | none for importing it; `imports_stay_inside_their_root` holds only the URL returned |
| `import.meta.resolve` of a builtin module | its specifier in the `builtin:` scheme, returned to any importer, granted or not, and refused when imported as written: `import()` of `import.meta.resolve('@fuzdev/gro/args.ts')` fails | `import_meta_resolve_returns_the_url_to_anyone`, `the_builtin_url_is_refused_from_source` (`src/loader/tests/builtins.rs`) |

`structuredClone` is Node's but where this table says.
A transfer detaches each `ArrayBuffer` its `transfer` list names in the caller, moving those the value holds into the clone,
and a `SharedArrayBuffer` in the value clones as one sharing its memory.
A list Node refuses (an object that isn't an `ArrayBuffer`, a detached buffer, a duplicate) throws Node's `DataCloneError` before anything is serialized,
and a clone that fails, whether writing the value or reading it back, throws with every buffer still attached.
Node's loses the listed ones when it fails to read the value back, or to write an object on a `DOMException`'s `stack`.
`structured_clone_is_nodes_but_where_it_says`, in `gro_cli`'s `tests/run/basics.rs`, runs one script on both runtimes
and holds gro to every line Node prints but the cases its `STRUCTURED_CLONE_DIFFERS` names, which the last column cites.
An object of the platform's is told by the prototype it has now, so the table has rows for one whose prototype the program replaced.

| where | gro | Node | held by |
| --- | --- | --- | --- |
| a listed buffer the value's own code moves elsewhere while it's serialized, like a getter calling its `transfer()` | throws a `DataCloneError` | clones an empty buffer in its place, or, for a buffer the value doesn't hold, returns as though it weren't listed | `detached_while_serializing`, `detached_by_a_nested_clone`, and each one's `_not_in_value`; none for what Node's clone holds |
| an `ErrorEvent` in the value | clones as the plain object any other event clones as | throws a `DataCloneError` | `error_event` |
| a `QuotaExceededError` in the value | clones as a `DOMException` of that name, with no `quota` or `requested` | clones as one | `quota_exceeded` |
| a `Headers` under a proxy of `Headers.prototype` | clones as `{}` | refused | `swapped_headers` |
| a `Blob` under a proxy of `Blob.prototype` | clones as `{}` | clones as a `Blob` | `swapped_blob_proxied` |
| a `Blob` under `File.prototype` | refused | clones as a `File` | `swapped_blob` |
| a `DOMException` under `Error.prototype` | clones as an `Error` with no message | returns `undefined` | `swapped_exception` |
| a stream in the value | refused in the words of any object with no clone | refused as one that wants listing, which gro refuses too | `readable`, `writable`, `transform` |
| a listed item only a `MessageChannel` could carry, like a `ReadableStream` | refused as not transferable | transfers it | `bad_stream` |
| a buffer V8 can't detach (a `WebAssembly.Memory`'s) listed before a bad item | the later item's error, the buffer refused only once the rest of the list has passed | the buffer's error | `bad_wasm_memory_then_object` |
| options that aren't a dictionary, a `transfer` that isn't a list or holds a primitive, a call with no value | a `TypeError`, worded otherwise | a `TypeError` | `options_string`, `transfer_null`, `transfer_number`, `bad_not_an_object`, `no_value` |

`crypto.getRandomValues` and `crypto.randomUUID` are Node's but where this table says.
`getRandomValues` fills an integer-type typed array of at most 65,536 bytes in place and returns it, with Node's checks in Node's order and Node's errors, a view on a resizable buffer's among them,
and a detached view on a fixed-length buffer is returned as it is.
A view past 65,536 bytes throws a `QuotaExceededError`, a `DOMException` whose `code` is 22, as Node 26's is, where Node 24 throws a plain `DOMException` of that name.
`randomUUID` returns a version 4 UUID.
`crypto_random_is_nodes_but_where_it_says`, in `gro_cli`'s `tests/run/basics.rs`, runs one script on both runtimes
and holds gro to every line Node 26 prints but the cases `WEB_RANDOM_DIFFERS` names (`tests/support/mod.rs`), which the last column cites.

| where | gro | Node | held by |
| --- | --- | --- | --- |
| an argument to `getRandomValues` that isn't a view, like `undefined`, a number, an array, or an `ArrayBuffer` | a `TypeError` in webidl's words, with Node's `code` | a `TypeError` in Node's | `undefined`, `number`, `array`, `array_buffer` |
| a view on a `SharedArrayBuffer`, growable or not | a `TypeError` in Node's words but for the closing period, with no `code` | a `TypeError` with `code` `ERR_INVALID_ARG_TYPE` | `shared_view`, `growable_shared` |
| `getRandomValues` or `randomUUID` called with `new` | a `TypeError` saying it isn't a constructor, since each is a method | a `TypeError` from its receiver check | `new_get_random_values`, `new_random_uuid` |
| the global `QuotaExceededError` | none, though the error `getRandomValues` throws has that class as its `constructor` | Node 26 has it | none |

`crypto.subtle.digest`, and the shape of `crypto` itself, are Node's but where this table says.
It digests as Node does, and every failure rejects its promise, never throws, with Node's error but where the table says,
checked in Node's order: the receiver, which must be `crypto.subtle` itself, the argument count, a symbol for the algorithm, the data,
then the algorithm's name, matched ASCII case-insensitively, read once from an object's `name`.
It reads the bytes when it's called, so a later change to the buffer changes nothing,
and a detached buffer or any view on one, or a typed array a resize left out of its buffer's bounds, digests as no bytes, as on Node,
while a `DataView` a resize left out of its buffer's bounds is refused by its length's getter, after the name, as on Node.
`crypto_subtle_digest_is_nodes_but_where_it_says`, in `gro_cli`'s `tests/run/basics.rs`, runs one script on both runtimes
and holds gro to every line Node 26 prints but the cases `WEB_CRYPTO_DIFFERS` names (`tests/support/mod.rs`), which the last column cites.

| where | gro | Node | held by |
| --- | --- | --- | --- |
| data that isn't an `ArrayBuffer` or a view on one, like a string, a number, `null`, an array, or a `SharedArrayBuffer` | a `TypeError` in webidl's words, `2nd argument is not an ArrayBuffer or a view on one`, with Node's `code` | a `TypeError` in Node's | `string_data`, `number_data`, `null_data`, `array_data`, `shared_buffer`, and the `data_before_` cases |
| a view on a `SharedArrayBuffer` | a `TypeError` in Node's words but for the closing period, `2nd argument is a view on a SharedArrayBuffer, which is not allowed`, with no `code` | a `TypeError` with `code` `ERR_INVALID_ARG_TYPE` | `shared_view` |
| Node's SHA-3 and extendable-output names (`SHA3-256`, `SHA3-384`, `SHA3-512`, `cSHAKE128`, `cSHAKE256`, `TurboSHAKE128`, `TurboSHAKE256`, `KT128`, `KT256`) | refused as unrecognized | digested, the extendable-output ones given an `outputLength` | none |
| data of 2 GiB or more | digested | rejected with an `OperationError` | none |
| `crypto` on the global object | a writable data property, not enumerable, as `performance` is | an enumerable accessor with no setter, so assigning to it throws in strict code | `global` |
| the `Crypto` and `SubtleCrypto` globals | none, though each object's `constructor` is its class | both | `constructor_globals` |

A digest takes no grant and reads nothing outside the run, so `gro eval` keeps it.

### The report

A rejection no one handled is reported once the jobs queued beside it have run, before the event loop's next turn runs a timer or settles a task, as Node reports one once the microtask queue drains, except for an `import()` started in that drain, whose module Node evaluates first (the table below).
When several errors are pending at once, the run reports one of them, and this table is the one place that says which.
The first rows are where gro reports what Node reports, each held by a test of `gro_cli`'s `tests/run/reports.rs`;
the last are where it differs, and only the first of those is pinned by a test.

| pending together | reported | on Node | held by |
| --- | --- | --- | --- |
| a module's own throw, at its top level or after an `await`, and the rejections of the jobs that ran in the same drain | the module's throw | the same | `a_module_s_throw_is_reported_over_its_jobs_rejections` |
| a rejection no one handled, and a timer due by the event loop's next turn, whose callback or the module it resumes would throw | the rejection, the timer never run | the same | `a_rejection_before_a_module_s_throw_is_reported` |
| a throw of a module in the entry's graph, or of one an `import()` loads that the importer awaits, and a `queueMicrotask` callback's throw queued by its evaluation or within the first few jobs of the drain it throws in | the callback's throw | the same | `a_microtask_s_throw_is_reported_over_a_module_s_throw`, for one its evaluation queued |
| a throw of a module in the entry's static graph, and a listener's throw from the same drain, in its evaluation or in a later turn, except the timer case below | the module's throw | the same | `a_listener_s_throw_is_reported_between_a_module_s_throw_and_rejections` |
| a listener's throw, and the rejections no one handled from its drain, before its dispatch or after | the listener's throw | the same | `a_listener_s_throw_is_reported_between_a_module_s_throw_and_rejections` |
| a `queueMicrotask` callback's throw, and an `import()` of a module not yet evaluated, started in the drain it throws in, by the module or by another import's handler, its rejection handled or not | the callback's throw, the import's handlers never run and its module never evaluated | the same | `a_microtask_s_throw_is_reported_over_an_import_started_in_its_drain` |
| a `queueMicrotask` callback's throw followed in its drain by another job that calls a function, like a handler or an `await`'s continuation, in the evaluation's drain or one a timer's callback, an op's handler, or an `import()`'s handler queued it in, and a rejection no one handled from that drain, a timer due by the event loop's next turn, or a task's handler the turn would run | the callback's throw, the timer and the handler never run | the same | `a_microtask_s_throw_is_reported_over_its_drain_s_later_work` |
| a listener's throw in the entry's evaluation, and a `queueMicrotask` callback's throw in the evaluation's drain | the callback's throw | the same | `a_microtask_s_throw_is_reported_over_a_listener_s_throw_before_it` |
| a module's own throw, and a listener's throw from the same drain, in a turn where a timer resumed the evaluation (the module's own `await` or an async dependency's) and another timer is due after that one | the listener's throw | the module's throw | `a_listener_s_throw_is_reported_over_a_module_s_throw_when_a_timer_is_due_after_it` |
| a throw of a module in the entry's graph, or of one an `import()` loads that the importer awaits, and a `queueMicrotask` callback's throw queued deeper into the drain it throws in, in its evaluation or after an `await` (how deep Node's cutoff is varies with the kind of module) | the callback's throw | the module's throw | none |
| a listener's throw in the evaluation of a module an `import()` loads, and that module's own throw when the importer awaits the `import()`, in its evaluation or after an `await`, a throw of the microtasks it queued, or the importer's throw after it awaits the `import()` | the listener's throw | the other throw | none |
| a rejection no one handled, and an `import()` started in the same drain | the rejection, the module never evaluated | the module evaluates first, and a listener's throw in it is reported over the rejection | none |

The timer case differs because `deno_core`'s timer loop runs the ticks between two callbacks due in one turn, before the module's rejection reaches the report,
and the listener's throw is reported from a tick ([above](#the-globals)).

An `AggregateError`'s members follow its frames, and a cause's its own, in the form `console.error` prints them, Node's:
`{`, then `[errors]: [` with each member four spaces deeper, its frames, its `cause` as `[cause]:`, and its own members beneath it, then `]` and `}`,
so no line of a member's text starts shallower than the member's first.
The members print while any of 16 errors remain to print, each member's `cause` and members counted and the whole report sharing the bound,
each member keeping one error for every member after it that prints, so a member that would pass the bound still prints, cut beneath:
a list it cuts counts the rest on a line of its own, `… (N more)`, and a `cause` it cuts counts its chain's causes, `[cause]: … (N more)`.
The console instead prints up to 100 members of each list and stops 2 deep.
The console's other markers and details don't print: a repeated error prints once more without its `cause` or members where the console marks it `[Circular *1]`,
an empty list prints no `[errors]: []`, an error's own properties (a `code`) print nowhere,
and a thrown value that is no error prints as V8 prints it, so a string member is unquoted and an object is `#<Object>`.

Each line is escaped as a usage error's argument is ([above](#the-command-line)), line breaks included,
and a message breaks into lines only before a frame's start, four spaces and `at ` (a module that failed to strip names its position so),
so the program's text, a message, a thrown value, or a stack it set, starts no line but a frame's.
A frame's path prints percent-decoded, as do the position a strip's refusal or a syntax error names and the module a failed import or load names, so a directory with a space reads as it does on disk,
and a frame is one line up to the next, so a line break in a module's file name is escaped in it,
unless what follows it reads as a frame's start, as in a stack V8 formats.

A module's leading byte order mark is dropped before V8 parses it, as Node drops it,
so a `#!` line after one is read as one, and line 1's columns count from after it, as Node's do.
Bundled JS that carries a map (`//# sourceMappingURL=…`) shows positions in the bundle.
A web API that fails with a `DOMException` throws one of its name, like `InvalidCharacterError` from `atob('!')`.

### A hint for another runtime's global

An uncaught `ReferenceError` whose message is V8's for a free name, `<name> is not defined`, exactly,
for a global a script ported from Node, Deno, or Bun reaches for, ends the report with one line in one shape,
`hint: gro has no global '<name>': <what stands for it>`:
the process modules for `process`, Gro's host modules for `Deno` and `Bun`,
`import` for `require`, `import.meta.dirname` and `import.meta.filename` for `__dirname` and `__filename`,
`globalThis` for `global`, `Uint8Array` with `TextEncoder` and `TextDecoder` for `Buffer`,
and `net.fetch` from `@fuzdev/gro/net.ts` for `fetch`.
It reads only the uncaught error's class and message, so a caught one prints none, nor does a `TypeError` like `globalThis.process.env`'s,
and a program can print it by throwing that `ReferenceError` itself: a [review signal](glossary.md#review-signal).

### A refusal fails the run

When gro refused an `import()` by one of the rules below, the run fails, exiting 1 where it would have exited 0, whether or not the program caught the refusal, so a `try/catch` can't hide a probe for authority, an attempt to reach outside a package, or a departure from Node, where the program would take a path on gro it wouldn't take on Node,
and so does a refused import in a module the `import()` loads.
`each_rule_s_refusal_of_a_caught_import_fails_the_run`, in `gro_cli`'s `tests/run/refusals.rs`, catches a refusal by each rule and holds the run to exit 1 with the refusal listed once, its cases cited by name in the held-by column;
a test cited by its function is in the same file but where the column says,
and where no case catches a rule's refusal, `the_refusals_by_rule_are_the_ones_that_guard_the_run`, in `gro_runtime`'s `src/loader/graph/tests.rs`, holds that it is a rule, which fails the run as every rule does.

| rule | held by |
| --- | --- |
| a builtin module the importer isn't granted, by the flags for the project's own modules or by the [policy file](authority.md#the-policy-file) for a package's | `a_host_module_the_flags_dont_grant_names_its_flag`; `package_not_granted` |
| a builtin module imported with import attributes | `builtin_attributes` |
| a package's import of the project's own modules | `package_imports_project` |
| a reserved specifier | `reserved` |
| a specifier of Gro's naming a module the run doesn't serve, like one run only on Node, one under `internal/`, or one Gro lacks | `gro_node_only`, `gro_internal`, `gro_missing` |
| a peer of Gro's the project lacks or installs out of its range, or one Gro doesn't declare | `gro_peer`, `out_of_range`; `the_refusals_by_rule_are_the_ones_that_guard_the_run` for one Gro doesn't declare |
| a path leaving its root, the project's or a package's | `outside_root`, `package_outside` |
| a path reaching into `node_modules`, or into the root of a package admitted by name | `into_node_modules`, `into_package_root` |
| a package admitted by name around a module already resolved inside its root | `root_conflict` |
| a package found through a world-writable directory | `world_writable` |
| an `"exports"` or `"imports"` target starting with `../` or `/` or a URL like `node:fs`, or with a `.`, `..`, or `node_modules` segment | `invalid_target`, `node_target`; `the_refusals_by_rule_are_the_ones_that_guard_the_run` for a segment |
| a pattern's match with a `.`, `..`, or `node_modules` segment, or one that substituted makes an empty segment or leaves the package | `invalid_subpath` |
| an `"exports"` or `"imports"` target leaving its package by its text | `the_refusals_by_rule_are_the_ones_that_guard_the_run` |
| an `"imports"` target with an empty segment | `the_refusals_by_rule_are_the_ones_that_guard_the_run` |
| a module an entry in no project's run didn't read before it started, or one past what its box reads, each loading from a directory `--allow-read=` names | `an_entry_in_no_project_loads_only_its_import_graph` (`run_boxed.rs`) for the first; `the_refusals_by_rule_are_the_ones_that_guard_the_run` for the second |
| a percent-encoded separator or NUL in a path | `encoded_separator`, `encoded_nul` |
| a remote or inline specifier, or another refused scheme, like `https:`, `data:`, or `ext:` | `remote`, `inline`; `a_refusal_nothing_awaits_fails_the_run` for `ext:` in a module an `import()` loads |
| code compiled from a string | `a_caught_refusal_by_rule_fails_the_run_and_is_listed_once` |
| a Node built-in, by a `node:` specifier or its bare name, or by a `#` specifier the `"imports"` map to its bare name | `a_caught_node_builtin_import_fails_the_run`; `imports_node_builtin` |

Failing the run for a caught refusal is a [review signal](glossary.md#review-signal), the refusal itself being what holds,
and for a Node built-in a [guardrail](glossary.md#guardrail) against code that probes for Node and quietly branches, which can detect Node unrecorded by `typeof process` or any other global, or by `import.meta.resolve`.

So does a call a builtin module refused for a grant its handle doesn't hold, caught or not:

- **`env`:** an environment variable outside the names an `env` handle may read, the root's being the ones `--allow-env=` granted,
  which throws `EnvError` `not_granted` and fails the run (an unset granted name, a `narrow` to a subset of the names, and an argument that is no name, a `TypeError`, don't)
- **`fs`:** a path `fs` refuses `not_granted`, one outside every root the call may use, or an op its handle's scope lacks
- **`spawn`:** a program `spawn` refuses `not_granted`, which is any of:
  - a name outside the set of the root it's asked of, the run's root's being the ones `--allow-run=` granted
  - the variables a program's `pass_env` names that `--allow-run-env=` doesn't forward (a name of the base set needs none), one refusal naming each of them, in `pass_env`'s order, each once
    (`tool isn't granted APP_*, DB_*, and TOKEN to be passed: --allow-run-env names what a program may be passed`), then, for a glob over a variable the program is passed with no flag, which those are
    (`…; CARGO_HOME and CARGO_TARGET_DIR pass with no flag`)
  - `pass_env: 'all'`, except under `-A`
  - an absolute name or one climbing above the project
  - what a narrowed root refuses
  - a directory no exec root of the root's scope holds, the run's root's being the ones `--allow-run-in=` granted
- **`net`:** what the program itself asks a `net` handle for, a child's among them, each a `NetError` `not_granted`:
  - a host that isn't one of the handle's, or that `narrow` is asked for, the project's root's being the ones `--allow-net=` granted and a package's root's those of them its entry holds too
  - an address the grant doesn't reach, asked for as itself or as `localhost`
  - a scheme but `http:` and `https:`

  What someone else decides rejects the same way and doesn't fail the run: a host, an address, or a scheme a server's redirect names, and a granted name that resolves to an address that isn't public

After the run's own error, if it has one, stderr lists the first 8 distinct refusals of either kind in the order they happened,
`error: import() refused: <its message>` for an import and `error: env refused: not_granted: <name>`, `error: fs refused <need>: not_granted: <path>`, `error: spawn refused: not_granted: <program>`, or `error: net refused: not_granted: <host or scheme>` for a call, never a value,
`error: fs refused package '<name>' <need>: not_granted: <path>` for a call through a handle of a package the [policy file](authority.md#the-policy-file) accepts `fs`, by its key in the file, and `error: net refused package '<name>': …` for one it accepts `net`,
escaped as a usage error's argument is (`\u{1b}`),
and a message past 2 KiB cut there and marked with its length,
then counts the rest, a retry of an unlisted one included: `error: N more refusals, not listed`,
then closes with `error: a refusal fails the run, whether or not the program caught it`.

One that is the run's uncaught error (a `TypeError`, an `EnvError`, an `FsError`, a `SpawnError`, or a `NetError` with its message) prints as that and isn't listed, though past the listed ones it's still counted;
an `FsError` names no need, so when `fs` refused its path more than once, needing different grants, each of those stays listed,
and once any refusal was counted, the uncaught one may be among the counted, so every listed one stays.
Last come the hints, each saying what would let a refused call through:

- **a flag to add**, like `hint: add --allow-env=A,B to grant what env refused`, for what the project's own code was refused:
  a builtin module it imported, a variable, a program, a variable forwarded to a program, a directory, or a host.
- **an entry to add to the [policy file](authority.md#the-policy-file)**, for what it could accept of a package's, like
  `hint: set packages["a"].stdout and packages["b"].exit to true in the project's gro.policy.json to grant what packages imported`.
  `fs` and `net` have lines of their own, naming what to add at `packages["a"].fs` or `packages["a"].net`, for an import and for a call the entry refused, a redirect's among them.
  Where the run lacks the grant too, the flag's hint prints beside it, as a package needs both.
- **a change to the code**, where a flag alone isn't enough. A handle keeps the grant it was opened with,
  so under `--allow-write=out` `fs.project` still can't write in `out`: open the directory with `fs.open_dir` and write through that handle.
  A symlink that leaves its root stays refused even when its target's directory is granted: keep the link relative within its root,
  or open the target's directory by its own path, under a flag naming it where no root already holds it.
  A new entry at the project's top level stays read-only in the run's box: create it before the run, or write in a directory a flag names.
  A top-level dot-name, like `.env.production`, stays read-only made or not, but for a directory a flag names, so a write of the name itself hints writing it outside the run.
  A granted name that resolved to an address that isn't public, in a fetch by the run's own `net`, is fetched by the address itself, under a flag naming it.
  A redirect to a host the run isn't granted, of a fetch by the run's own `net`, hints at the flag, but not one to `localhost` or to an address that isn't public, since a grant would let any server the run asks send it there.
  And `localhost`, or its address, refused by `net` in a run in its box that has started a program by `start`, also hints at that [child's `net`](spawn.md#a-childs-net), since the program listens on the run's own loopback.

The refused names are the program's choice, so pasting a hint runs nothing beyond the command, but it grants what the program asked for: read the names first.
It names only variables, programs, and packages of plain characters, quotes a glob, leaves out a glob wider than one namespace (`A*` holds `AWS_SECRET_ACCESS_KEY`) or over cargo's registry tokens,
and never names a host, which the list above it has, or a path the program chose, which could grant another directory than it seems to:
the one path it names is the directory of an entry in no project, which gro resolved.
A hint names the first 8, says `some of what` when it leaves any out, and prints no line when it can name none.
When a hint names a flag, a last one says that grant flags go right after the command word, since one after the entry's path is the program's arg.

A call the kernel or the box refuses isn't a refusal in this sense, so a caught `permission_denied` prints nothing and fails nothing,
though an `import()` past what the run's box reads is one (the table above).
Neither is a `not_granted` a server's answer brought to `net`, whose hint prints only when it's the run's uncaught error.
Neither is an `outside_root`, like `fs.project.read_text('../x/f')`,
but an uncaught one's report ends with the same advice to open the directory, when the run already grants it.
Under `--allow-write=.` a new top-level entry isn't refused but fails `permission_denied`, its cause naming the box's rule,
and an entry the box keeps read-only even then (`.git`, `node_modules`, a dot-entry, a symlink, a hard-linked file, or the policy file)
is written only through a flag naming it, like `--allow-write=.github`, when it's a directory, and never when it's a file ([box](box.md#the-grant-flags)).

A copy is refused naming the path it writes, its `to`, and judged by it, so a copy into a directory written from outside it hints the handle to open, which writes the copy but can't name its source: the program reads through one handle and writes through the other.
A walk opens the names before a `..` first, so `fs.real_path('/usr/../etc')` needs `/usr` granted as well as `/etc`.

An fs refusal's `<need>` is the kind of grant it needed, in its hint's words:
`a read`, `a symlink leaving its root` (a package's reads `a symlink leaving a directory it's accepted`), `a write`, `what the run grants` (a handle to open; a package's reads `what its handle lacks`), `a temporary directory`, or `what no grant allows`,
for a `remove` or `rename`, through a handle that doesn't write, of a path that is, or holds, a root's directory by its text, which the rule keeping each root's directory in place refuses whatever the run grants ([fs](fs.md#on-gro)),
and two refusals of one path that needed different kinds are two lines.

There's no hint for a name outside a narrowed handle's set, which no flag widens, for a local host that a `net` handle narrowed to `*` wasn't narrowed to by name too, for a host a narrowed `net` handle lacks, a redirect's among them, or a name it was narrowed to at an address that isn't public, for any refusal under `-A`, whose roots reach everything,
or for `pass_env: 'all'`, which no flag grants.
A refused `import()` of a builtin module gets one in two cases only: the project's own import of a builtin module the flags don't grant, which records the row it needed, and a package's import of one the policy file could accept.
A package is granted no host module by any flag, and most rules are grantable by nothing.

A refusal because nothing is there to load (no such file or package, no matching export or condition, an extension or format that doesn't load, a registry specifier,
a `package.json` target that names nothing, like `"#x": ".x"` or an `"exports"` target without `./` like `"x.js"`, or isn't a target at all, like a number, which Node refuses too)
or because a feature isn't supported (an import attribute under a key but `type`, a file imported with a `type`)
doesn't fail the run and isn't listed, so probing for an optional dependency or a feature still exits 0, and neither does `import.meta.resolve`, which imports nothing.

A run that a signal kills, Ctrl-C included, or that aborts, as V8 does out of memory, lists nothing, and never exits 0.

A module whose file was replaced between resolving and loading isn't loaded
(`cannot load <url>: the file at its path is not the one resolved, so it isn't loaded`;
[resolver](resolver.md#departures-from-node) has what it catches and what it can't),
the entry's included, which exits 1.

### The console

A console write whose reader has left, a run piped to `head`, is dropped, and the run goes on to its own exit code, so a run that never ends on its own runs until signalled;
any other failed write, like one to a full disk, throws an `Error` naming the stream, where Node's console drops it.

The console prints a `Request`'s method, URL, `bodyUsed`, and headers, and a `Response`'s status, status text, URL, `bodyUsed`, and headers, never the body of either.
It prints `<redacted>` for the value of each header whose name can mean a credential, in a `Headers`, a `Request`, or a `Response` however deep it's nested:
a name with `authorization`, `cookie`, `token`, or `secret` among its dash-separated words, as `x-daemon-token` has, or one that ends in `api-key`.
In the value of a `location` header it prints `<redacted>` in place of the query and the fragment, as in `/callback?<redacted>`.
No option prints what's hidden; `headers.get()` returns the whole value.
It prints the entries of a `FormData` and of a `URLSearchParams`, with `<redacted>` for each string whose name has `password`, `passwd`, `passphrase`, `secret`, `token`, `authorization`, `cookie`, `credential`, `api-key`, `api_key`, `apikey`, `accesskey`, `accountkey`, `privatekey`, `sessionid`, `sessid`, `code_verifier`, `codeverifier`, `client_assertion`, `clientassertion`, or `samlresponse` anywhere in it,
or `pass`, `pwd`, `key`, `sig`, `signature`, `jwt`, `bearer`, `otp`, `session`, or `sid` as a word, in any case: `user[pass]`, `db_pwd`, and `X-Amz-Signature` are hidden, and `compass`, `keyword`, and `design` aren't.
A harmless value under such a name is hidden too, as one named `sort_key` or `publicKey` is.
A form's file is printed as its name, size, and type, whatever its entry is named. `get()` returns the value.
`console.table` hides the same values of a `Headers`, a `FormData`, and a `URLSearchParams`.
It prints the URL of a `Request` and of a `Response` with `<redacted>` in place of its query and its fragment, as in `https://example.com/search?<redacted>`, or `https://example.com/#<redacted>` for a `Request` whose URL has a fragment and no query; `request.url` and `response.url` are whole, and a fetched `Response`'s URL never has a fragment.
It prints a `URL` with `<redacted>` for its password, in its `href` too, as in `https://user:<redacted>@example.com/`, and its user name and its query as they are; `url.href` and `url.password` are whole.
This is a [guardrail](glossary.md#guardrail) against a credential left in a log:
a credential under any other name prints, as does a value read out of the object that holds it, by `get()`, by iterating it, by printing what a `URLSearchParams`' `entries()` or `values()` returns, or by a column `console.table` is asked for,
and one in a URL's path or user name, in a `URL`'s query or fragment, in a `location` header's user name or password, or anywhere in a URL that is another header's value, as `referer`'s is.
A `URL` or a `URLSearchParams` made a string prints whole, by `String(url)`, `url.href`, `JSON.stringify(url)`, the console's `%s`, its `%j` of a `URL`, or a label given to `console.count`, as does one printed by `console.dir` with `customInspect: false`.

Whether a stream is colored is decided once per process, in order:

- `FORCE_COLOR` set, even empty: colored for `''`, `1`, `2`, `3`, or `true`, as in Node, and uncolored for any other value
- `NO_COLOR`, `NODE_DISABLE_COLORS`, or `CLAUDECODE` set non-empty, or `TERM` of `dumb`: uncolored
- otherwise each stream is colored only when it's a terminal

`CLICOLOR`, `CLICOLOR_FORCE`, and `COLORTERM` aren't read.
A run's code reads each stream's decision as `stdout.colors` and `stderr.colors`,
so it can color its own output as the console does with no grant of these variables.
Gro's CLI, its logger and its printed styles, follows this rule on both gros as one decision for both streams,
colored only when both are, since a styled string can't know which stream it's written to.

### Exit 2

Exit 2 is one of:

- **a refusal before anything runs**, none of which `gro run -A` makes: `GRO_FALLBACK` naming no policy, a project root that is or holds the home directory, a run in no kernel box without `GRO_FALLBACK=all`, a [policy file](authority.md#the-policy-files-rules) it doesn't take, what the run's box refuses before anything runs ([box](box.md#how-it-goes-up)), a directory outside the project it would read that this machine doesn't trust for the project among them ([box](box.md#machine-trust))
- **a usage error**, any of:
  - an unknown flag of `eval`, or one after `--version`, `--help`, or `help`
  - a flag before `run`'s file other than `--help` and [the grant flags](#the-grant-flags), one that takes a list given bare, one given what it can't take, or one without the flag it needs
  - a directory a flag names that is missing, is no directory, or can't be looked at
  - no file, no module or an extra argument to `eval`, a non-UTF-8 argument, the script's included, or `--version` with a subcommand
  - a grant flag before `eval`, `policy`, `trust`, `untrust`, `--version`, `--help`, `help`, or an internal subcommand
  - an argument to `policy`, `trust`, or `untrust`
- **an entry that doesn't resolve:** missing, the wrong extension, a `.js` file not under `"type": "module"`

### Exit codes and signals

Each row below is held by the test it names, in the file of `gro_cli`'s `tests/` beside it, or by none.

| case | how it ends | held by |
| --- | --- | --- |
| an entry that fails to resolve on an I/O error or a symlink loop | exit 1, not 2 | `an_entry_in_a_symlink_loop_exits_1` (`run/resolution.rs`); none for an I/O error |
| `exit` | the process ends inside the call: no `finally` block runs, no queued job, no timer, and an error then unwinding isn't reported | the `exit_in_finally`, `exit_while_unwinding`, `exit_drops_a_queued_job`, and `exit_in_a_timer` cases of `the_exit_code_is_the_program_s_or_the_failure_s_and_a_refusal_fails_a_0` (`run/refusals.rs`) |
| an `import()` or a call refused by rule | a `0` turned into `1` however the run ended, `exit(0)` included, any other code left as it is, and its lines printed before the process ends | `the_exit_code_is_the_program_s_or_the_failure_s_and_a_refusal_fails_a_0` (`run/refusals.rs`) |
| an `import()` whose graph is still loading when `exit` is called | abandoned where it is, so a refusal the graph would meet later is never reached, and neither fails the run nor prints | `an_import_still_loading_at_exit_is_abandoned_unrefused` (`run/refusals.rs`) |
| a top-level `await` nothing settles or waits on | exit 1, where Node exits 13 | `an_unsettled_top_level_await_exits_1` (`run/basics.rs`) |
| a `SIGINT`, `SIGTERM`, or `SIGHUP` that ends a run | by that signal, or with `128 + signal_number` as the first process of a container, once any children it started are dealt with as the paragraph below says | `a_run_that_is_the_first_process_exits_with_a_signal_s_code` and `a_run_that_is_not_the_first_process_handles_no_signal_until_it_starts_a_child` (`run/signals.rs`), `a_signal_ending_the_run_kills_its_groups_and_is_passed_on`, `a_terminal_s_interrupt_ends_the_run_and_reaches_a_child_in_its_group`, `a_second_sigterm_during_the_handler_s_scan_kills_every_group`, `a_signal_ending_the_run_settles_nothing_of_the_children_it_kills`, and `a_failed_run_whose_program_was_interrupted_says_so_in_one_line` (`run/spawn.rs`) |
| a panic | exit 101 in a debug build; a release build aborts | none |
| `--version` or `--help` whose stdout can't be written (a pipe whose reader closed) | exit 1, naming the failure on stderr; a stderr that can't be written is ignored | `a_closed_stdout_fails_the_write_without_a_panic` (`run/usage.rs`); none for a stderr that can't be written |

A `SIGINT`, `SIGTERM`, or `SIGHUP` that ends a run that started a child ends it once the groups its children lead are killed and, for a `SIGTERM` or a `SIGINT` or `SIGHUP` a process sent, the signal is passed on to its children in its own group,
a child launching as the signal arrives among them, waited for up to a second;
a terminal's Ctrl-C or hangup isn't passed on, as the terminal delivers it to those children itself,
and a `SIGTERM` that arrives while a `SIGINT` or `SIGHUP` ends the run is passed on too, unless the run started with `SIGTERM` ignored or the `SIGTERM` comes once those children are reached
([spawn, case by case](spawn.md#case-by-case)).
The run doesn't wait for those children, which may still be shutting down when it has ended; after any other end nothing it started is left where it has a process list of its own ([box](box.md#the-runs-process-list)).
The kernel drops a signal left at its default action for the first process of a container, so there gro handles the three from its start, before it reads its arguments,
and `gro eval` and a command gro runs itself exit the same way.
A signal gro was started ignoring stays ignored, one that arrives while the binary is still loading does nothing, and a command left to the Node gro ends as `node` does there, which none of the three ends unless its code handles it.
Where a child was alive, a run in its box then prints `note: interrupted; a boxed program that looked stuck may have been waiting on the network or an unreadable directory (--allow-read=)` on stderr, once, before it dies, after a newline where stderr is a terminal.

## Designed

What `gro run` doesn't have yet. [status](status.md) is the one table of what's built and what isn't, each row naming the doc that owns it.

`WebSocket` and `EventSource` would join `fetch` on the `net` host module when a consumer needs them,
and any other web API that carries authority is an import too, if Gro implements it.

The seal on the global object is designed ([authority](authority.md#by-construction-or-by-default)).

`.wasm` imports wait on WASM's ES module integration, which comes later.
The rest of Web Crypto is later.

Caps on a run's heap, time, and output and its console output escaped for the terminal ([box](box.md#designed)),
and the grant flags of the host modules to come ([authority](authority.md#how-grants-are-proposed-and-accepted)) are designed too.
