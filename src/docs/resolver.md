# resolver

> How the runtime resolves module specifiers: strict ESM with mandatory extensions,
> packages by `"exports"` only, and the deliberate departures from Node's algorithm

> **status**: built for relative, absolute, and bare specifiers through `"exports"`,
> `#` specifiers through `"imports"` to files,
> with every module contained in its project's or package's root, for the builtin modules,
> and for Gro's own library, which the binary carries.
> [Designed](#designed) has what isn't built.

The runtime resolves modules with its own strict algorithm, not Node's.
Bridging on the legacy algorithm would let code work on Gro by accident of legacy resolution
and break when the bridge is removed, and the strict subset is small enough that a bridge saves little.
It's written once in `gro_runtime` as a pure module with no engine types:
it reads only through a source-tree trait and returns a builtin module, a module of [Gro's library](#gros-library), or a module on disk:
the resolved URL, the file's identity,
the root the module is inside and its origin (project, package, or Gro's), and the `package.json` files it consulted,
so a test can drive it without V8.
Its roots are built only inside `gro_runtime`, so no tool outside the crate drives the resolver.
The module loader owns the roots a graph has admitted and passes them in,
and hands it the run's copy of Gro's library as data when a specifier needs it;
the resolver admits nothing.
`import.meta.resolve` goes through it too, so it needs the file to exist.

The sections up to [case by case](#case-by-case) are the contract, how a specifier of each kind resolves and what an importer may import.
That section holds each rule's cases and the list of departures from Node, and [designed](#designed) what isn't built.
Where the resolver departs from Node it departs on purpose, and most departures refuse what Node loads:
every module stays inside its root, the file loaded is the file resolved (short of a file remade where its filesystem can't tell the two apart), the `node_modules` search is bounded by the project root,
and a world-writable directory ends every walk up ([departures from Node](#departures-from-node) has each, and the rest).

## Roots and origins

A module's origin is a function of its real path over the graph's admitted roots:
the project root, and the real root of every package a bare specifier resolved into.
The innermost root above the path wins, by path component,
and a path with a `node_modules` segment below that root is in none, so it's never the project's.
The project root is the entry's: the directory of the `package.json` that bounds its search,
or the entry's own directory when it has none.
An entry inside `node_modules` runs as the package it's in, the one after the last `node_modules` segment,
with the project root at the directory holding the first;
one in no package (`node_modules/.bin/x.mjs`, `node_modules/loose.mjs`) has no origin and is refused.
Roots are keyed by real directory,
so a package directory reached under two names keeps its first admission's origin.
A linked package's real path has no `node_modules` in it, so only its admission says it's a package.

## Specifiers

- **Relative and absolute** specifiers resolve as URLs with mandatory extensions:
  no probing, no directory index, no `main`.
- **Bare** specifiers resolve through a package's `"exports"` with a fixed condition set
  (`gro`, `import`, `default`, matched in the package's own key order, Node's algorithm),
  and `development` too unless `NODE_ENV` is `production`, in a run of a command of Gro's (`gro <command>`) and in `gro run`,
  as the Node gro adds it to every run, under the same rule; `gro eval` matches none.
  The package is found by self-reference or in `node_modules`, walking up from the importer's real path
  to its project root.
  A run that records nothing searches once per importer's directory and package, so from that directory a package installed nearer after that search isn't found,
  and one whose holder turns world-writable after it isn't refused ([the package search](#the-package-search)).
- **`#`** specifiers resolve through the `"imports"` of the nearest `package.json` ([imports](#imports)).
- **Files on disk only,** but for the builtin modules and [Gro's library](#gros-library). No `https:`, `jsr:`, or `npm:` imports,
  and Gro never pre-bundles a project's dependencies.
- **No Node built-ins:** a `node:` specifier is refused, and so is a bare specifier that is exactly a name Node resolves as its built-in
  (`fs`, `fs/promises`, `crypto`, …: `builtinModules` less the names only `node:` reaches and the internals starting with `_`),
  ahead of any package lookup, as Node resolves one ahead of `node_modules`, so a package installed under such a name never stands in for the built-in.
  An `import()` of one fails the run even when the refusal is caught
  ([a Node built-in's refusal](#a-node-built-ins-refusal) has the fix each importer is told, and the names that resolve as packages).
- **Refused, with the reason and a fix where there is one:** a package without `"exports"` (no `main`),
  a CommonJS package or file, a `.js` file whose nearest `package.json` lacks `"type": "module"`,
  schemes other than `file:` (the host's own `ext:` modules and the builtin modules' `builtin:` URLs included), and the file types [typescript](typescript.md#file-types) lists
  (`.cts`, `.tsx`, declaration files, and Svelte modules).
  The fix for a package is a version with an ESM build,
  an ESM bundle of it vendored into the project, or running it on Node.

## Imports

A `#` specifier (`#lib/x.ts`) resolves through the `"imports"` of the nearest `package.json`
at or above the importer's real directory, the one a self-reference reads,
the search ending at a `node_modules` directory and at a world-writable one.
That's the nearest one, as in Node, so a `package.json` in a subdirectory, a type marker included, hides the `"imports"` of those above it.
`#` alone and a specifier ending in `/` are refused, as in Node; `#/x` is a specifier like any other.

- **Matching** is Node's: an `"imports"` that is a JSON object (anything else maps nothing),
  an exact key first, then the most specific single-`*` pattern;
  a target's conditions are the `"exports"` set, matched in the package's key order,
  with arrays as fallbacks past an invalid target and `null` as not mapped.
- **A target is a file:** a path starting with `./`, with no `.`, `..`, or `node_modules` segment,
  percent-encoded or not, and no empty segment, which a pattern's match can't add either.
  [A target that's refused](#a-target-thats-refused) has each refusal, and which fails the run when an `import()` of it is caught.
- **It stays inside** the directory of the `package.json` that maps it and the importer's root, on its real path,
  as a self-reference's target does ([departures](#departures-from-node)),
  so the module keeps the importer's origin, and an installed package's own `#` imports resolve inside it.
- **Refused with the fix:** no `package.json` at or above the importer's directory, one with no `"imports"` or no mapping for the specifier,
  and a target that doesn't load, named with the specifier that would where a pattern's match ends the path
  (`#lib/a.js` naming `#lib/a.ts` when only that exists).

## Builtin modules

A bare specifier in the builtin table names a [builtin module](glossary.md#builtin-module), a host module gro implements:
like `@fuzdev/gro/args.ts` ([host modules](host_modules.md#the-modules) lists the ones built).
The table is checked before any package lookup, matching the specifier exactly,
so a builtin module reads no `package.json` and wins over an installed package or a self-reference of that name.
The table reserves more than it holds, a builtin module's `.js` spelling and a host module not built on gro yet among them,
each refused and never looked up as a package ([reserved specifiers](#reserved-specifiers)).
A builtin module resolves to its URL, the specifier in the `builtin:` scheme (`builtin:@fuzdev/gro/args.ts`),
with no file, root, or origin, and it imports nothing.
That scheme is refused like every other but `file:`, so only the table's specifier reaches a builtin module.

Whether an importer may import one is the loader's, checked when the graph links,
for a static import and `import()` alike:
the run must hold the module's grant, when it needs one, and only the project's own modules are granted one, and a package the [policy file](authority.md#the-policy-file) accepts it for,
so a module of any other installed or linked package is refused, the message naming the grant, the package, and why ([a refused grant](#a-refused-grant)),
while a module that needs none (each one [the modules table](host_modules.md#the-modules) marks "no grant") is imported by the project's modules and a package's alike
(an `import()` in code compiled from a string has no importer of its own and is refused, [run](run.md#code-compiled-from-a-string));
`-A` lifts that for one run.
A module of an installed or linked package can't import the project's own modules by name either, so it can't borrow a grant through one
(a bare specifier is the only way across, since relative and absolute ones stay in their root):
it's refused naming the package and the module, by a static import, `import()`, and `import.meta.resolve` alike.
The project importing itself, by self-reference or through a link to its own directory, is unaffected, as is a package's self-reference.
This refuses a workspace sibling or a tool package that imports the app by name;
admitting one waits on workspace support ([designed](#designed)).
`gro run` grants the project's modules `args`, `exit`, `stdout`, `stderr`, and `fs`, `env` with the variables `--allow-env=` names, `net` with the hosts `--allow-net=` names, and `spawn` with the programs `--allow-run=` and `--allow-run-in=` name ([run](run.md#what-a-run-reaches)),
and `gro eval` imports no builtin module, a grant-free one included,
refused with a message that names no grant ([eval](eval.md)).
`import.meta.resolve` returns a builtin module's URL to any importer, granted or not, since it imports nothing.
[Import attributes](#import-attributes) has what an attribute does on a builtin module's import and on a file's.

## Gro's library

Gro's package is gro's own: the binary carries Gro's library, the modules of Gro's `src/lib` that run on it,
stripped of their types when the binary was built (a plain `cargo build` makes its copy from its build tree when a run first needs it),
and a specifier of `@fuzdev/gro`
that isn't a [builtin module](#builtin-modules)'s or reserved resolves to its module there, from the project and a package alike,
never to a package, whatever `node_modules` or the project's own `package.json` holds:
`@fuzdev/gro/task_args.ts` is its `src/lib/task_args.ts`, and `@fuzdev/gro` alone its `index.ts`,
so a planted or stale install of Gro never runs as Gro, and nothing is read for one.
Where it names a module the library doesn't offer, one under `internal/` or one that runs only on Node among them, it's refused, never looked up as a package,
and an `import()` refused so fails a `gro run` even when the program catches it ([what Gro's library refuses](#what-gros-library-refuses)).

A module of Gro's library has no file: its URL is its path in the `gro:` scheme (`gro:lib/task_args.ts`),
which `import.meta.url` and a stack trace show and `import.meta.resolve` returns,
and which is refused from source like every scheme but `file:`, so only a specifier of Gro's reaches one.
Its origin is Gro's own, which holds no grant by its own imports, whatever the run grants:
Gro's code is handed what it uses, so it imports only the builtin modules that need none,
and an import of one that does is refused when the graph links, naming the grant, `-A` or not.
Under `-A` a package it imports is granted every builtin module as any package is, so it reaches them through that package.
[What Gro's library imports](#what-gros-library-imports) has how a library module's own imports resolve, and the check of Gro's peers.

## Case by case

### The package search

A run that records nothing (every run but `gro eval`'s) searches once per importer's directory and package:
the package's next subpath from that directory is found where the first search ended,
its `package.json` looked up again (and parsed again if it changed),
but no walk, `node_modules` lookups, or world-writable checks are made again.
After the first search from a directory, a package installed nearer it, or a symlink to it pointed elsewhere while its old target remains, isn't found from there,
and a package whose holder turns world-writable isn't refused there.

### A Node built-in's refusal

The refusal's fix is for its importer. The project's own module is told Gro's host module for it, by the table in [host modules](host_modules.md#where-to-import-them)
(`@fuzdev/gro/fs.ts` for `node:fs`, `@fuzdev/gro/net.ts` with its flag, `--allow-net`, for `node:https`, the process modules for `node:process`), or that Gro has none.
A package's module is told to use a version of the package that doesn't import it, or to run unconfined on the Node gro (`node_modules/.bin/gro <args>`),
and a module of Gro's own checkout, whose source is written for Node, to run unconfined on the checkout's Node gro (`./dist/src/gro.js <args>`).
In a run of a task the [policy file](authority.md#its-tasks) lists, in a project with a Node gro, a fix that is to run on the Node gro names the task's entry to drop instead of a command,
since `gro task` then runs it there, for a module of Gro's that runs only on Node too ([what Gro's library refuses](#what-gros-library-refuses));
a module of Gro's own checkout that names a Node built-in is still told the checkout's command.
In an [eval](eval.md), which imports no builtin module and has no Node gro to fall back on, the project's module is told to compute its value without it,
and a package's to use a version of the package that doesn't import it.
A `node:` specifier naming no built-in gro knows of, like `node:nonexistent`, is refused saying so, with a fix for its importer.
A name only `node:` reaches, like `test`, and a subpath that names no built-in, like `punycode/`, resolve as packages, as in Node.
Unlike a missing package, a Node built-in's refusal of an `import()` fails the run even when caught, and is listed ([run](run.md#a-refusal-fails-the-run)),
so code that probes for Node and branches on the refusal fails rather than taking a path it wouldn't take on Node;
its `import.meta.resolve`, which imports nothing, doesn't. That is a [guardrail](glossary.md#guardrail) against careless code: code that means to detect Node does so unrecorded, by `typeof process` or another global, or by `import.meta.resolve`.
An internal starting with `_`, like `_http_agent`, resolves as a package, where Node resolves it as the internal; npm publishes no package of such a name.

### A target that's refused

An `"imports"` target that names a package or builtin module (`"#dep": "dep"`) is refused with the fix,
to import it by its name, wherever an array reaches it, which Node resolves and never falls back past;
one naming a Node built-in (`"#fs": "fs"`) is refused as the built-in's own name is, with its fix, and fails the run when an `import()` of it is caught ([specifiers](#specifiers));
one starting with `../` or `/`, a URL, or text that names no package (`.x`, a `#` specifier) is refused, as in Node,
and as in Node, an array falls back past the first three but not past text that names no package.
A caught `import()` of an `"exports"` or `"imports"` target refused for starting with `../` or `/`, for a URL (`node:fs` included), for a `.`, `..`, or `node_modules` segment (or an `"imports"` one for an empty segment, where an `"exports"` one loads), or for leaving its directory fails the run,
and one of a target that names nothing (`"x.js"` in `"exports"`, `".x"` in `"imports"`) or isn't a target at all (a number), which Node refuses too, doesn't ([run](run.md#a-refusal-fails-the-run)).
Of an array's invalid targets, the last decides, as it decides the error: `["../x.js", 1]` doesn't fail the run, and `[1, "../x.js"]` does.

### A refused grant

A module of an installed or linked package refused a builtin module's grant gets a message naming the grant and the package, then why, with a fix where there is one.
Where an entry of the [policy file](authority.md#the-policy-file) can accept the grant, it names what the file would have to accept.
Where no entry can name the package, it says why and gives a fix, like handing the package what it needs from the project's code.
Where what the project root's own `node_modules` holds under that name couldn't be looked for, it says so and gives no fix.
Where the file can't accept that grant yet, it says so, and that the project's code can hand the package what it needs or the project can use a version of it that doesn't import it.
Where the file accepts the package but it wasn't installed as the run started, the file accepts another copy of it, or the copy it accepts couldn't be looked for, the message says so and gives no fix.

### Reserved specifiers

The `.js` spelling of a builtin module's specifier (`@fuzdev/gro/args.js`), and the specifier of a host module not built on gro yet
(like `@fuzdev/gro/watch.ts`, each one [host modules](host_modules.md#the-modules) marks not yet,
with its `.js` spelling), are refused by the builtin table, as a builtin module is found by it, naming the one to import
or that the module isn't on gro yet, never looked up as a package, so none of them changes meaning when its builtin module lands.
`@fuzdev/gro/process.ts` and `@fuzdev/gro/process_error.ts`, each with its `.js` spelling, are refused the same way:
Gro has neither, since their members are modules of their own, and the refusal names those modules
(the process modules, or `env_error.ts` and `stdio_error.ts`), saying which of them gro has so far.
So is a respelling of any of these or of a builtin module's specifier, one whose subpath a package's `"exports"` would turn into the same path
(percent-encoding as in `@fuzdev/gro/arg%73.ts`, a query or fragment as in `@fuzdev/gro/fs.js?.ts`, a tab or line break):
the resolver reads its subpath as URL parsing and the path's decoding do, whatever patterns the installed package has.
Any other spelling, like `@fuzdev/gro/args`, resolves in [Gro's library](#gros-library), never to a package
(that one is refused, since Gro has no module at that path).

### Import attributes

Attributes follow the language's rule: `type` is the one key supported, and an attribute under any other key (`with {x: 'y'}`)
is refused before anything resolves, for a static import and `import()`, a file and a builtin module alike.
An import of a builtin module with a `type` (`with {type: 'json'}`) is refused before its grant is checked,
where a file's `type` is checked when it loads, against the file's name: a `.json` file loads as a JSON module only `with {type: 'json'}`,
and any other module only with no `type` ([run](run.md#import-attributes)).
A `.json` file resolves as any module does, so `import.meta.resolve('./data.json')` returns its URL; no `"type"` is read for one.
A source-phase import of a builtin module (`import source`, `import.source()`) is refused, since a builtin module has no source.

### What Gro's library refuses

Refused, each naming the module and never looked up as a package:
a module under `internal/`, which the package's `"exports"` null on Node too;
one of Gro's modules that run only on Node (like `@fuzdev/gro/invoke.ts`, or `library_load.ts`, which reaches Node),
which gro doesn't carry, the fix to run it unconfined on the Node gro (`node_modules/.bin/gro <args>` at the root of a project that installs `@fuzdev/gro`, or in Gro's own checkout from its root `./dist/src/gro.js <args>`);
the `.js` spelling of a module's `.ts` path (`@fuzdev/gro/task_args.js`), naming the one to import;
and any other path, which names no module of Gro's (`@fuzdev/gro/task_args`).
A run handed no copy of the library, as `gro eval`'s isn't, refuses every one but the builtin modules'.
Each of these refusals, and a peer's below, is one of gro's rules, as a reserved specifier's is, never an optional dependency to probe for,
so an `import()` refused so fails a `gro run` even when the program catches it ([run](run.md#a-refusal-fails-the-run)).

### Gro's own checkout

Gro's own checkout (the project's `package.json` names `@fuzdev/gro`) resolves a host module's own file as the library the binary carries does ([what Gro's library imports](#what-gros-library-imports)):
a module of the project's that names a host module's own file in the checkout's `src/lib`
by a relative, absolute, `file:`, or `#` specifier (`./fs.ts`, `#lib/fs.ts`) gets that builtin module,
or the refusal of one not on gro yet, so the Node implementation doesn't load by those specifiers.
It's decided by the path's text, reading nothing for it; a path with a query or fragment or ending in `/`, any other file,
and a package's module resolve on disk as everywhere else.
It's a resolution rule, not a protection: a project that claims the name gains only the builtin module
that `@fuzdev/gro/fs.ts` names from any project, under the same grant check when the graph links.

### What Gro's library imports

A library module's imports resolve inside the library:
a relative specifier by its text, inside `src/lib` and never above it,
a host module's file there (`./fs.ts`) being that builtin module, so the Node implementation never loads,
and a bare specifier to a builtin module, to Gro's library, or to a package in the project root's `node_modules`,
with no self-reference, as Gro installed there would find it,
so Gro and the project's own modules share one copy of `@fuzdev/fuz_util` and the rest.
That package must be one of Gro's peer dependencies, at a version in the range Gro's `package.json` declares,
which the binary carries with the library, read as npm reads it, for the forms Gro declares
(comparators like `>=`, carets like `^`, joined by `||`), a prerelease only where its range names one of its release:
one the project doesn't install is refused naming the fix (`npm i -D @fuzdev/fuz_util`),
one outside the range naming the range to install, and one Gro doesn't declare naming that.
The check holds against version skew, not against a project that sets out to defeat it, since its `package.json` names any version it likes.
A package that resolves to the project's own modules, linked by name, is refused, as for a package's import.
Another module of the library importing the same specifier later in the run is given the module the first import resolved to, without looking in `node_modules` again, so a package changed there during the run isn't seen by it.
Any other specifier (absolute, a URL, a `#` specifier) is refused.

### Departures from Node

Where this doc says nothing else, the resolver follows Node's algorithm, held to it by a differential:
Node resolves the cases in `crates/gro_runtime/tests/fixtures/resolution/cases.json` to `expected.json` there
(`node oracle.js --write`, checked by Gro's own tests under Node), and the resolver's test resolves each the same,
but a case where gro departs by design, which declares why and what gro does instead: the refusal, or the URL it resolves to.
Where it departs, it departs on purpose. Most departures refuse what Node loads;
the condition set can pick another target than Node's, and `.ts` inside `node_modules` loads where Node refuses it:

- **Every module stays inside its root** (origin containment), checked on its real path, after every symlink.
  A relative or absolute specifier resolves only inside the importer's root:
  the project root for project code, the package's real root for package code.
  It never reaches into a `node_modules` segment below that root, by its real path or as written
  (an in-tree checkout linked into `node_modules` has none in its real path),
  and never into another admitted root nested in it,
  such as an in-tree package reached as `./packages/foo/x.ts` once `foo` was imported by name.
  Each is refused naming the path, the root, and the fix (import it by name),
  except an installed package's own relative import out of its root,
  which is the package reaching outside itself, so the fix is a version of the package that doesn't.
  A package's `"exports"` target stays inside the package's real root by the same rules,
  so a target symlinked out of the package is refused,
  and a self-reference's stays inside both its package's directory
  (the one its `package.json` was found in, so a symlinked `package.json` can't move it)
  and the importer's root.
  When import order would decide a module's root
  (a file reached by a relative specifier, then its package admitted by name around it),
  the import fails naming both roots, never choosing one;
  when both are packages, one nested in the other holds the file, and the fix is to import it through only one.
  `import.meta.resolve` runs the same checks and admits nothing,
  so `import(import.meta.resolve('foo'))` for an installed `foo` is a path into `node_modules`, refused with the fix,
  which fails a `gro run` even when the program catches it ([run](run.md#a-refusal-fails-the-run)).
  Node allows every crossing, and each one bypasses the package's `"exports"`,
  the boundary a package declares and a grant decision reads its origin from.
  A package's bare import that resolves into the project root is refused too,
  since a bare specifier is the one way left for a package to reach the project and the grants its modules hold
  ([builtin modules](#builtin-modules)).
- **The file loaded is the file resolved.**
  The resolver takes each module file's identity, its device and inode numbers and its birth time,
  when it looks the file up, from the same open handle the kernel names its real path by,
  so the real path and the identity are one file's whatever is renamed or swapped around it.
  That name is read from `/proc/self/fd`, so every lookup that finds an entry needs `/proc` mounted: where it isn't, each one fails naming `/proc/self/fd`, under `-A` too.
  The loader opens the path without blocking, compares the open file's identity with the one resolved,
  and reads the source from that open file, never from the path again,
  so a file, or a directory on its path, swapped between resolving and loading
  (a file renamed over it, a symlink or a FIFO put in its place) is refused:
  the load fails with `cannot load <url>: the file at its path is not the one resolved, so it isn't loaded`.
  The first resolution of a URL is the one checked: resolving it again changes nothing,
  and a module already loaded is served from the module map, not read again.
  So a `"type"` changed since doesn't refuse a module already loaded, as in Node, which reads each `package.json` once a process,
  and neither does one changed since for an `import()` that retries a module whose source loaded and then failed to compile or link,
  its file still checked to be the one resolved.
  Each `package.json` is read the same way, checked against its own lookup.
  In `gro eval`, which records its graph in full, each `package.json` is read once per run:
  a later resolution that finds the same file there is served the first read's bytes,
  even when it was rewritten in place since,
  and one that finds another file at the path is refused,
  so every resolution in the run parses the same bytes, whose BLAKE3 hash the graph keeps.
  `gro run` and every `gro <cmd>` keep each `package.json`'s parse for the run, and read the file again when its lookup finds it changed.
  A file removed and made again is told apart by its birth time, since ext4 hands the new file the old one's inode number.
  Where the filesystem records none, or the new file is made within the same tick of its clock, the remade file loads.
  A file removed while it is looked up is found absent.
  The lookup walks the path as an open does, so a path that enters a directory the process can't search
  fails there, as an open of it would, even where a `..` would leave that directory again.
  Node reads whatever is at the path when it loads, after checking nothing.
- **The `node_modules` search is bounded by the project root, found first:**
  the first `package.json` at or above the importer, outside `node_modules`,
  that isn't a type marker (a JSON object whose keys are all `"type"` or `"sideEffects"`,
  an empty object included, like `dist/esm/package.json`).
  For an importer inside `node_modules` the root is the directory holding its outermost `node_modules`,
  whatever is there, its `package.json` never read,
  so a package's own imports resolve within the `node_modules` it was installed into,
  the project's or another checkout's that a symlinked `node_modules` leads to.
  The walk for it runs before any `node_modules` is looked up,
  and the search then runs from the importer up to the root's own `node_modules`,
  so a `node_modules` planted above a project never resolves.
  Any other `package.json` ends the walk, named or not,
  so an uninstalled project fails instead of resolving a parent directory's packages.
  npm and yarn workspaces, whose packages install at the workspace's root, aren't supported ([designed](#designed)).
  Node searches every ancestor's `node_modules`.
- **A file with no project root gets no bare imports except a self-reference,**
  which resolves through its own package's `"exports"` and stays inside its package's directory
  (a module in an installed package importing that package by name).
  With no `package.json` to bound the search, any other bare specifier is refused,
  naming the importer's directory and the fix:
  a `package.json` at the project root, with the package installed in the `node_modules` beside it.
  Its relative imports still resolve, inside the entry's directory, the root of a graph with none ([roots](#roots-and-origins)).
- **A world-writable directory ends every walk up, and no `package.json` or `node_modules` in it is read:**
  not its `package.json` (as a project root, a `"type"` scope, or the scope a self-reference or a `#` specifier reads),
  and not its `node_modules`.
  A package the search finds through one is refused, naming the directory and the fix (remove its other-write bit):
  the `node_modules` it is installed in, its scope's directory (`@scope`), or its own root,
  and, for a package reached through a symlinked entry (as pnpm's and Deno's stores install them, or a linked checkout), the real directories holding it
  (each one up to the real `node_modules` it was found through or the importer's own directories,
  or, when its real path passes neither, only as many as its name has segments: the store directory holding it,
  and for a scoped name its `@scope` too, so a checkout linked from under `/tmp` isn't refused for `/tmp` itself),
  or, for a linked `node_modules` or `@scope`, its real parent,
  since any user can plant or replace a package there.
  Module files are outside the rule: one in a world-writable directory still loads
  by a relative specifier or as a package's `"exports"` target, as an entry directly in `/tmp` does,
  though a walk up from it still stops there.
  World-writable is the other-write bit (`0o002`), whatever the sticky bit;
  a group-writable directory doesn't stop a walk.
  The importer's own directory counts,
  so a module directly in `/tmp` runs with relative imports only, and a `.js` file there has no `"type"` scope.
  Node reads them all, so a `package.json` or `node_modules` any user can plant in `/tmp`
  would supply packages, a self-reference, or `#` mappings to every module below it.
- **Every `package.json` the walk passes outside `node_modules` is read,** to tell a marker from a bound,
  so one that isn't valid (not a JSON object, a `"name"` or `"type"` that isn't a string,
  over 16 MiB, or a special file) fails the import, where Node never reads it.
- **A duplicated key keeps its last value,** as `JSON.parse` does, where Node checks every occurrence.
- **JSON past what the parser reads makes a `package.json` invalid,** where Node's `JSON.parse` reads it:
  a lone surrogate escape (`"\ud83d"`), arrays and objects nested 128 deep (the outermost object counted),
  or a number too large in magnitude for a double (`1e400`) fails the import with the parser's reason,
  a package's and the project's own alike.
- **A `.js` file with no `package.json` above it is refused,** where Node guesses its format from the code
  (`.mjs` needs none).
- **A `.js` file under a `package.json` with no `"type"` is refused,**
  where Node runs it as an ES module when its code has ES syntax, with a `MODULE_TYPELESS_PACKAGE_JSON` warning outside `node_modules`.
- **`.ts` inside `node_modules` is stripped like any other,** where Node refuses.
- **A specifier of Gro's package resolves to Gro's library the binary carries,** never to a package ([Gro's library](#gros-library)),
  where Node resolves it through the installed package's `"exports"`.
- **A `.ts` file is always an ES module,** where Node reads `"type"` and the code and may run it as CommonJS;
  `.cts` is refused.
- **A scoped name with an empty, `.`, or `..` segment is refused,** where Node accepts it.
- **`import.meta.resolve` of a path that names no file throws,** where Node returns its URL.
- **No other condition matches** but `development` (above): not `node`, `module-sync`, or `require` (Node's), nor `browser` or `svelte`,
  so where a target lists `node` or `module-sync` ahead of `gro`, `import`, and `default`, or `gro` ahead of Node's,
  gro picks another file than Node does;
  the set grows only by a decision.
- **A pattern's match can't hide a `..` behind a tab or a line break** (`.\t.`), which URL parsing drops,
  where Node substitutes it unchecked and loads what it names outside the package.
- **A pattern's match can't make an empty segment the target doesn't have:**
  a `/` at its edge beside a `/` in the target, as a subpath ending in `/` makes
  (`pkg/x/` through `"./*": "./lib/*/index.js"` is `lib/x//index.js`), or an empty segment inside it,
  is refused naming the pattern and the match,
  where Node substitutes it, with a deprecation warning for the trailing `/` (DEP0155), and loads what it names.
  An `"exports"` target's own empty segment (`./lib//a.js`) still loads, as in Node.
- **An `"imports"` target can't have an empty segment of its own either** (`./lib//a.js`, or a trailing `/`),
  where Node loads it with a deprecation warning.
  A target with an empty segment is refused wherever an array reaches it, never fallen back past.
- **A pattern's match can't spell a `.`, `..`, or `node_modules` segment with an `"imports"` target around it**
  (`"./node_*"` matched by `modules`, `"./%2*"` by `e%2e`), where Node checks the two apart and loads what they name.
- **An `"imports"` target naming a package or builtin module is refused,** where Node resolves it as a bare specifier
  from the `package.json`'s directory: the fix is to import it by its name.
- **An `"imports"` target stays inside its `package.json`'s directory and the importer's root on its real path,**
  where Node checks only the target's text.

## Designed

What the resolver doesn't have yet. [status](status.md) is the one table of what's built and what isn't, each row naming the doc that owns it.

Workspace support isn't built: npm and yarn workspaces, whose packages install at the workspace's root, aren't supported,
so a workspace sibling or a tool package that imports the app by name is refused ([builtin modules](#builtin-modules)).
How a package's reach into the project is accepted is an [open question](runtime.md#open-questions).
