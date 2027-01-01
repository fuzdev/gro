# resolver

> How the runtime resolves module specifiers: strict ESM with mandatory extensions,
> packages by `"exports"` only, and the deliberate departures from Node's algorithm

> **status**: built, for:
>
> - relative, absolute, and bare specifiers, bare ones through `"exports"`
> - `#` specifiers, through `"imports"` to files
> - the builtin modules
> - Gro's own library, which the binary carries
>
> Every module on disk is contained in its project's or package's root.
> [Designed](#designed) has what isn't built.

The runtime resolves modules with its own strict algorithm.
It follows Node's ES module algorithm except where it departs on purpose, and most departures refuse what Node loads.
These matter most ([departures from Node](#departures-from-node) has the rest):

- Every module stays inside its root, the project's directory or a package's.
- The file loaded is the file resolved, short of a file remade where its filesystem can't tell the two apart.
- The `node_modules` search stops at the project root.
- A world-writable directory ends every walk up.

When an import is refused, the message says why, with the fix where there is one.
`import.meta.resolve` uses the same resolver, so it needs the file to exist.

There's no bridge to Node's legacy algorithm.
With one, code would work on gro by accident of legacy resolution and break when the bridge was removed.
The strict subset is small enough that a bridge would save little.

The resolver is one pure module in `gro_runtime` with no engine types, so a test can drive it without V8.
It reads only through a source-tree trait, and returns one of:

- a builtin module
- a module of [Gro's library](#gros-library)
- a module on disk: its resolved URL, the file's identity, the root it's inside with that root's origin, and the `package.json` files consulted

The module loader owns the roots a graph has admitted and passes them in.
It also hands the resolver the run's copy of Gro's library, as data, when a specifier needs it.
The resolver admits nothing.
Roots are built only inside `gro_runtime`, so no tool outside the crate drives the resolver.

## Roots and origins

A module's [origin](glossary.md#origin) says whose it is, and decides what it may be granted.
On disk, a module takes the origin of the [root](glossary.md#root) its real path is inside.
A graph's admitted roots are:

- the project root
- the real root of every package a bare specifier resolved into

The innermost admitted root above the path wins, by path component.
A path with a `node_modules` segment below that root is in no root, so it's never the project's.

The project root is the entry's:

- **An entry outside `node_modules`:** the directory of the `package.json` that bounds its package search, or the entry's own directory when there's none.
- **An entry inside `node_modules`:** the directory holding the first `node_modules` segment of its path.
  The entry runs as the package it's in, the one after the last `node_modules` segment.
- **An entry inside `node_modules` but in no package** (`node_modules/.bin/x.mjs`, `node_modules/loose.mjs`) has no origin and is refused.

Roots are keyed by real directory, so a package directory reached under two names keeps the origin of its first admission.
A linked package's real path has no `node_modules` in it, so only its admission says it's a package.

## Specifiers

- **Relative and absolute** specifiers resolve as URLs with mandatory extensions: no probing, no directory index, and no `main`.
- **Bare** specifiers resolve through a package's `"exports"`.
  - The package is the importer's own (a self-reference), or the one found in `node_modules`, walking up from the importer's real path to its project root.
    A run may reuse the search an earlier import from the same directory made ([the package search](#the-package-search)).
  - The conditions are `gro`, `import`, and `default`, matched in the package's own key order, as Node matches.
  - `gro run` and a command of Gro's (`gro <command>`) also match `development`, unless `NODE_ENV` is `production`.
    The Node gro adds it to every run under the same rule. `gro eval` never matches it.
- **`#`** specifiers resolve through the `"imports"` of the nearest `package.json` ([imports](#imports)).
- **Only files on disk load,** apart from the builtin modules and [Gro's library](#gros-library).
  There are no `https:`, `jsr:`, or `npm:` imports, and Gro never pre-bundles a project's dependencies.
- **Node built-ins are refused,** by a `node:` specifier or by a bare name that Node resolves as its built-in, like `fs`, `fs/promises`, or `crypto`.
  - Those bare names are `builtinModules` less the names only `node:` reaches and the internals starting with `_`.
  - The refusal comes ahead of any package lookup, as Node resolves a built-in ahead of `node_modules`.
    So a package installed under such a name never stands in for the built-in.
  - An `import()` of one fails the run even when the program catches the refusal.
  - [A Node built-in's refusal](#a-node-built-ins-refusal) has the fix each importer is told, and the names that resolve as packages.

Also refused, with the reason and a fix where there is one:

- a package without `"exports"`, since `main` isn't read
- a CommonJS package or file
- a `.js` file whose nearest `package.json` lacks `"type": "module"`
- a scheme other than `file:`, including the host's own `ext:` modules and the builtin modules' `builtin:` URLs
- the file types [typescript](typescript.md#file-types) lists: `.cts`, `.tsx`, declaration files, and Svelte modules

For a package with no ES module build, the fix is a version that has one, an ESM bundle of it vendored into the project, or running it on Node.

## Imports

A `#` specifier (`#lib/x.ts`) resolves through the `"imports"` of the nearest `package.json` at or above the importer's real directory.
A self-reference reads the same file.
The search ends at a `node_modules` directory, and at a world-writable one.

As in Node, only the nearest file counts.
So a `package.json` in a subdirectory hides the `"imports"` of those above it, even when it's only a [type marker](glossary.md#type-marker).

`#` alone and a specifier ending in `/` are refused, as in Node. `#/x` is a specifier like any other.

- **Matching is Node's.**
  - `"imports"` must be a JSON object. Anything else maps nothing.
  - An exact key matches first, then the most specific single-`*` pattern.
  - A target's conditions are the ones `"exports"` uses, matched in the package's key order.
  - An array falls back past an invalid target, and `null` means not mapped.
- **A target is a file:** a path starting with `./`.
  - It has no `.`, `..`, or `node_modules` segment, percent-encoded or not, and no empty segment.
    A pattern's match can't add one either.
  - [A target that's refused](#a-target-thats-refused) has each refusal, and which ones fail the run when the program catches them.
- **A target stays inside** both the directory of the `package.json` that maps it and the importer's root, by its real path, as a self-reference's target does.
  So the module keeps the importer's origin, and an installed package's own `#` imports resolve inside it.
- **Each of these is refused with the fix:**
  - no `package.json` at or above the importer's directory
  - a `package.json` with no `"imports"`, or with no mapping for the specifier
  - a target that doesn't load. Where a pattern's match ends the path, the message names the specifier that would load:
    `#lib/a.js` names `#lib/a.ts` when only that file exists.

## Builtin modules

A [builtin module](glossary.md#builtin-module) is a host module gro implements, named by a bare specifier in its builtin table, like `@fuzdev/gro/args.ts`.
[Host modules](host_modules.md#the-modules) lists the ones built.

- **The table is checked before any package lookup,** matching the specifier exactly.
  So a builtin module reads no `package.json`, and wins over an installed package or a self-reference of that name.
- **The table also reserves specifiers it doesn't serve,** like a builtin module's `.js` spelling and a host module not built on gro yet.
  Each is refused, and never looked up as a package ([reserved specifiers](#reserved-specifiers)).
- **A builtin module resolves to its URL,** the specifier in the `builtin:` scheme (`builtin:@fuzdev/gro/args.ts`).
  It has no file, root, or origin, and it imports nothing.
  Source can't import that scheme, so only the table's specifier reaches a builtin module.

The resolver doesn't decide who may import a builtin module.
The loader does, when the graph links, for a static import and `import()` alike:

- **A module that needs a grant:** the run must hold the grant, and the importer must be one of the project's own modules, or a package the [policy file](authority.md#the-policy-file) accepts it for.
  A module of any other installed or linked package is refused, and the message names the grant, the package, and why ([a refused grant](#a-refused-grant)).
- **A module that needs none,** marked "no grant" in [the modules table](host_modules.md#the-modules), is imported by the project's modules and a package's alike.
- **Under `-A`,** the project and every package may import them all for that run.
- **`gro eval` imports none,** not even one that needs no grant. Its refusal of that one names no grant ([eval](eval.md)).
- **An `import()` in code compiled from a string** has no importer of its own and is refused ([run](run.md#code-compiled-from-a-string)).

`gro run` grants the project's modules:

- `args`, `exit`, `stdout`, `stderr`, and `fs`
- `env`, with the variables `--allow-env=` names
- `net`, with the hosts `--allow-net=` names
- `spawn`, with the programs `--allow-run=` and `--allow-run-in=` name ([run](run.md#what-a-run-reaches))

`import.meta.resolve` returns a builtin module's URL to any importer, granted or not, since it imports nothing.
[Import attributes](#import-attributes) has what an attribute does on an import.

**A package can't import the project's own modules by name,** so it can't borrow a grant through one.
A bare specifier would be the only way across, since relative and absolute ones stay in their root.

- The refusal names the package and the module. It's the same for a static import, `import()`, and `import.meta.resolve`.
- The project may still import itself, by self-reference or through a link to its own directory, and a package may import itself.
- A workspace sibling or a tool package that imports the app by name is refused too. Admitting one waits on workspace support ([designed](#designed)).

## Gro's library

On gro, `@fuzdev/gro` is never an installed package.
The binary carries Gro's library, the modules of Gro's `src/lib` that run on gro, with their types stripped when the binary was built.
(A plain `cargo build` makes its copy from its build tree when a run first needs it.)

A specifier of `@fuzdev/gro` that is neither a [builtin module](#builtin-modules)'s nor reserved resolves to a module of that library, from the project and a package alike:

- `@fuzdev/gro/task_args.ts` is its `src/lib/task_args.ts`.
- `@fuzdev/gro` alone is its `index.ts`.

Nothing in `node_modules` or the project's own `package.json` changes that, and neither is read for one.
So a planted or stale install of Gro never runs as Gro.

A specifier that names a module the library doesn't offer is refused, never looked up as a package.
Examples are a module under `internal/` and one that runs only on Node.
An `import()` refused this way fails a `gro run` even when the program catches it ([what Gro's library refuses](#what-gros-library-refuses)).

A module of the library has no file.
Its URL is its path in the `gro:` scheme (`gro:lib/task_args.ts`), which `import.meta.url` and a stack trace show and `import.meta.resolve` returns.
Source can't import that scheme, so only a specifier of Gro's reaches one.

The library's origin is Gro's own, and it holds no grant by its own imports, whatever the run grants, because Gro's code is handed what it uses.

- It imports only the builtin modules that need no grant.
  An import of any other is refused when the graph links, naming the grant, even under `-A`.
- Under `-A`, a package the library imports is granted every builtin module, as any package is. So the library can reach them through that package.

[What Gro's library imports](#what-gros-library-imports) has how a library module's own imports resolve, and the check of Gro's peers.

## Case by case

### The package search

`gro eval` records what it reads, and searches for every import.
Every other run records nothing, and searches once per importer's directory and package.

When a later import from that directory names the same package, such as another of its subpaths, gro uses the place the first search ended.
It looks up the `package.json` there again, and parses it again if it changed.
It doesn't repeat the walk, the `node_modules` lookups, or the world-writable checks.

So after the first search for a package from a directory, imports of that package from there miss these changes:

- a package installed nearer
- a symlink to the package pointed elsewhere, while its old target remains
- a directory holding the package turned world-writable, which would otherwise be refused

### A Node built-in's refusal

The fix named depends on the importer:

- **The project's own module:** Gro's host module for the built-in, or that Gro has none, by the table in [host modules](host_modules.md#where-to-import-them).
  It's `@fuzdev/gro/fs.ts` for `node:fs`, `@fuzdev/gro/net.ts` with its flag, `--allow-net`, for `node:https`, and the process modules for `node:process`.
  Running unconfined on the Node gro is the other fix.
- **A package's module:** a version of the package that doesn't import the built-in, or running unconfined on the Node gro (`node_modules/.bin/gro <args>`).
- **A module of Gro's own checkout,** whose source is written for Node: running unconfined on the checkout's Node gro (`./dist/src/gro.js <args>`).
- **In a run of a task the [policy file](authority.md#its-tasks) lists,** in a project with a Node gro: where the fix is the Node gro, the message names the task's entry to drop instead of a command, since `gro task` then runs it there.
  - That holds too for a module of Gro's that runs only on Node ([what Gro's library refuses](#what-gros-library-refuses)).
  - A module of Gro's own checkout that names a Node built-in is still told the checkout's command.
- **In an [eval](eval.md),** which imports no builtin module and has no Node gro to fall back on: the project's module is told to compute its value without the built-in.
  A package's module is told to use a version of the package that doesn't import it.

A `node:` specifier that names no built-in gro knows of, like `node:nonexistent`, is refused saying so, with a fix for its importer.

Some names near a built-in's resolve as packages:

- a name only `node:` reaches, like `test`, as in Node
- a subpath that names no built-in, like `punycode/`, as in Node
- an internal starting with `_`, like `_http_agent`, where Node resolves the internal. npm publishes no package of such a name.

Unlike a missing package, a Node built-in refused to an `import()` fails the run even when the program catches it, and is listed ([run](run.md#a-refusal-fails-the-run)).
So code that probes for Node and branches on the refusal fails, rather than taking a path it wouldn't take on Node.
A caught refusal from `import.meta.resolve` doesn't fail the run, since it imports nothing.

This is a [guardrail](glossary.md#guardrail) against careless code.
Code that means to detect Node can do so unrecorded, by `typeof process` or another global, or by `import.meta.resolve`.

### A target that's refused

An `"exports"` or `"imports"` target can be refused before any file is looked up.
The table says whether an array falls back past such a target, and whether the run fails when the program catches an `import()` of it ([run](run.md#a-refusal-fails-the-run)):

| target | in | Node | an array falls back past it | a caught `import()` fails the run |
| --- | --- | --- | --- | --- |
| starts with `../` or `/`, or is a URL (`node:fs` included) | both | refuses | yes | yes |
| has a `.`, `..`, or `node_modules` segment | both | refuses | yes | yes |
| leaves the directory of its `package.json` by its text (`"./..?x"`) | both | refuses | yes | yes |
| has an empty segment | `"imports"` | loads, but refuses a trailing `/` as a directory | no | yes |
| is a Node built-in's bare name (`"#fs": "fs"`) | `"imports"` | resolves | no | yes |
| names a package or builtin module (`"#dep": "dep"`) | `"imports"` | resolves | no | no |
| names nothing (`".x"`, a `#` specifier) | `"imports"` | refuses | no | no |
| doesn't start with `./`, `../`, or `/` and isn't a URL (`"x.js"`) | `"exports"` | refuses | yes | no |
| isn't a target at all (a number) | both | refuses | yes | no |

- The fix for a target that names a package or builtin module is to import it by its name.
- A target that is a Node built-in's bare name is refused as that name is, with the same fix ([a Node built-in's refusal](#a-node-built-ins-refusal)).
  One written `node:fs` is refused as a URL, and the fix is to correct the target.
- Node loads a target whose `..` is split by a tab or a line break, when it stays inside the package.
- An `"exports"` target with an empty segment of its own loads, as in Node.
- An array stops at a target it doesn't fall back past, and that target decides the error.
- When it falls back past every target, the last invalid one decides the error, and whether the run fails. A `null` after that one means not mapped.
  A caught `import()` through `["../x.js", 1]` doesn't fail the run, and one through `[1, "../x.js"]` does.
- A pattern's match can be refused too ([patterns and targets](#patterns-and-targets)).
  An array doesn't fall back past one, and a caught `import()` of it fails the run.

### A refused grant

When a module of an installed or linked package is refused a builtin module's grant, the message names the grant and the package, then says why:

- **An entry of the [policy file](authority.md#the-policy-file) could accept the grant:** it names what the file would have to accept.
- **No entry can name the package:** it says why and gives a fix, like handing the package what it needs from the project's code.
  If gro couldn't look for what the project root's own `node_modules` holds under that name, it says so and gives no fix.
- **The file can't accept that grant for a package yet:** it says so.
  The fix is for the project's code to hand the package what it needs, or to use a version of the package that doesn't import it.
- **The file accepts the grant, but the run doesn't hold it:** it says so.
- **The file accepts the package, but not this copy as the run started:** it says which, and gives no fix.
  The package wasn't installed when the run started, the file accepts another copy of it, or the copy it accepts couldn't be looked for.

### Reserved specifiers

The builtin table refuses these, and never looks them up as packages.
So none of them changes meaning when its builtin module is built.

- **The `.js` spelling of a builtin module** (`@fuzdev/gro/args.js`). The message names the one to import.
- **A host module not built on gro yet,** in either spelling, like `@fuzdev/gro/watch.ts`.
  [Host modules](host_modules.md#the-modules) marks each one "not yet", and the message says so.
- **`@fuzdev/gro/process.ts` and `@fuzdev/gro/process_error.ts`,** in either spelling. Gro has neither, since their members are modules of their own.
  The message names those modules (the process modules, or `env_error.ts` and `stdio_error.ts`) and says which of them gro has so far.
- **A respelling of any of these, or of a builtin module's specifier:** one whose subpath a package's `"exports"` would turn into the same path.
  - It can be percent-encoded (`@fuzdev/gro/arg%73.ts`), or have a query or fragment (`@fuzdev/gro/fs.js?.ts`), a tab, or a line break.
  - The resolver reads the subpath as URL parsing and path decoding do, whatever patterns an installed package has.

Any other spelling, like `@fuzdev/gro/args`, resolves in [Gro's library](#gros-library), never to a package.
That one is refused, since Gro has no module at that path.

### Import attributes

Attributes follow the language's rule: `type` is the one key supported.
An attribute under any other key (`with {x: 'y'}`) is refused before anything resolves, for a static import and `import()`, and for a file and a builtin module alike.

- **On a builtin module,** any `type` (`with {type: 'json'}`) is refused before the grant is checked.
- **On a file,** `type` is checked against the file's name when the file loads.
  A `.json` file loads as a JSON module only `with {type: 'json'}`, and any other module only with no `type` ([run](run.md#import-attributes)).

A `.json` file resolves as any module does, so `import.meta.resolve('./data.json')` returns its URL. No `"type"` is read for one.

A source-phase import of a builtin module (`import source`, `import.source()`) is refused, since a builtin module has no source.

### What Gro's library refuses

Each refusal names the module, and none is looked up as a package:

- **A module under `internal/`,** which the package's `"exports"` null on Node too.
- **A module of Gro's that runs only on Node,** which gro doesn't carry, like `@fuzdev/gro/invoke.ts`, or `library_load.ts`, which reaches Node.
  The fix is to run it unconfined on the Node gro: `node_modules/.bin/gro <args>` at the root of a project that installs `@fuzdev/gro`,
  or `./dist/src/gro.js <args>` at the root of Gro's own checkout.
- **The `.js` spelling of a module's `.ts` path** (`@fuzdev/gro/task_args.js`). The message names the one to import.
- **Any other path,** which names no module of Gro's (`@fuzdev/gro/task_args`).

A run with no copy of the library, like `gro eval`'s, refuses every specifier of Gro's that isn't a builtin module's.

These refusals, and those of [Gro's peers](#what-gros-library-imports), are gro's own rules, as a reserved specifier's is, never a missing optional dependency to probe for.
So an `import()` refused by one fails a `gro run` even when the program catches it ([run](run.md#a-refusal-fails-the-run)).

### Gro's own checkout

A project whose `package.json` names `@fuzdev/gro` is Gro's own checkout.
There, a host module's own file resolves as it does in [the library the binary carries](#what-gros-library-imports), so the Node implementation doesn't load.

- It applies when a module of the project's names a host module's file in the checkout's `src/lib`
  by a relative, absolute, `file:`, or `#` specifier (`./fs.ts`, `#lib/fs.ts`).
- The import gets that builtin module, or the refusal of one not on gro yet.
- The path's text decides it, and nothing is read for it.
- Everything else resolves on disk as in any project: any other file, a package's module, and a path that ends in `/` or has a query or fragment.

It's a resolution rule, not a protection.
A project that claims the name gains only the builtin module that `@fuzdev/gro/fs.ts` names from any project, under the same grant check when the graph links.

### What Gro's library imports

A library module's imports resolve by their form:

- **A relative specifier** resolves by its text, inside `src/lib` and never above it.
  A host module's file there (`./fs.ts`) is that builtin module, so the Node implementation never loads.
- **A bare specifier** resolves to a builtin module, to Gro's library, or to a package in the project root's `node_modules`.
  It's found as if Gro were installed there, with no self-reference.
  So Gro and the project's own modules share one copy of `@fuzdev/fuz_util` and the rest.
- **Any other specifier** (absolute, a URL, a `#` specifier) is refused.

A package the library imports must be one of Gro's peer dependencies, at a version in the range Gro's `package.json` declares.
The binary carries those ranges with the library.
It reads them as npm does, for the forms Gro declares: comparators like `>=`, carets like `^`, and either joined by `||`.
A prerelease is in a range only where the range names one of its release.

- **Not installed by the project:** refused, naming the fix (`npm i -D @fuzdev/fuz_util`).
- **Outside the range:** refused, naming the range to install.
- **Not declared by Gro:** refused, saying so.
- **Linked by name to the project's own modules:** refused, as for a package's import.

The check holds against version skew, not against a project that sets out to defeat it, since a `package.json` can name any version.

When another library module imports the same specifier later in the run, it's given the module the first import resolved to.
gro doesn't look in `node_modules` again, so it misses a package changed there during the run.

### Departures from Node

Where this doc says nothing else, the resolver follows Node's algorithm, and a differential test holds it to that.
Node resolves the cases in `crates/gro_runtime/tests/fixtures/resolution/cases.json` to the `expected.json` beside them
(`node oracle.js --write`, checked by Gro's own tests under Node).
The resolver's test must resolve each case the same, unless the case declares a departure.
A departure says why, and what gro does instead: the refusal, or the URL it resolves to.

Most departures refuse what Node loads, but not all.
gro can pick another target than Node does where different conditions match, and it loads `.ts` inside `node_modules`, which Node refuses.

#### Leaving a root

Every module stays inside its [root](#roots-and-origins), checked on its real path, after every symlink.
Node allows every one of these crossings, and each bypasses the package's `"exports"`.
`"exports"` is the boundary a package declares, and a grant decision reads a module's origin from the root.

- **A relative or absolute specifier** resolves only inside the importer's root: the project root for project code, the package's real root for package code. It never reaches:
  - outside the root
  - into a `node_modules` segment below the root, by its real path or as written.
    The written path counts because an in-tree checkout linked into `node_modules` has none in its real path.
  - into another admitted root nested in it, like an in-tree package reached as `./packages/foo/x.ts` once `foo` was imported by name

  The message names the path, the root, and the fix: import it by name, or for a path outside the root, move it inside or install it as a package.
  An installed package whose own relative import leaves its root is reaching outside itself, so the fix is a version of the package that doesn't.
- **A package's `"exports"` target** stays inside the package's real root by the same rules, so a target symlinked out of the package is refused.
  The fix is a version of the package whose `"exports"` stay inside it.
- **A self-reference's target** stays inside both the importer's root and its package's directory.
  That's the directory the `package.json` was found in, so a symlinked `package.json` can't move it.
- **An `"imports"` target** stays inside both the importer's root and the directory of its `package.json`, where Node checks only the target's text.
- **A package's bare import that resolves into the project root** is refused,
  since a bare specifier is the one way left for a package to reach the project and the grants its modules hold ([builtin modules](#builtin-modules)).
- **A file whose root would depend on the import order** fails the import, which names both roots and never chooses one.
  It happens when a relative specifier reaches a file, and its package is then admitted by name around it. The fix is to import it by name everywhere.
  When both roots are packages, one nested in the other holds the file, and the fix is to import it through only one.

`import.meta.resolve` runs the same checks and admits nothing.
So `import(import.meta.resolve('foo'))` for an installed `foo` names a path into `node_modules`, and is refused with the fix: `import('foo')`.
That refusal fails a `gro run` even when the program catches it ([run](run.md#a-refusal-fails-the-run)).

#### The file loaded is the file resolved

Node reads whatever is at the path when it loads, and checks nothing.
gro refuses a file swapped between resolving and loading, whether the file itself or a directory on its path was replaced: by a rename over it, a symlink, or a FIFO put in its place.
The load fails with `cannot load <url>: the file at its path is not the one resolved, so it isn't loaded`.

- **When it looks a file up,** the resolver opens it once. From that handle it takes the real path, as the kernel names it, and the file's identity: its device and inode numbers and its birth time.
  So both are one file's, whatever is renamed or swapped around it.
- **When it loads,** the loader opens the path without blocking and compares the open file's identity with the one resolved.
  It reads the source from that open file, never from the path again.
- **`/proc` must be mounted,** since the real path is read from `/proc/self/fd`.
  Where it isn't, every lookup that finds an entry fails naming `/proc/self/fd`, under `-A` too.
- **The first resolution of a URL is the one checked.** Resolving it again changes nothing, and a module already loaded is served from the module map, not read again.

What it doesn't tell apart:

- A file removed and made again is told apart by its birth time, since ext4 hands the new file the old one's inode number.
  The remade file loads where the filesystem records no birth time, or where the file is remade within the same tick of its clock.
- A file removed while it's looked up is found absent.

The lookup walks the path as an open does.
So a path that enters a directory the process can't search fails there, as an open of it would, even where a `..` would leave that directory again.

A `package.json` is read the same way, checked against its own lookup:

- **In `gro eval`,** which records its graph in full, each `package.json` is read once per run.
  - A later resolution that finds the same file is served the first read's bytes, even when the file was rewritten in place since.
  - One that finds another file at the path is refused.
  - So every resolution in the run parses the same bytes, whose BLAKE3 hash the graph keeps.
- **In `gro run` and every `gro <command>`,** each parse is kept for the run, and the file is read again when its lookup finds it changed.
- **A `"type"` changed since a module loaded** doesn't refuse that module, as in Node, which reads each `package.json` once a process.
  It doesn't refuse an `import()` that retries a module whose source loaded and then failed to compile or link either.
  That module's file is still checked to be the one resolved.

#### Finding a package

- **The `node_modules` search stops at the project root, which is found first.** Node searches every ancestor's `node_modules`.
  - The project root is the directory of the first `package.json` at or above the importer, outside `node_modules`, that isn't a type marker.
    A type marker is a JSON object whose keys are all `"type"` or `"sideEffects"`, an empty object included, like `dist/esm/package.json`.
  - For an importer inside `node_modules`, the project root is the directory holding its outermost `node_modules`, whatever is there, and its `package.json` is never read.
    So a package's own imports resolve within the `node_modules` it was installed into: the project's, or another checkout's that a symlinked `node_modules` leads to.
  - The search then runs from the importer up to the root's own `node_modules`, so a `node_modules` planted above a project never resolves.
  - Any `package.json` but a type marker ends the walk, whether or not it has a name.
    So an uninstalled project fails instead of resolving a parent directory's packages. The fix is to install the package into the project root's `node_modules`.
  - npm and yarn workspaces, whose packages install at the workspace's root, aren't supported ([designed](#designed)).
- **A file with no project root gets no bare import of a package but its own.** Node would search every ancestor.
  - A self-reference still resolves through its own package's `"exports"`, inside its package's directory, like a module in an installed package importing that package by name.
  - Any other bare specifier that names a package is refused, naming the importer's directory and the fix: a `package.json` at the project root, with the package installed in the `node_modules` beside it.
  - Its relative imports still resolve inside the entry's directory, which is the graph's root when there's no `package.json` ([roots](#roots-and-origins)).
- **A world-writable directory ends every walk up, and neither a `package.json` nor a `node_modules` in it is read.** Node reads them all.
  So in Node, a `package.json` or `node_modules` that any user can plant in `/tmp` supplies packages, a self-reference, or `#` mappings to every module below it.
  - No `package.json` there is used as a project root, as a `"type"` scope, or as the scope a self-reference or a `#` specifier reads.
  - World-writable is the other-write bit (`0o002`), whatever the sticky bit. A group-writable directory doesn't stop a walk.
  - The importer's own directory counts. So a module directly in `/tmp` runs with relative imports only, and a `.js` file there has no `"type"` scope and is refused.
  - Module files are outside the rule. One in a world-writable directory still loads by a relative specifier or as a package's `"exports"` target, as an entry directly in `/tmp` does, though a walk up from it still stops there.
- **A package found through a world-writable directory is refused,** since any user can plant or replace a package there.
  The message names the directory and the fix: remove its other-write bit (`chmod o-w`), then reinstall the package. The directories checked are:
  - the `node_modules` the package is installed in, its scope's directory (`@scope`), and its own root
  - for a linked `node_modules` or `@scope`, its real parent
  - for a package reached through a symlinked entry, the real directories holding it. pnpm's and Deno's stores install packages this way, and a linked checkout is one too.
    - Each directory is checked, up to the real `node_modules` it was found through or the importer's own directories.
    - When its real path passes neither, only as many are checked as its name has segments: the store directory holding it, and for a scoped name its `@scope` too.
      So a checkout linked from under `/tmp` isn't refused for `/tmp` itself.

#### Reading `package.json`

- **Every `package.json` the walk for the project root passes outside `node_modules` is read,** to tell a type marker from a project root.
  So an invalid one fails the import, where Node never reads it. Correct the file.
  Invalid means not a JSON object, a `"name"` or `"type"` that isn't a string, over 16 MiB, or a special file.
- **JSON past what the parser reads makes a `package.json` invalid,** a package's and the project's own alike, where Node's `JSON.parse` reads it.
  The import fails with the parser's reason. Correct the file, or reinstall the package it's in. The cases are:
  - a lone surrogate escape (`"\ud83d"`)
  - arrays and objects nested 128 deep, counting the outermost object
  - a number too large in magnitude for a double (`1e400`)
- **A duplicated key keeps its last value,** as `JSON.parse` does, where Node checks every occurrence.

#### Module formats

- **A `.js` file with no `package.json` above it is refused,** where Node guesses its format from the code.
  Rename it to `.mjs`, which needs none, or add a `package.json` with `"type": "module"`.
- **A `.js` file under a `package.json` with no `"type"` is refused.**
  Node runs it as an ES module when its code has ES syntax, with a `MODULE_TYPELESS_PACKAGE_JSON` warning outside `node_modules`.
  Add `"type": "module"`, or rename the file to `.mjs`. For a package's file, use a version with an ES module build.
- **A `.ts` file is always an ES module.** Node reads `"type"` and the code, and may run it as CommonJS. `.cts` is refused.
- **`.ts` inside `node_modules` is stripped like any other,** where Node refuses it.

CommonJS, `main`, and Node's built-ins are refused everywhere ([specifiers](#specifiers)).

#### Names and conditions

- **A specifier of Gro's package resolves to the library the binary carries,** never to a package ([Gro's library](#gros-library)).
  Node resolves it through the installed package's `"exports"`.
- **A scoped name with an empty, `.`, or `..` segment is refused,** where Node accepts it.
- **`import.meta.resolve` of a path that names no file throws,** where Node returns its URL.
- **The only conditions that match are `gro`, `import`, `default`, and, where a run adds it, `development`** ([specifiers](#specifiers)).
  Node's `node`, `module-sync`, and `require` don't match, and neither do `browser` and `svelte`.
  So gro picks another file than Node does where a target lists `node` or `module-sync` ahead of `gro`, `import`, and `default`, or `gro` ahead of Node's.
  The set grows only by a decision.

#### Patterns and targets

When a pattern's match is refused, import the module by its plain subpath or path.

- **A pattern's match can't hide a `..` behind a tab or a line break** (`.\t.`), which URL parsing drops.
  Node substitutes it unchecked and loads what it names outside the package.
- **A pattern's match can't make an empty segment the target doesn't have.**
  Node substitutes it and loads what it names, with a deprecation warning for the trailing `/` (DEP0155). The message names the pattern and the match.
  - A `/` at the match's edge beside a `/` in the target makes one, as a subpath ending in `/` does:
    `pkg/x/` through `"./*": "./lib/*/index.js"` is `lib/x//index.js`.
  - So does an empty segment inside the match.
  - An `"exports"` target's own empty segment (`./lib//a.js`) still loads, as in Node.
- **An `"imports"` target can't have an empty segment of its own either** (`./lib//a.js`), where Node loads it with a deprecation warning.
  A trailing `/` is one too, which Node refuses as a directory.
  It's refused wherever an array reaches it, never fallen back past. Correct the target.
- **A pattern's match can't spell a `.`, `..`, or `node_modules` segment together with the `"imports"` target around it,**
  as `modules` does in `"./node_*"` and `e%2e` does in `"./%2*"`. Node checks the two apart and loads what they name.
- **An `"imports"` target that names a package or builtin module is refused.** Node resolves it as a bare specifier from the `package.json`'s directory.
  Import it by its name.

## Designed

[status](status.md) is the one table of what's built and what isn't, and each row names the doc that owns it.

Workspace support isn't built.
npm and yarn workspaces install their packages at the workspace's root, which the package search doesn't reach.
A workspace sibling or a tool package that imports the app by name is refused ([builtin modules](#builtin-modules)).
How a package's reach into the project is accepted is an [open question](runtime.md#open-questions).
