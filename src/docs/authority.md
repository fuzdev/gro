# authority

> The runtime's security model: authority by import with nothing ambient, grants and the policy file,
> the three run kinds, what holds by construction and what by default, the threat model, imports or globals, and its open questions

> **status**: this page states the model as designed, and part of it is built. Each part says which it is.
> [status](status.md) has what's built across the runtime's docs.
>
> - **Built:**
>   - the omissions: no runtime namespace, no Node compat, no remote imports, and no authority globals
>   - the link-time grant check by origin, and the grant flags [run](run.md#usage) lists
>   - the policy file for what [it accepts so far](#the-policy-file), with `gro policy` and `gro check`'s diff of it
>   - the kernel [box](box.md) under `gro eval`, every `gro run` but `-A`, and every command of Gro's that gro runs, where the box can go up
> - **Not built:**
>   - the `watch` host module
>   - a package's `env` and `spawn`, and a task's or a script's own grants
>   - this machine's acceptance of anything but linked directories, and the command that accepts a package
>   - the deny overlays, the seal, and lockdown

The [glossary](glossary.md) defines the terms these docs use. This page leans on these:

- **Host modules** are the imports that reach the OS: fs, spawn, watch, net, and the process modules ([host modules](host_modules.md)).
  Each import of one is a visible edge in the graph.
  The running process is one module per kind of authority it carries, each its own grant ([the process modules](process_modules.md)).
- **Authority globals** are the web globals that would carry authority:
  the network, storage that outlives the run, a channel found by name, code outside the graph.
  Gro has none, since a global reaches every module in the graph.
  Each is an import instead, if Gro implements it, like the network on the `net` import. Every other web global is pure.
- A **grant** is one accepted reach, like a host module, named hosts, or a read root.
  It's given for a run, or accepted for a package in every run of the project.
  An [origin](glossary.md#origin), the project or one package, holds it, so any module of that origin may import what it's granted, and nothing is scoped per module.
- The **policy file**, `gro.policy.json`, is the committed record of the grants accepted in review for packages and the project's tasks ([the policy file](#the-policy-file)).
- Every run is one of three **kinds**, by what it reaches and depends on: hermetic (replayable), confined (bounded), or unconfined.
- A **box** is the kernel rules one process is held in, with every program it starts ([box](box.md)).
  It's a coarser form of the grant set, enforced as Linux kernel rules (Landlock, seccomp) under the runtime's own checks.
  It's built as `gro eval`'s box and as the run's box, which every command of Gro's that gro runs starts in, as does every `gro run` but `-A`, where the box can go up.

The sections up to [case by case](#case-by-case) are the model.
That section has the policy file's rules, its tasks, what `gro policy` and `gro check` diff and list, what the shared realm leaves in reach, and the authority map.

## Secure by default

Code starts with nothing and gets only what it's granted, by a flag, the policy file, or a run's defaults.
Today the defaults give the project's own modules `args`, `exit`, `stdin`, `stdout`, `stderr`, and an `fs` reading the whole project ([run](run.md#what-a-run-reaches)).
A program a run starts is bounded by its box, and the run's grants only shape that box.

Confinement is the default, with no flag to turn it on.

- **`gro run -A`** turns it off. `-A` is the [escape hatch](glossary.md#escape-hatch), Deno's `--allow-all`, which gro spells only `-A`.
- **A command of Gro's that gro runs itself** refuses `-A`, so its run is always boxed.
  The Node gro is the one unconfined way to run it: `node_modules/.bin/gro`, or `./dist/src/gro.js` in Gro's own checkout.
- **A command gro leaves to Node** passes `-A` to the Node gro.

Widening is a visible act, reviewed like a lockfile change.

As designed, a run gets these, with what's built marked:

- **Without asking:** what project code reaches through the host modules it imports, scoped to reads under the project root.
- **Once the committed policy file accepts it, in review:**
  - writes in the project, but to what the box leaves out
  - the programs it starts
  - the public env names it declares (`HOME`, `LANG`, `TERM`, `TZ`, and `CI`)
  - any host module a dependency imports (built for a package's `args`, `exit`, `stdin`, `stdout`, `stderr`, `fs`, and `net`)
- **Once this machine accepts it too**, since a cloned repo's file can't vouch for itself:
  - reads and writes outside the project
  - writes into `.git`, `node_modules`, or another top-level dot-entry
  - every other env name
  - the network, by named hosts. Accepting a blanket grant is designed too, the same way and shown as the widest class.

  One case is built: the directories outside the project its boxed runs read through links ([machine trust](box.md#machine-trust)).
- **Denied by default inside what a run may reach:** the [deny overlays](glossary.md#deny-overlays), designed for after the first release.
  - They deny `.env*` files except through the host's env reader, credential files (`~/.ssh`, `.git/config`), and writes under `.git` or `node_modules`.
  - They're checks of the runtime's own `fs`, which no tool meets.
  - The first release's box leaves the project's `.env*` files and `.git/config` readable, and the directories tools own in `node_modules` writable ([threat model](#what-the-first-release-is-for)).
- **Refused by a run's box, whatever is granted:** the environment, memory, and working directory of any process outside it.
  It can read such a process's command line where the run has no process list of its own ([box](box.md#proc)).
  `-A` runs in no box and reads all of them.
- **Under `gro eval`:** the module files of its project and linked packages, read-only, with no network, writes, env, or spawn.
  The kernel admits those trees whole today ([eval](eval.md#the-box)).
  The JIT is off unless a flag turns it on. With it off V8 has no `WebAssembly` at all, so a config that uses WASM needs the flag.
- **For native code:** FFI, a grant that loads the library in a confined process of its own, not the runtime's, even under `-A`.

### How grants are proposed and accepted

The source proposes grants by the host modules it imports, and the committed policy file authorizes them.
A script's needs are a static property of its import graph, so least privilege is designed to need no hand-written permission list.
A file that imports only `fuz_util` and the fs module can't spawn or fetch.

The unit for `gro run` is one file's graph.
A tool that runs several entries in one invocation, like Gro's tasks, holds their union ([Gro's workflow](runtime.md#gros-workflow-on-the-runtime)).

**A dependency bump that newly imports a host module** the package's entry in the policy file doesn't accept fails at link time, in every run on gro that loads it, short of `-A`.
It's the same shape as a lockfile change.
`gro check` on gro fails on that bump before any JS runs, within two limits ([in `gro check`](#in-gro-check)):

- It fails for a kind a package can be accepted: `args`, `exit`, `stdin`, `stdout`, `stderr`, `fs`, and `net`.
  A package's new `env` or `spawn`, which no entry accepts yet, prints without failing it.
- It fails only where what it runs from the project reaches the package: the config, the genfiles, and the listed tasks, never a `gro run` script.

You write an entry into the file by hand, since the command that accepts a package isn't built.

**The loader enforces what inference proposes.** Every edge, literal or computed, is checked against the importer's accepted grants when it links.
So the policy holds even where a static walk can't see an `import()` whose specifier is computed.
An `import()` in code compiled from a string, which has no importer of its own, is refused ([run](run.md#code-compiled-from-a-string)).

**A flag grants for one run** and is recorded nowhere. Use one for a run outside any project, or one that needs a grant just once.
Flags use Deno's spelling (`--allow-read=.`, `--allow-env=A,B`, `--allow-net=api.example.com`), and `-A` is the same flag at its widest.
A bare `--allow-env` is a usage error, not Deno's grant of every name.

**The network is included.** `fetch` arrives by import, as `net.fetch`.
So a dependency that starts fetching is a new edge in the graph, and the diff names the package.

#### Against the code agents write

A widening of the policy file is a [review signal](glossary.md#review-signal) against the code agents write: a diff someone has to read.
What an agent's code may reach sits in one small file a person can audit, and the runtime enforces what it records (built for what the [policy file](#the-policy-file) holds so far).

Against the agent itself it's nothing, since the agent already holds your shell's authority.

- A boxed run of the project doesn't write that file ([the policy file](#the-policy-file) has the exceptions), but an agent driving your shell or an editor can.
- For a project without a review process "accepted" means whoever last edited it, which can be an agent.
- Review, harness rules, and a push gate cover the normal case but aren't a structural guarantee.
  A signed acceptance is designed for when it's needed ([open questions](#open-questions)).

### The policy file

A project's policy file, `gro.policy.json` beside its `package.json`, accepts packages the grants their own modules import:

```json
{
	"packages": {
		"some_package": {"stdout": true, "exit": true},
		"@scope/other": {"args": true, "fs": {"read": ["src", "static"], "write": ["static/generated"], "temp": true}},
		"some_client": {"net": {"hosts": ["api.example.com", "*.example.org"]}}
	}
}
```

Built so far are these package grants:

- `args`, `exit`, `stdin`, `stdout`, and `stderr`, which scope nothing, each `true`
- `fs`, an object whose `read` and `write` are each a list of the project's directories and whose `temp` is `true`
- `net`, an object whose `hosts` is a list of hosts spelled as [`--allow-net=`](run.md#the-grant-flags) takes them

`env`, `spawn`, and the host modules not on gro yet can't be accepted for a package.
A module that needs no grant takes no entry, and neither does a package that takes its capabilities as parameters. No package is known to need an entry yet.

A package holds only what's both accepted and granted to the run, so what `packages` accepts widens no run.
An entry accepts the package's directory, not its contents, so a module written there before it's first imported holds what the package is accepted.

- **Who reads it.** `gro run` of an entry in a project, every command of Gro's that runs on gro, and `gro task <path>` to decide where it runs.
  Each reads it once, before the box goes up and any JS runs.
  `gro run -A`, `gro eval`, an entry in no project, and the Node gro read none.
- **Where it's read, a file that's there is a policy, or gro refuses it**, exit 2, before anything runs ([the policy file's rules](#the-policy-files-rules)).
- **Its `tasks`** decide where `gro task <path>` runs a listed task and with which builtins' grants, a boundary.
  The refusal of an invoke the entry doesn't list is a guardrail ([its tasks](#its-tasks)).
- **What checks it.** `gro policy` diffs and lists the file ([listing it](#listing-it)).
  `gro check` on gro fails on a need an entry of the file could accept ([in `gro check`](#in-gro-check)).

What it bounds:

- **What a package imports.** The link check is a [boundary](glossary.md#boundary) for what a package obtains by importing a host module, and for nothing else.
  A package is never limited in what it's handed:
  - a package that reexports a host module it's accepted hands it to every module that imports it, and a handle it passes along goes with it
  - until the intrinsics are frozen, a package accepted nothing can patch a shared prototype, or a global like `Promise`, and catch what an accepted package passes through it ([threat model](#threat-model))
- **The directories a package's `fs` reaches**, those its entry names, are a [guardrail](glossary.md#guardrail) until the intrinsics are frozen.
  The `fs` checks are native, and the package a handle acts as is data no JS holds. Three kinds of package still get past those directories, the first in a few lines of code:
  - one that patches an intrinsic a project handle passes through, catches the handle, and acts as the project with it
  - one handed a project handle, which acts as the project
  - one that imports an accepted package's reexport of its namespace, which acts as that package

  The run's box reads the whole project, so no boundary covers what the entry leaves out.
- **The hosts a package's `net` reaches**, those its entry names, are a [guardrail](glossary.md#guardrail) until the intrinsics are frozen, defeated by the same code:
  a patched intrinsic that catches a project handle or its `fetch`, one the package is handed, or an accepted package's reexport.
  The [network helper](glossary.md#network-helper) is a boundary for the run's hosts alone, since it can't tell a package's request from the project's.
- **What `exit` and the streams do** is the run's, so accepting them lets a package end the run and write what the terminal shows.

What writes it. The file itself is a [review signal](glossary.md#review-signal) to whoever reads its diff.

- No boxed run of its project writes its contents: the run's box gives it no rule, a [boundary](glossary.md#boundary), the kernel's, against every process in the run,
  and a file with a second name, which a run could write, is refused before anything runs.
  There's one way past it. A process outside the run, which is [outside the model](#outside-the-model), can make a boxed run of the project write it, by renaming a top-level file the run may write onto the policy file's name,
  since the box holds each entry by the file it was as the run started, never by its name.
- **Anything in no box:** a command gro leaves to the Node gro, `gro run -A`, a `gro run` under `GRO_FALLBACK=all` where Landlock can't hold one, an editor, or a shell.
  Each decides what the next run accepts, as it does by writing `package.json` or the sources.
- **Another project's boxed run** granted a write on a directory holding it, an outer project's write command among them, which Landlock can't carve out.

The run's mounts hold the file's mode.
But where the host refuses the run user namespaces the mode stays changeable, and the next run refuses a file whose mode keeps it from reading it ([box](box.md#the-runs-mounts)).

### Run kinds

Today `gro eval` is the hermetic kind, and `gro run` is confined, or unconfined under `-A`.
As designed, every run is one of three kinds, derived from its grants and recorded in the policy file, so an entry that stops being hermetic is a reviewed diff.

| kind       | network and spawn | clock and randomness | reads                         | replays |
| ---------- | ----------------- | -------------------- | ----------------------------- | ------- |
| hermetic   | none              | fixed or denied      | under the root, each recorded | exactly |
| confined   | by grant          | real                 | by grant                      | no      |
| unconfined | all (`-A`)        | real                 | all (`-A`)                    | no      |

- **Hermetic.** `gro eval` is hermetic, with the gaps [eval](eval.md#the-graph) lists, as Gro's gen files are designed to be.
  A hermetic run also gets no storage and no by-name channels, since persistence and cross-run channels break replay.
- **Confined.** A grant is always a grant of something specific.
  So granting individually, even a blanket network grant, keeps a run confined, with a wider reach shown in the diff.
  A net grant names hosts, each alone or, as `*.example.com`, every name under one, or is a blanket grant, `'*'`, which is every host at a public address.
- **Unconfined.** Only `-A` and the named unconfined phases below run unconfined.
  `-A` widens every grant and adds no global: a free `fetch` still fails.

Every spawn grant is shown in the diff as bounded by its [box](glossary.md#box) alone.
For most programs the arguments are code (`git -c core.sshCommand=…`, `node -e`), so a handle on the binary bounds the binary, not what it does.
A shell, or a child given the whole environment, is shown as `-A`.

### By construction or by default

The guarantees come in two kinds.

**Some hold by construction**, with no setting that changes them:

- **Authority enters by an import**, so what a run can reach is a static fact. Which of its modules ends up holding a capability is not.
- **There's no `process` global, no Node compat, no remote import, and no runtime namespace** (built).
  The core's own op table and the host's functions are removed from the global object at startup.
  Each native member, and the function that makes them, checks its grant again as its first step, so no leaked reference to the core reaches around the loader.
  Tests hold that, rather than the compiler.
- **A WASM module can reach only what its instantiator hands it**, and one imported as an ES module declares that statically.
- **Native code stays out of the runtime's process**, `-A` included. There's no FFI, and as designed it loads its library in a confined process of its own.

**The rest hold by default**, where a policy entry or `-A` widens them and the diff shows it:

- the read and write roots, and the net hosts
- the deny overlays (designed: checks of the runtime's own `fs`, which no tool meets)
- the cleared environment with a small base set for children
- the kernel rules
- whether a run stays hermetic

A widening of the second kind is a diff accepted in review, and as designed this machine's acceptance where it reaches past the project's box.
The first kind has nothing to widen.

The exceptions are explicit and labeled:

- **`-A`** is the one flag that widens every default above at once, and is never one itself.
- **Some grants are as strong**, like a child's whole environment, and are shown that way.
- **Named unconfined phases** (designed). A tool built on the runtime names them, and they're shown that way in the policy diff, with credentials passed to the one process that needs them.
  Gro's are `publish`, `deploy`, and `commit`, which push and use credentials, and `changeset`, which installs packages.

#### The global object

The global object is the one dynamic channel. Today it's extensible.

As designed it's sealed (made non-extensible) after bootstrap, so a handed capability can't be stashed there as a new global.
A package that adds a global, like a polyfill, then needs a policy entry naming it.
The names that carry authority are refused, so routing a capability back into a global fails loudly.
Like any global, an added one's effect covers the whole invocation.

Existing globals and the shared prototypes stay mutable, as in browsers ([open questions](#open-questions) has the shared-prototype route back to a free `fetch`).
That leaves two things:

- A reference parked on one is handing, which can widen what other modules reach but never what its holder could.
- Patching goes further: a module that patches a shared prototype can interpose on calls that pass through it, and so obtain capabilities it was never handed.

[What the shared realm leaves in reach](#what-the-shared-realm-leaves-in-reach) has the cases: builtin modules, lazily loaded web scripts, the web classes' objects, and the console.

Against a dependency treated as hostile the realm isn't the boundary.
Freezing the intrinsics, adopted for confined runs, isn't built ([open questions](#open-questions)).

### Friction and costs

Security-first runtimes earned a reputation for friction, with flags on every run, prompts mid-execution, and `-A` as the habit that follows.
Gro is designed to have none of those.

Today:

- `gro run` has no prompts. It widens only by its one-run flags, which [run](run.md#usage) lists, and a package's reach by the [policy file](#the-policy-file).
- A run in a project that only reads its project's files has no flags.
- A denial in the entry's static graph fires at link time, before any confined code has written to your terminal.

As designed:

- A run that writes in its project, or starts a program, declares it once, in the policy file.
- The one moment worth a human's attention arrives as a diff with a copyable fix, never a prompt.
  It's when the graph newly reaches the network, a process, or files outside the project.
- The fix is a fixed command that recomputes the diff itself ([box](box.md#the-terminal) has why that matters).

The costs are elsewhere:

- **No Node compat and no runtime namespace**, so code written for Node or Deno needs porting.
  A dependency that probes for Node by an `import()` of a built-in it catches still fails the run, with nothing to accept it ([run](run.md#a-refusal-fails-the-run)).
- **Strict ESM**, so an npm package without `exports`, or one that's CommonJS, is refused.
- **TypeScript's erasable syntax only.**
- **No global carries authority**, so a package that reaches the network only through the global `fetch` isn't supported.

## Threat model

What's built today:

- `gro eval`'s box
- the run's box for `gro run` and `gro <command>`
- for those two, the link-time grant check over the builtin modules built so far, each handle's scope, and the pinned programs

Two ways to run are held by less:

- `gro run -A`, and under `GRO_FALLBACK=all` a `gro run` where the box can't go up, run in no box, so an engine exploit there isn't contained.
- A command run on the Node gro (`gro check` there, or a [fallback](glossary.md#fallback)) is confined by nothing.

The rest of this section is the model as designed, with what's built marked.

### Three kinds of protection

Each mechanism in these docs is named as one of three kinds, with what defeats it:

- a [boundary](glossary.md#boundary) holds against code built to defeat it, because it's a native check, a separate process, or the kernel,
  like the link-time grant check, a handle's scope, a pin, or a [box](glossary.md#box)
- a [guardrail](glossary.md#guardrail) is enforced in the shared realm or by convention, and holds against mistakes, not intent,
  like a builtin's `host`, a narrowed handle in first-party code, or the frozen grants table
- a [review signal](glossary.md#review-signal) reports without enforcing,
  like the install check `gro check` runs, the policy file's diff in review, or a grant diff (designed)

### What it protects, and whom it trusts

The assets:

- secrets in the environment and in files (`.env*`, credential files under the home directory, `.git/config`)
- the user's files outside the project
- the network
- the terminal, with whatever logs it, CI's public logs included
- the project's own tree, since later commands run it, some of them unconfined:
  `.git`'s hooks and config, `node_modules`, config files, `package.json` scripts, and the sources themselves

Gro trusts:

- its own code and the kernel
- the pinned programs as binaries, but never for what their arguments and config files make them do
- V8 for correctness, but not as a boundary
- whoever accepts the policy file
- whoever trusts on the machine the directories outside a project its boxed runs read ([box](box.md#machine-trust))

### Who it's against

- **Gro's own bug** is caught first by guardrails, like a builtin's `host` and the test that holds what Gro's own modules may import,
  and then by whatever bounds the adversaries below.
- **Careless code** is a dependency, task, genfile, or agent-written module that reaches further than it should without evading.
  It's refused at link time or at the call (built for `gro run` and `gro <command>`), and guardrails catch it too.
  `gro policy`'s diff attributes its widening (built).
  The widening fails `gro check` on gro where an entry of the policy file could accept it and gro runs the importing code from the project, its config, genfiles, or listed tasks (built).
- **A dependency built to steal** holds only what it's handed, since its origin is granted nothing unless accepted.
  That's built for `gro run` and `gro <command>`, where a package is granted nothing short of `-A` but what the [policy file](#the-policy-file) accepts.
  - When its object is logged behind a membrane, it also holds what the membrane hides of it ([the console prints the target](#what-the-shared-realm-leaves-in-reach)).
  - While the shared prototypes stay mutable it can patch one and catch a capability passing through project code. Then its bound is the invocation's whole grant set.
- **Deliberate code in the project** holds the invocation's whole grant set.
  The native checks and the box (built for `gro run` and `gro <command>`) bound it, and guardrails don't.
- **A child process**, whose arguments and config files are code, is bounded by its box.
  Under `gro run` and `gro <command>` that's a narrower box of its own inside the run's box (both built).
- **An engine exploit** is bounded by the box of the process it lands in, built for `gro eval`, `gro run`, and `gro <command>`.
  In `gro run` it reaches what the run's box reads and writes.
  The box reads a project's root whole. Of the directory of an entry in no project it reads only what a flag names, and the process holds the modules of the entry's import graph in memory.

#### Under a command of Gro's

Under `gro <cmd>` on gro (built, in the run's box), the invocation's grant set is the command's:
the CLI's own grants, every builtin in the command's closure with its programs and variables, and the grant flags.

- **Each builtin's `host`** is cut from that set by the builtin's own grants, a guardrail against Gro's own mistakes.
- **The project's code shares the realm.** The config, the genfiles, and a task the policy file lists ([its tasks](#its-tasks)) run as the project's own modules, at its [origin](glossary.md#origin) by their paths.
  They're imported through the [generated entry](glossary.md#generated-entry), and import any host module the set holds.
  An unlisted `gro task <path>` runs on the Node gro.

  A package they import, granted nothing itself, can patch a shared prototype a builtin's handles pass through.
  So that code holds the command's whole set ([task](task.md#a-builtins-host-and-grants)).
- **The Node tools a command spawns are held by the box**, by paths and the network rather than the grant set, until they leave the loop at the distant end of the [roadmap](runtime.md#roadmap).
  So is git, which runs a command a repository's own config names (`core.fsmonitor`, on `status`, `ls-files`, and `diff`).
  So the native checks' finer claims describe `gro run` and a dependency's own graph,
  and `gro check` is confined only as finely as the box ([box](box.md#what-a-commands-box-admits)).

#### Code to treat as hostile

Code that must be treated as hostile belongs in WASM or a separate process, not under a looser grant.

- WASM runs with V8's JIT on. So against an engine exploit what's designed to hold it is the box, not the engine.
- FFI is designed to load its library in a process of its own, as `gro eval` runs in one.

The terminal is a channel too, since confined output can carry escape sequences.
A run's console output to one is escaped, but for colors and styles,
while the stdout and stderr modules and a child that inherits the terminal still write to it raw ([box](box.md#the-terminal)).
The host prints no grant diff inside a run's output.

### What holds today, asset by asset

This is what the release holds for each asset above, on Linux with Landlock's sixth ABI and, for `gro run`, a snapshot build.

- **Under a command**, a cell says what its code reaches (Gro's own, and the project's config, genfiles, and listed tasks with the packages they import), and what its tools reach.
- **Under `gro run`**, a cell says what the script and its packages reach, then what the box leaves to a program the run starts.

The link check holds a package only to what it obtains by import.
A package handed a handle, or one that patches the shared prototypes while those stay mutable, holds what that reaches ([the policy file](#the-policy-file)).

| asset | `gro <command>`, boxed | `gro run`, boxed | rules |
| --- | --- | --- | --- |
| environment variables | svelte-kit, vitest, eslint, svelte-check, and tsc get the whole environment, the command's other programs the names their grant lists (git's `GIT_*` among them), and the project's config and genfiles what the command's grants hold | the project's modules read the names `--allow-env=` grants; a program gets the base set and what its `pass_env` names within the flags, and git, cargo, and rustup some of their own unasked | [box](box.md#what-a-commands-box-admits), [run](run.md#the-grant-flags) |
| `.env*` and other secrets in the project, `.git/config` among them | every process reads the project whole | the project's modules read the project whole with no flag, a package what its entry accepts or what it's handed, and every process in the box reads it whole; for an entry in no project, only what a flag names of its directory | [run](run.md#what-a-run-reaches), [box](box.md#what-a-commands-box-admits) |
| packages and checkouts linked into the project from outside | read whole, `.env*` included, once this machine trusts each (a linked worktree's main checkout's `node_modules` without asking) | the same (an entry in no project reads none) | [machine trust](box.md#machine-trust) |
| credentials under the home directory (`~/.ssh`, `~/.npmrc`, cargo's `credentials.toml`) | unreadable but what a flag names, and git's credential store where your git config names it as an include, `core.excludesFile`, or `core.attributesFile`, for a command that may start a program | the same, the credential store for a run granted `git` | [box](box.md#what-git-cargo-and-rustup-read) |
| tokens in git's and cargo's config files | git's global config read by a command that may start any program, cargo's config files by one granted `cargo` | git's read by a run granted `git`, cargo's by one granted `cargo` | [box](box.md#what-git-cargo-and-rustup-read) |
| the project's files, as code a later command runs | a check-mode command, `test`, `typecheck`, and `lint` write only their tools' tool directories (`format --check` none); a writing command, a task listed with one, or `--allow-write=.` every top-level entry but `.git`, `node_modules`, the dot-entries, symlinks, hard-linked files, and the policy file, and what any `--allow-write=` names, an entry the box leaves out included when the flag names it; a tool also what `--allow-run-write=` names for it | the project's modules write only where `--allow-write=` names, the box keeping a write on the root off the same entries; a program writes only where `--allow-run-write=` names | [checks](checks.md#what-a-command-reads-and-writes), [the time-shifted write](#the-time-shifted-write), [box](box.md#gro-run) |
| your other files | unreadable but what a flag names, the directories this machine trusts, the programs the run pins, and what git reads there, a linked worktree's main checkout's `.git` among it, for a command that may start a program, and what cargo and rustup read there for a command granted them; unwritable but what a write flag names and the run's temp directory | the same, git's reads only for a run granted `git`, cargo's and rustup's only for their programs | [box](box.md#what-a-commands-box-admits) |
| the network | the run's own loopback for a command that may start a program, where unprivileged user namespaces are allowed, and otherwise no internet socket at all; the project's config and genfiles also the hosts `--allow-net=` names, through a process outside the box | the same for a run that may start a program; the script reaches that loopback over HTTP by a child's `net`, and through a process outside the box the hosts `--allow-net=` names, at public addresses but where it names the address or `localhost` | [box](box.md#network), [net](host_modules.md#net-on-gro) |
| other processes | the command line and status of the run's other processes read through `/proc`, and of every process of the machine's where the run gets no process list of its own; the environment, memory, and working directory of a process outside one's own box, and a signal to one, refused | the same for a run that may start a program; the script reads `/proc` only as a flag names it, which shows the run's own processes and is refused where the run gets no list of its own, or, in a project whose root is `/`, whole, which shows the machine's where the run gets none | [box](box.md#proc) |
| the terminal | text and colors from any module, its other control characters escaped on a terminal and written as they are to a pipe or a log, CI's public ones included; raw output from Gro's own code, the project's config, genfiles, and listed tasks, a package's accepted `stdout` or `stderr`, and a child that inherits the terminal, which can't inject input or set it exclusive | the same, raw output being the project's modules', a package's accepted `stdout` or `stderr`, and a child's | [box](box.md#the-terminal) |

In either run's box, these stay open beside the table ([what the release leaves](#what-the-release-leaves)):

- A path's metadata stays readable everywhere, and an inotify watch tells the names of entries made, changed, and removed in any directory your user can reach.
- The mode, times, and attribute flags of a file your user owns stay changeable where the host refuses the run user namespaces, and elsewhere only what [the run's mounts](box.md#the-runs-mounts) leave open.
- A hard link made outside the run, in a tree the box reads, reads as the file it links.
- Inside any directory a run writes, a `.git`, a `node_modules`, or a nested project's `gro.policy.json` stays writable, which Landlock can't carve out.
- A file in `node_modules/$app` that later typechecks read can be planted by the project's config or a genfile, under `gen`, `sync`, or `--allow-write=.`.
  The project's Vite config can plant one wherever `svelte-kit` runs, a plain `check` included.
- A tool directory two tools write is each one's, so one plants there what the other runs.
- An engine exploit reaches what that run's box reads and writes, and its process's whole environment.

**`gro eval` reaches less than either.**
Its box reads its project and each package linked into it whole, `.env*` included and no machine trust asked, though only module files load.
It writes nothing, starts nothing, and opens no socket.
Its environment, cleared before any of its code runs, stays in its memory for an engine exploit ([eval](eval.md#the-box)).

**In no box only the runtime's own checks hold:**

- A `gro run` under `GRO_FALLBACK=all` where the box can't go up keeps them.
  So `--allow-write=.` writes `.git`, and `--allow-read=/proc` reads every environment of your user's, its own included.
- `gro run -A` grants everything to the project's modules and to packages, so no grant check refuses them.
  Refusals by rule, a handle's own scope, and the check that Gro's own library imports no granted host module still hold.
- A command on the Node gro, a fallback's included, is confined by nothing.

### The time-shifted write

What a command writes into the project is code the next unconfined command may run, like `gro dev`, an npm script, git's hooks, or the editor.
So a write grant on the project is as wide as that command's reach.

**A plain check writes no source, on either runtime.**

- A plain `gro check`, without `--install` or `--build`, runs `gen` and `format` with `--check`.
  It verifies the install and `package.json` without writing them, failing with the fix ([task](task.md#a-builtins-host-and-grants)).
- `gro gen --check` and `gro format --check` write none either.

**On Node that's what Gro's own code does, not a protection.**
The config, a genfile, or a test it runs can write anything your user can.

**On gro the box holds it.** The `check` marks are data the box takes its write roots from.
The [command's closure](glossary.md#commands-closure), read natively before any JS runs, drops the writes on the project of `check`'s `gen` and `format`.
It drops those of a `gen --check` or `format --check` run on its own too. So in the project:

- A boxed `check` writes only its tools' own [tool directories](glossary.md#tool-directory), like `.svelte-kit` and the ones tools write in `node_modules`.
- A boxed `gen --check` writes no more than that.
- A boxed `format --check` writes nothing.

A test or genfile any of them runs can't rewrite a source, a workflow, or `package.json`.

**A command that writes the project does reach the sources and `package.json`.**
A command granted a write on the project, like `gen`, `format`, or `sync`, writes each top-level entry but `.git`, `node_modules`, the other dot-entries, and the policy file.
Gro's own code under it writes its tools' tool directories too ([box](box.md#tool-directories)).
So the command reaches as far as the next unconfined command that runs what it wrote.

### What the first release is for

The first release of Gro on its runtime is for local and agent runs of the check commands
(`check`, `test`, `typecheck`, `lint`, `format`, `gen`, and `sync`) on a Linux workstation,
for people and agents running code they haven't vetted.

Every other command, like `dev`, `build`, and `clean`, keeps running on the Node gro, and so does `check --build`, which CI's workflows run,
and install runs outside any run (built).
So an asset one of those gives away isn't one the release protects.
The help of one of those commands runs in the box under the CLI's row alone (built), like `gro build --help`, `gro check --build --help`, or `gro sync --install --help`.

#### What's refused rather than run outside the box

Two things would otherwise put one of the check commands, or `gro run`, outside the box:

- **The project.** When its installed Gro is a different version from gro's, its Node gro would run in gro's place.
  The project's own files decide that fallback, so a project could leave the box by pinning another version.
- **The host.** There's no box to start in where the kernel's Landlock is missing, off, or below its sixth ABI (Linux 6.12), or a seccomp filter refuses its calls.
  So the Node gro would run there too, and `gro run` would run in no box.

gro refuses each of these by default, exit 2, before anything runs, naming `GRO_FALLBACK=all`.
It refuses `gro run` in no box on a build with no snapshot too (built).

Whether gro refuses is read from the process's environment alone, never the project's files.
So it's a [boundary](glossary.md#boundary) against a project pinning its way out, and keeps a person or a sandbox from running unconfined because of the kernel it landed on.
Only two things defeat it, each the user's choice:

- setting `GRO_FALLBACK=all`
- running the project's Gro another way: `node_modules/.bin/gro`, `./dist/src/gro.js` in Gro's own checkout, or a package script

A build with no snapshot, which is never released, also reads a variable its own tests set to run `gro run` in no box.

`GRO_FALLBACK=all` takes every fallback, running the Node gro, or `gro run` in no box, after a `note:` line saying why (built).
`GRO_FALLBACK=command` spells the default, and any other value is refused.

#### What still runs on the Node gro

Whatever `GRO_FALLBACK` says, a fallback the command line or the policy file decides runs the project's installed Gro from its `dist`, or in Gro's own checkout the checkout's own `dist`.
`dev` is one, and so is a project task the file doesn't list. The project controls that code, and it confines nothing.

- **The one exception** is a project whose files also decide a fallback, another installed version, which is refused as above.
  The host never decides one for it, since such a command falls back before the kernel is probed.
- **Which tasks the policy file lists is the project's to say.** So in a project that lists none, `gro task <path>` runs each task on the Node gro, unconfined, the `note:` line its only sign,
  where it isn't refused for another installed version or for having no Node gro.
- The `note:` line a fallback prints is a [review signal](glossary.md#review-signal), which the project's author controls.

#### What the release claims

What the release claims for a command of Gro's, on Linux with Landlock's sixth ABI:

- **Every command of Gro's that gro runs runs in a kernel [box](glossary.md#box)** (built).
  It covers Gro's code, the project's config and genfiles, a task the policy file lists, and the tools the command spawns, which inherit it.
  A bare `gro` and `gro -v`, which gro answers natively, run no JS and need none.
- **Each tool it spawns runs in a narrower box of its own** inside it (built), writing only its own directories and what `--allow-run-write=` names for it.
- **The project is read-only** but for the command's write roots, which never hold the policy file.
- **Nothing under the home directory is readable** but:
  - the project's own trees
  - the directories outside it this machine trusts for it ([box](box.md#machine-trust))
  - what git reads there, and what cargo and rustup read there when a flag grants them
  - the programs the run pins
  - the run's temp directory, where `TMPDIR` puts it there
  - what a grant flag names
- **The network is a private one with only loopback**, or, where unprivileged user namespaces are restricted, the host's with every internet socket refused.
  The hosts `--allow-net=` names are reached by Gro's code and the project's alone, through a process outside the box ([box](box.md#network)).
- **The run's mounts** also hold the mode, times, and attribute flags of the files it doesn't write, where user namespaces are allowed ([box](box.md#the-runs-mounts)).

Inside the box the per-builtin grants are guardrails.
[box](box.md#what-a-commands-box-admits) has the box's exact rules, and [a box for each tool](box.md#a-box-for-each-tool) each tool's.

`gro run` makes the same claim for a script, on Linux with Landlock's sixth ABI and a snapshot build:
every `gro run` but `-A` runs in the run's kernel box (built).

- It reads the entry's project root (for an entry in no project, none of its directory but what a flag names, its import graph read before the box goes up),
  the directories its flags name, and the system's.
- Under the home directory it reads nothing else but:
  - the packages linked into the root from outside and a `node_modules` the root links to in another checkout, each once this machine trusts it for the project
    (a linked worktree's own main checkout's `node_modules` needs none) ([box](box.md#machine-trust))
  - the programs it pins, and, when it grants git, cargo, or a program of rustup's, what each reads there
  - its private directory, where `TMPDIR` puts it there
- It writes only what `--allow-write=` and `--allow-run-write=` name and its private directory.
- Its box reaches no network but its own loopback when it may start a program, as a command's does, and otherwise opens no internet socket at all.
  The script reaches the hosts `--allow-net=` names through a process outside that box, and the programs it starts don't ([box](box.md#network)).
- Each program it grants runs in a narrower box of its own (built), writing only its own temporary directory and what `--allow-run-write=` names for it.

Inside the box the run's native checks are boundaries against the run's own code. `gro run` on the Node gro confines nothing.
[box](box.md#gro-run) has its rules.

The box is a boundary, the kernel's, against the project's code and tests, the tools and their children, and an engine exploit.
The `note:` lines and refusals it prints are review signals, which the run's code can imitate.

#### What the release leaves

Most of these have their rule in [box](box.md).

What any code in the box can see or change:

- **Modes, times, and attribute flags:** where the host refuses the run user namespaces, a process in the box can still change the mode, times, and attribute flags of a file your user owns.
  - It changes a file's mode and times even where the box can't read it, and its attribute flags where it can open it.
  - Such a change can make a secret readable to a group or a disabled hook executable.
    Each harm needs another account on the machine, or a later unboxed step that an unboxed `dev` or install already gives away.
  - Where the host allows the namespaces, only what [the run's mounts](box.md#the-runs-mounts) leave open stays changeable.
  - Changes of ownership and extended attributes are refused either way.
- **Metadata:** a path's metadata, whether it exists, its size and times, and a link's target, stays readable everywhere, the home directory included,
  and an inotify watch tells the names of entries made, changed, and removed in any directory your user can reach.
- **Secrets in the project:** `.env*` files in the project stay readable to every process in the box, and so does any other secret kept in the tree, since `dev` and `build` read them unconfined anyway.
  - The read-deny overlay is designed, not part of the release.
    As a check of the runtime's own `fs` it would refuse them to Gro's own code and the project's beside it, never to a tool, which opens a file itself.
  - A run granted a host can send it those files, no other flag needed: `--allow-net=` trusts each host it names with whatever the run reads ([run](run.md#the-grant-flags)).
- **Linked packages:** a package linked into the project from outside, or another checkout's `node_modules` it links, is readable whole, its `.env*` and `.git` included, once this machine trusts it ([machine trust](box.md#machine-trust)).
  - A linked worktree's own main checkout's `node_modules` needs no trust.
  - Git keeps symlinks, so a cloned repo can commit a link to any package on your disk.
  - The check is a [boundary](glossary.md#boundary), but gro can't tell an agent from a person.
    To stop an agent accepting one, deny it the command, a guardrail, since a command run outside the box can write the store.
- **Other processes:** `/proc` stays readable, so a program sees the command line and status of the run and its other programs.
  Where the machine refuses the run a [process list of its own](box.md#the-runs-process-list), it sees those of every process your user can see,
  with the machine's network interfaces, addresses, and open connections.
- **The environment:** svelte-kit, vitest, eslint, svelte-check, and tsc see the run's whole environment, as on Node.
    Git under `check` gets only the [base set](spawn.md#a-childs-environment) and the variables its grant names.
- **Tokens in config files:** git's global config stays readable to every tool, with any credential or token kept in it, and so do cargo's config files in a run a flag grants cargo.
- **Hard links:** a hard link made outside the run reads as the file it links, under whatever name it has, and, in a directory the run writes, is written.

What a write can lead to:

- **A write root is code the next unconfined command may run**, as above, and what one tool writes in a directory it shares, another reads.
  Also, under a write command a `.git`, a `node_modules`, or a nested project's `gro.policy.json` in an included directory stays writable, which Landlock can't carve out.
- **A write flag is honored for an entry the box leaves out**, so `--allow-write=.git` lets Gro's own code write `.git`, and `--allow-run-write=git:.git` lets git.
- **A planted file in `node_modules/$app`** survives every sync and hides type errors from later typechecks, with no diff where git ignores `node_modules`. It can be planted by:
  - the project's config or a genfile, under `gen`, `sync`, or any command given `--allow-write=.` that may start `svelte-kit`
  - the project's Vite config, wherever `svelte-kit` runs
- **A directory a flag names for a tool** is written by everything that tool runs.
  Within one `check`, a test given a directory under `src/` can write a genfile that the same run's `gen --check` loads in Gro's own code, which holds every tool of the command with its writes.

What loads or runs past the box:

- **An entry in no project** loads any JS or TypeScript module its imports name by a string literal.
  So one directly in the home directory loads any such module under it, another checkout's among them.
  Gro's parser reads the graph, so a module that parser reads differently from V8 fails to load, never loads more.
- **`gro run` in no box**, with `-A` or under `GRO_FALLBACK=all` where the box can't go up, is held by the runtime's own checks alone, and the programs it starts by nothing.
  `-A` also grants the project's code and packages everything.
  A command that falls back to the Node gro is confined by nothing.

### Outside the model

- **A process outside the run that can already rename or replace** anything in the project, its root included, or what a grant flag names. Nothing more is claimed against it than this:
  - A flag's directory is held to the real path, identity, and nesting it had as the run started. The project's root is held to none of these ([fs](fs.md#on-gro)).
  - The box's rules are held to the files its top-level entries were as the run started.
    So a top-level file the run may write, renamed onto the policy file's name, is written ([box](box.md#writes-on-the-project)).
- **Another local user**, like one who plants a module beside an entry in a world-writable directory, which loads as on Node and Deno.
  No import resolves through a `package.json` or a `node_modules` there ([resolver](resolver.md#departures-from-node)).
- **A second run** cooperating with the first.
- **Install time**, since `npm install` and its scripts run outside any run.
- **What runs unconfined by choice:**
  - `-A`
  - the Node gro run on its own (`node_modules/.bin/gro`, `./dist/src/gro.js` in Gro's own checkout, or a package script)
  - the named unconfined phases, Gro's `publish`, `deploy`, `commit`, and `changeset`, where `publish` and `deploy` run their build unconfined too
- **Availability**, since a confined run can spend CPU, memory, and descriptors, and fill its writable roots.
  `gro eval` caps its own, and a run in the run's box caps none ([box](box.md#resource-limits)).
- **macOS and Windows.** Linux is the design target, and the box and every claim resting on it are Linux's.
  On those anything past the runtime's own checks is outside the model, until each gets a sandbox design of its own, never a translation of Linux's.

## Imports or globals

Authority could reach code two ways, and Gro has only the first. The table is why.

|                    | a host module import (`net.fetch`, fs, spawn)            | an authority global (`fetch`, `WebSocket`), as Node, Deno, and Bun have |
| ------------------ | -------------------------------------------------------- | ------------------------------------------------- |
| granted            | inferred from the import, accepted in review             | declared by hand, since any expression can name a global |
| reaches            | the modules it's imported into and handed to             | every module in the invocation                    |
| the diff shows     | which package newly reaches it                           | that the invocation needs it, not which code uses it |
| narrowed           | on the value (fewer hosts, a subdirectory), passed down  | to the accepted hosts, the same for every module  |
| when denied        | the import fails at link time                            | it's absent; a scan for free references would be evadable |
| portable           | the Node twin in Gro's npm package until binary-only     | anywhere the web API exists                       |
| existing packages  | the ones written to take it                              | the ones that call the global today               |
| in the code        | passed down the call graph                               | reachable from anywhere                           |

With no authority global, every reach starts at an import edge.
So inference proposes the whole grant set, the loader enforces it at every link, and the policy diff attributes every newly imported authority to a package.
Both columns describe code that doesn't patch shared prototypes.
Against a dependency that does, the [threat model](#threat-model) says where the bound is.

### The network as an import

The host's net module exports a `net` handle, bound to the granted hosts.
It's narrowed and passed down like any other capability, so authority is visible at every use site.
It has `net.fetch`, with `net.WebSocket` and `net.EventSource` to come when a consumer brings them.

- **There's no global `fetch` to fall back to.** A free `fetch` is a `ReferenceError`, which, uncaught, ends the run's report with a hint naming the import (built, [run](run.md#a-hint-for-another-runtimes-global)).
- **Its hosts** are named by `--allow-net=`. As designed, the grant is inferred from the graph like a filesystem one, and its hosts are declared.
- **Pure globals** (`URL`, `TextEncoder`, streams, `console`) are always there.

**The scoped checks inside a grant** are the host's, at the call: a variable outside a handle's names, a path outside a root, a host not accepted.

**A `try/catch` can't hide these refusals.** Each fails a `gro run` even when caught, and is listed after it ([run](run.md#a-refusal-fails-the-run)):

- An `import()` refused by rule, an ungranted host module's and a Node built-in's among them.
- A host function's `not_granted`, built for `env`, `fs`, `spawn`, and what the code itself asks of `net`.

A path that leaves an `fs` handle's own directory is `outside_root` instead, which doesn't fail the run.
The other scoped checks are designed to fail it as their modules land.

### Where the import happens

Import a host module at the [composition root](glossary.md#composition-root), the task or entry module where authority enters.
Library code takes capabilities as parameters. Hand it the narrowest handle, like a directory handle or `net.narrow({hosts})`.
[host modules](host_modules.md#where-to-import-them) has the how-to.

- `net.fetch` is bound, so you can hand it to any library that accepts an injected `fetch`, and `const {fetch} = net` gives the bare name in one module.
  `net.WebSocket` and `net.EventSource`, once a consumer brings them, hand the same way.
- A single-file script is its own root and imports directly.

The cost is that the policy sees [reach](glossary.md#reach-need-and-use) only at the roots:

- What a library needs shows in its parameter types.
- What it used shows, as designed, in the [access manifest](glossary.md#access-manifest).
- What the root hands to whom is in the root's code, not the policy file.
  Nothing mechanical checks that hand, so a root passing a whole handle where a narrowed one would do raises no diff.

What it buys is a bound per callee rather than per origin, like one subdirectory or one of the accepted hosts.
It binds only code whose origin isn't granted the host module itself:

- A dependency holds what it's handed.
- A project module can import whatever the project is granted. So for first-party code a narrowed handle is a [guardrail](glossary.md#guardrail) against mistakes, not a limit.

A grant limits what code can obtain, never what it's given.
So even enforced per package it bounds the importer, not the code the importer hands to.

### What it costs existing packages

A package that reaches the network only through the global `fetch`, and can't take an injected one, doesn't run on Gro, and there's no compat layer for it.
The fix is a package that accepts `fetch` as a parameter, or a fork that does.
Code that must also run in browsers takes `fetch` as a parameter the same way.
Security sits above web-standards conformance in Gro's priorities, and this is where the order shows.

### Clock, randomness, and the observations

Clock and randomness stay globals for a different reason.
`Date.now()` and `Math.random()` are everywhere and can't be removed, and determinism is a property of the whole run.
So they're set per run kind rather than granted.

The working directory, the process's id, and the runtime's version are on that axis too, though they're imports: `cwd`, `pid`, and `runtime_version` ([the process modules](process_modules.md)).
None reaches anything, so none takes a grant, and a package's module imports them as the project's does (built on gro, [host modules](host_modules.md#the-modules)).
An import of one is a fact of the graph a run kind can act on (designed).

## Case by case

### The policy file's rules

#### Its packages widen no run

A package holds only what's both accepted and granted to the run, checked as its import links.
So what `packages` accepts changes nothing else: not what the project's modules hold, not the box, not a program, and not which Gro a command runs on.

`tasks` decides two of those for one command, `gro task <path>` of a task it lists ([its tasks](#its-tasks)):

- that gro runs it rather than the Node gro
- that its run holds the grants of the builtins its entry lists

What writes the file is [above](#the-policy-file).
A genfile under `gro gen` or a listed task, boxed, can't change what the next run accepts or lists.

#### An entry is one package

An entry names the package at that name in the project root's own `node_modules`, by its real directory as the run starts.
What the directory's `package.json` names it decides nothing.

- **A copy of the same name in another package's `node_modules`** is another package, refused saying so.
  So a transitive dependency installed only beneath another package can't be accepted.
- **One reached by a second name**, through a link, is the same package.
- **One installed after the run started** is accepted from the next run.
- **An entry accepts the package's directory, not its contents.** A module written there before it's first imported, by code that can write it, holds what the package is accepted.
- **An entry whose package isn't installed**, or that nothing imports, refuses nothing.

A key is a package's whole name in npm's ASCII form: letters, digits, `.`, `_`, `~`, and `-`, uppercase included.
Each part, the scope's and the name's, starts with a letter or a digit.

- No key holds a subpath, or a non-ASCII character that reads as another.
- No key is `@fuzdev/gro`, whose library holds no grant.
- A copy installed under a name outside that form is one no entry can name, which the link check, `gro check`'s diff, and `gro policy` say.

#### A package's `fs` is its own

A package accepted `fs` imports a namespace of its own.
Each handle it makes acts as the package wherever it goes, whoever calls it, while a project handle handed to it acts as the project's.

- **What it reaches.** Its `fs.open_dir` and `fs.real_path` reach only the directories its entry names, where the run reaches them, at what both allow.
  A write accepted where the run only reads writes nothing.
  The run's `--allow-read=` and `--allow-write=` directories outside the entry's it never reaches.
- **How a directory is spelled.** It's `.` or names joined by `/`, relative to the project's root, with no empty name, control character, `.`, `..`, `\`, glob character, or leading `~`.
  Every `write` is at or beneath a `read` of the same entry, so no rename moves what the package can't read into what it can.
- **How a directory is matched.** It's matched by its real path, so one a symlink stands at reaches nothing. One missing as the run starts is reached once it's made.
  Each walk starts at the accepted directory, opened with no symlink on the way.
  So a link the package plants there leading out tells it nothing of what it names, there or not.
- **`temp`** makes temporary directories where the run grants them too (`--allow-temp`), each in the package's reach and the project's.
- **Its `fs.project`** is the project's root at what both allow there, nothing unless the entry names `.`.
- **`dir()` only narrows.** On a handle above every accepted directory it reaches none outside them, and inside one it keeps the handle's scope.
  So `fs.open_dir` is how the package reaches one.
- **A refused call** names the package. Its hint names the entry's JSON path, never a directory, beside the run's flag where the run lacks the grant too ([run](run.md#a-refusal-fails-the-run)).

Take care with what an entry may write:

- Accepting a write to a directory the run loads modules from hands the package what the code there holds.
- Accepting one to a directory whose code any later command runs hands it that command's reach ([the time-shifted write](#the-time-shifted-write)).

#### A package's `net` is its own

A package accepted `net` imports a namespace of its own, as for `fs`.
Its handle, each one narrowed from it, and each one's `fetch` act as the package wherever they go.

**What it reaches** is the hosts that both its entry and the run's `--allow-net=` hold, by host and port.

- An entry of `api.example.com` in a run granted `'*'`, or the other way round, reaches that one host.
- An entry whose hosts the run is granted none of links, with every fetch refused.
- With no `--allow-net=` the package's import of `net` fails, as the project's does.
- `*` accepts every host at a public address, never all the run is granted.
  `localhost`, or an address that isn't public, is reached only where the entry and the flag both name it.
- A redirect is held to the same hosts.
- A child's [`net`](spawn.md#a-childs-net) handed to a package stays the project's.

**How a host is written.** It's an exact name, an address, `*.example.com` for every name under one, or `*`, each but `*` with or without a port, read by the flag's rules ([run](run.md#the-grant-flags)).
The file takes two rules the flag doesn't, since the flag is typed by whoever runs it:

- **It's written only as gro reads it**, the spelling `gro policy` prints.
  `а.test` with a Cyrillic `а` is refused, naming `xn--80a.test`, and so are `%61.test`, `A.test`, `a.test.`, `127.1`, and `a.test:0443`.
- **A name holds only** `a` to `z`, `0` to `9`, `.`, `-`, and `_`, where the flag takes more, like `a;b.test`.
  So `"a.test,b.test"`, which is one host, is refused, and no host reads as two or hides another script.

These make the list a [review signal](glossary.md#review-signal) that says what it accepts, as the rule for a package's name does.
One host can still look like another in those letters, as `examp1e.com` does.

**A refused call** names the package, and its hint `packages["<name>"].net.hosts`, never the host, beside the run's flag where the run lacks it too.

#### When it's read, and what's refused

It's read once, before the box goes up and any JS runs:

- by `gro run` of an entry in a project, one inside `node_modules` included
- by every command of Gro's that runs on gro, the listing and a command's `--help` included
- by `gro task <path>`, to decide where it runs, in the pre-pass

`gro run -A`, `gro eval`, an entry in no project, and the Node gro, whether run directly or as a fallback, read none.

A file that's there is a policy, or the run is refused, exit 2, before anything runs, naming the file and the JSON path of the fault, for any of:

- **The file itself:** a symlink, anything but a regular file, one with another name (a hard link) or a link count that reads 0, one over 1 MiB, or one in a world-writable directory.
- **Its JSON:** JSON that isn't valid (a byte order mark before it included), a key given twice, or a key or a value it doesn't take, a task key or `invokes` among them.
- **Something that accepts nothing:** a file, a package's entry, an `fs`, a `net`, or an `invokes`.
- **A package:** an entry whose package is the project or a directory holding it, or two that name one package.
- **An `fs` directory** named twice, or written where none of its entry's is read.
- **A `net` host:**
  - One given twice, or one the flag refuses. The fault names it by its place in the list and never shows it, since it can hold a URL's credentials.
  - One whose name holds a character outside `a` to `z`, `0` to `9`, `.`, `-`, and `_`.
  - Once every one is a plain host, one not written as gro reads it, the fault showing how it's read. Written one way, a host given twice is the same text twice.

A command reading the file is refused whatever the file lists.
So a malformed file refuses `gro task <path>` of an unlisted task too, which the Node gro would otherwise run.

**A world-writable directory holds no policy.**

- An entry whose directory's search for a project stops at one is in no project, so its `gro run` reads no file there.
- If a policy file is there, these are refused, exit 2: a command of Gro's that gro runs in one, `gro task <path>` there, and `gro run` of an entry in its `node_modules`.

### Its tasks

`tasks` lists the project tasks `gro task <path>` runs on gro, each with the builtins it may invoke:

```json
{
	"tasks": {
		"src/routes/post.task.ts": {"invokes": {"gen": {}}},
		"src/routes/report.task.ts": {}
	}
}
```

- **A key is a task's path**, relative to the project's root: names joined by `/`, ending in `.task.ts` or `.task.js`,
  with no empty name, control character, `.`, `..`, `\`, glob character, or leading `~`.
    No name in it is `node_modules`, since a package's task runs on the Node gro.

  The command's path is read as the Node gro reads it, by its text against the working directory.
  So `./src/routes/post.task.ts` and its absolute path run the listed task too.
  One that leads out of the project, or through a symlink to a listed file by another name, matches no key and runs on the Node gro.
- **`invokes` names the builtins the task may invoke**, each a key whose value is `{}`: `format`, `gen`, `lint`, `test`, and `typecheck`,
  which invoke no other builtin and run on gro. An entry of `{}` invokes none.
- **Its run holds those builtins' grants.** Its grants are the CLI's own row joined with each listed builtin's, writes included,
  as `gro <builtin>` gets them ([task](task.md#a-builtins-host-and-grants)), and the grant flags.
  - The task shares the realm with them, so it holds that whole set, as a genfile holds `gen`'s.
  - With none listed the project is read-only to the run. A task that writes then needs `--allow-write=`, and writes through a handle `fs.open_dir` makes on that directory ([run](run.md#the-grant-flags)).
  - `-A` is refused, as for every command gro runs in its box.
- **A task it doesn't list runs on the Node gro**, after a `note:` line saying so.
  The exception is a project that installed another version of Gro, which gro refuses unless `GRO_FALLBACK=all`.
  The fallback is decided before the kernel is probed, so a kernel below the box's floor doesn't refuse it.
- **A listed task falls back as every command does**, for another installed version of Gro or a kernel below the box's floor, which gro refuses unless `GRO_FALLBACK=all`.
- **Invoking a builtin the entry doesn't list fails** with a `TaskError` naming the entry, before the builtin runs.
  That holds for the listed task and for every project task it invokes by path. It fails the run even when the task catches it, unless the task then calls `exit`.
- **Asking for what only the Node gro has fails the run**, the Svelte config or the module graph, even when the task catches the refusal, unless it then calls `exit`.
- **A refusal whose fix is the Node gro names the task's entry to drop** instead of a command, since `gro task` then runs the task on the Node gro.
  Such a refusal is of an import, like a Node built-in or a host module not on gro yet, or of the Svelte config or the module graph.
  In a project with no Node gro, whose fallback is refused, it reads as any run's fix does.
- **A task written for Node can still run less on gro without failing.**
  Code that tests `typeof process` or `typeof fetch` takes its other branch, which Gro doesn't guard, so list a task once it runs green on gro.

What kind of protection each part is:

- **The grants are a [boundary](glossary.md#boundary).** They're read natively from the task's entry and the grants table before any of its code runs.
  The bound is their union, which the entry and the command line chose.
  Only what falls outside the listed builtins' grants is refused natively, at its first op:
  with `gen` listed, an invoke of `format` runs whole, while one of `test` fails when it starts `vitest`.
- **The refusal of an invoke the entry doesn't list is a [guardrail](glossary.md#guardrail).**
  It runs in the shared realm, and a task defeats it in a few lines, by calling `invoke_task` with deps of its own.
- **Failing the run after a task caught that refusal**, or one of the Svelte config or the module graph, is a guardrail too.
  - A task defeats it in a few lines, by setting the exit code from a timer that outlasts the run.
  - A call of `exit` skips both failures. A task that catches either refusal and calls `exit(0)` ends the run with 0 and no line saying why.
- **The entry is a [review signal](glossary.md#review-signal)**, like the rest of the file.

Listing `gen` or `format` hands the task their write on the project.
So it can rewrite `package.json` and the sources a later command runs, never this file ([the time-shifted write](#the-time-shifted-write)).

### Listing it

`gro policy`, run in a project's root, reports on the policy file and takes no flags or arguments. It prints, in order:

1. A diff of the file against what gro runs from the project.
2. Each directory outside the project its boxed runs read whole, how the project links it, and whether this machine trusts it ([box](box.md#machine-trust)), or nothing where there's none.
   Where the box refuses the project's `node_modules` link, it says so and lists on.
3. A listing of the file against the host modules its installed packages' files import.

It runs no JS, starts no runtime, and writes nothing, so it runs in no box. The Node gro has no such command.

It's a [review signal](glossary.md#review-signal) and enforces nothing. The link check refuses what an import isn't granted.
It prints no entry or command to paste: what to accept is the reader's.

Its exit codes:

- `0` whatever it finds
- `1` when the project's own `node_modules` can't be listed. A directory beneath it that can't be is counted.
- `2` for no project at the working directory, or a policy file a run refuses (with the run's text)

#### What the diff walks

What gro runs from the project is:

- Gro's own `binary_main`, first, which every command runs.
- `gro.config.ts`.
- Each genfile under `src`: a module whose file name holds `.gen.`, in no directory named `node_modules`, `build`, or `dist`, or starting with `.`.
  The default `search_filters` exclude those. A config's own filters aren't read.
- Each task the file lists.

Each one's graph is walked as a command resolves it: imported at the project's origin, its packages matching the `development` condition unless `NODE_ENV` is `production`.

A specifier of Gro's package resolves to the binary's copy of Gro's library.
Those modules are walked too, so the packages they reach, Gro's peers among them, count as their own.
They hold no grant. Of what Gro's own modules refuse, the diff keeps one thing, because it fails every command and is the project's to fix:
a package they name that gro refuses on a path of static imports.

- That's a peer not installed or out of Gro's range, once per peer whatever the subpaths, one linked back to the project, or one that doesn't resolve as a package.
- What else they refuse is Gro's, like a peer Gro doesn't declare, and so is what they refuse only if an `import()` of theirs runs.

It follows what a run loads: `import {type X}` loads its module, and `import type` doesn't.
`export *` and an `import()` of a string literal do, even one in code that never runs.
It walks the static imports first, breadth first, and then each `import()`, so a module that static imports reach is shown by a chain of static imports.

For each origin, the project and each package by its real directory, it keeps the kinds of grant the host modules its modules import need.

- Each kind has a chain of imports that reached it from the first entry that did, the first made of static imports alone where one reached it.
  So an `import()` an earlier entry's walk met doesn't hide a static reach.
- Every `import()` on a chain is marked. A module one imports shows `import() ` before its path.
  An import that is one, of a host module or of what's refused, shows ` by import()` after it.
- The project's own modules hold every kind under a command, scoped at each call, so what they reach is told, never diffed.

#### What the diff prints

With no file, a line says so first, and the diff reads it as one that accepts no package and lists no task.

It prints:

- **What needs acceptance**, which an entry of the file could accept: a kind a package can be accepted, of a copy an entry can name. It's by package and kind of grant, with each kind's chain.
- **What needs what the file can't accept**, apart: `env`, `spawn`, and a host module not on gro yet, saying they can't be accepted for a package yet.
  Anything a copy no entry can name needs is here too, saying why.
- **What's accepted and needed by nothing gro runs**, a package not installed, and a listed task with no file there, included.
- **Each entry that fails on gro**, with what refuses it, each reached by static imports alone, with a short reason and no fix:
  a Node built-in, a host module not on gro yet that the project imports, or an import that doesn't resolve or load on gro.
  - Each specifier is quoted as JSON quotes it, so a module's own specifier can't end its quotes or start a line.
  - At most 20 fatal and 20 if-run refusals print per entry, with a count of the rest.

Beneath each such entry:

- A peer of Gro's that isn't installed or is out of Gro's range is one row, whatever the subpaths Gro imports.
  One installed but refused another way (linked back to the project, or with no `"exports"`) is a row per specifier.
- The modules on the way to what else is refused print as a tree in the order the walk reached them, each once and indented beneath the module importing it, with its refusals beneath it.
  A module's Node built-ins share one row, its host modules not on gro yet another, and any other refusal is a row of its own.
- Past eight hops a module isn't indented further but shows its depth in brackets. So a deep chain prints a line per module, none wider than the last.

When none of those holds and gro runs a module of the project's own, one line says the file matches what gro runs.

Then it prints what gro refuses only if an `import()` on the way runs, and the entries that reach an `import()` of a computed name, by whose module it's in.

#### What the listing reads and prints

The listing is of every installed package, whether gro runs it or not.

It reads:

- every package in the project's `node_modules`, skipping Gro's own package
- a linked one at its real directory, unless that is or holds the project or its `node_modules`
- each copy nested in another package's `node_modules`, as its own

A top-level entry whose name starts with `.` is no package.
In such a directory, or where such a link leads, the `node_modules` in each directory is read, as a package manager's store keeps them (pnpm's `.pnpm`, Deno's `.deno`).
Each package there is read once, wherever the links to it are.

No other link is followed, and one is counted unless it leads into a package it read.
A store's link to a file, as `.bin` holds, isn't one of its entries.

It parses as a module each file a run would load as JS or TypeScript by its name: `.js`, `.mjs`, `.ts`, and `.mts`, except declaration files and Svelte modules.
It never parses a `.json`, which imports nothing. It counts the imports a run would load, as the diff does.

It prints, by package and kind of grant:

- what's accepted and named
- what's accepted and named by no file read (or not installed)
- what's named and not accepted
- what's named by a copy no entry can accept

An accepted `fs` prints with its directories and an accepted `net` with its hosts, like `some_client: fs (reads src, static; writes static/generated; temp), net (api.example.com, *.example.org)`.
A directory is quoted as JSON quotes it where its name holds a space, a `,`, `;`, `(`, `)`, or `"`, or anything but ASCII, so none reads as two.

Then it prints the packages with an `import()` of a computed name, and what it didn't read.

#### What gets past it

It reports what files name by import, not what runs or what a package reaches.
It reports a computed `import()` as unknown, not resolved, and counts an `import()` in code that never runs as reached.

These all get past it:

- a host module or a handle a module is handed, by a call or another package's re-export
- what a patched intrinsic reaches
- an import's attributes. A JSON module imported without `with {type: 'json'}` fails its load in a run, not here.
- a task the file doesn't list, and a `gro run` script, since the diff walks none
- a file it didn't read: behind a link it counts, in a directory it can't list, over 16 MiB, or one that doesn't parse as a module
- a file changed after it ran

### In `gro check`

`gro check` on gro diffs the file the same way before anything else of it runs.
It does so on its own thread in the run's box before the engine starts.
So no JS has run, not the config's, and the strip reads the project's and its packages' files where every other read of them is boxed.

It prints the file's sections of the diff to stderr: what needs acceptance, what needs what the file can't accept, and what's accepted and needed by nothing gro runs.

- **It fails, exit 1**, when a package needs what an entry of the file could accept, with no file as with one, ending on a line that says so and names `gro policy`.
  A need reached only by an `import()` fails it as a static one does, since a later run can take that `import()`.
- **It goes on**, ending on a `note:` that says so, for what needs what no edit to the file accepts, and for what the file accepts that nothing needs.
  - `env` and `spawn` already fail a run that imports them statically, at link.
  - An acceptance needed by nothing gro runs is the reader's to prune, once no `gro run` script needs it, since the diff walks none.
- **It prints nothing** when the file matches.
  It also prints nothing of the listing, of the `import()`s of a computed name, or of the entries that fail on gro, which the commands that run them report themselves.

`--no-policy_diff` skips it, given directly or in a forwarded `-- gro check` section, and `check` says so in one line where the project has a file.
The Node gro's `check` diffs nothing, and says that in one line where the project has a file.

The step is a [review signal](glossary.md#review-signal), as `gro policy` is: it enforces nothing, and what gets past `gro policy` gets past it.

### What the shared realm leaves in reach

#### Builtin modules and lazily loaded web scripts

**A builtin module's own code** passes through no global or shared prototype a module can patch.
It runs when a run first imports the module, which can be after such a patch.
So it takes every intrinsic it uses from references the runtime took before any user code ran, using none whose work reads a prototype such a patch can reach ([host modules](host_modules.md#native-requirements)).

**A web script that loads lazily**, at its global's first use or the first call that needs it, isn't held so when that load comes after such a patch.
As it loads, it reads the descriptor of each accessor its classes define under a string key through `Object.prototype`.
So a getter planted there sees each such descriptor and its accessor, and can turn the accessor into a writable data property with no value.
One planted there as `get`, read or not, makes each of those classes' other data members enumerable.

Each of those accessors is configurable, and on a prototype any code can reach once the script has loaded.
So the patch gains nothing its own module couldn't do to them, and a later use, which loads nothing, reads nothing.

#### The web classes' objects

The web classes keep their internal state on symbol-keyed properties, which any holder can list and write,
so code holding one of their objects can change it as only its class should:

- it can abort an `AbortSignal` it was handed without the `AbortController` that made it
- it can make an `Event`'s `isTrusted` true
- it can reach a `ReadableStream`'s controller through `Symbol.for('nodejs.webstreams.kState')` to enqueue into the stream, close it, or error it,
  and error a stream through its own `Symbol.for('nodejs.webstream.controllerErrorFunction')`

The brand webidl checks an object for is one of those keys, readable on any object that carries it,
so a plain object carrying it on a class's prototype passes that class's brand checks.
A member that checks its receiver another way, as `crypto.subtle` does, or that reads state the object lacks, still fails.

`Headers`, `Request`, `Response`, and `FormData` are gro's own.
Their state is in private fields, which no holder can list or write, and they carry no brand.
Their own scripts read no descriptor through `Object.prototype` as they load.
But the stream a `Request`'s or a `Response`'s `body` gives, and a `Request`'s `signal`, are web classes like the others, so whoever holds the object can change those as above.

#### The console

The console prints a `Proxy` as its target, and runs a value's inspection method (`Symbol.for('Deno.privateCustomInspect')` or `Symbol.for('Deno.customInspect')`)
and its class's `Symbol.toStringTag` getter with the target as `this`, past a membrane's traps, in every kind of run.
So code whose object is logged behind a membrane reaches what the membrane hides of it.

The method gets the objects that enclose a value in what's printed as an opaque token.
The token stands for them only while the method runs, and only to the console.

The [authority map](#the-authority-map) classes each of these keys that's a member, as a `slot` or a `hook`.
`Symbol.for('Deno.customInspect')` is a key the console reads and no object has.

### The authority map

`src/authority_map.json` classes every member a program can reach by naming it in each kind of run: `gro run`, `gro eval` jitless and with `--jit`, and a command's realm.
It starts from the global object and from the objects only a call reaches, like `crypto.subtle` or an instance of each web class.

A member is one of:

- an ECMAScript intrinsic (`ecma`)
- a [pure global](glossary.md#pure-globals)'s (`pure`)
- one that observes the clock, randomness, a timer, the machine's time zone or locale, or the garbage collector (`observes:<axis>`)
- one that writes stdout or stderr (`output:<stream>`)
- a web class's internal state (`slot`)
- a member the host's code reads or calls on any value (`hook:<reader>`)
- a global a library Gro loads adds (`library`)
- an [authority global](glossary.md#authority-globals), by the test it meets (`authority:<test>`), which every kind lacks

For each kind the map records a member it lacks, and for eval one it refuses, fixes, or makes inert ([eval](eval.md#determinism)).

The escape suite walks each kind and fails on:

- a member the map doesn't class, or one that isn't where the map says
- an authority global present
- a member that observes what eval denies, present in eval as itself
- a web class among the globals the walk makes no instance of

It also calls each member the map says eval refuses, to see it refused.

The map is a [review signal](glossary.md#review-signal): it pins what a program can name, not what a member does. These go unseen:

- a member reached only by a call the walk doesn't make
- a key the host reads off a value that's a member nowhere, like `Symbol.for('Deno.customInspect')`
- a global a library adds only when a command uses it, like fuz_schema's registry of memoized unions.
  The command kind samples one realm, a listed task's, after Gro's library has loaded.

## Designed

What's designed is marked where the model states it. [status](status.md) has what's built and what isn't across the runtime's docs.

### Open questions

Security is the north star, and it isn't finished.
The design doesn't have every answer, and these are the ones it knows it's missing.
The kernel layer's own are in [box](box.md#open).

- **Holding a package to its own scope.** A scoped grant accepted for one package (its hosts, its roots) bounds that package only where its import yields a handle bound to that scope.
  That takes an instance of the host module per origin, where one shared instance would hold the run's union.

  It's built for `fs` and `net` ([the policy file's rules](#the-policy-files-rules)), a guardrail until the intrinsics are frozen.
  `env` and `spawn` wait, and how a host call is attributed more finely than its entry is open.
- **Keeping an agent out of the policy file.** Review, harness rules, and a push gate cover the normal case.
  A signed acceptance that needs a person's presence is designed, built only if the measured widening rate makes its friction worth it.
- **Replay needs deterministic scheduling.** `gro eval` only loads modules, which ESM orders.
  A hermetic run that awaits reads, like a gen file, has them complete on the event loop in no fixed order, so it can resolve promises differently between runs.
  The host has to order completions for "replays exactly" to hold by construction, and the cost is unmeasured.
- **Interposition within one realm.** Grants are attributed per package, since all authority enters by import, but one realm has one set of shared prototypes.
  So a same-realm dependency can patch an intrinsic to intercept a holder's calls and the capabilities passing through them.

  A V8 context per package or trust tier, with frozen intrinsics, would close that, the shape [LavaMoat](https://github.com/LavaMoat/LavaMoat) builds on SES compartments.
  It would cost realm identity (`instanceof` across contexts), memory, and packages that break under it.
  So separate realms are worth exploring as an opt-in tier but won't be the default, since their startup, memory, and compatibility costs weigh against speed and ergonomics.
  What the opt-in tier looks like is undecided. The limit is stated in the meantime, and the gate suite carries a probe either way.
- **Freezing the intrinsics in the one realm.** Separate realms are the costly option above.
  Freezing the shared prototypes in the single realm needs no second realm, and the seal already has a named-exception mechanism.
  Lockdown, that freezing, is planned for every confined run, to be prototyped and built after the first release.
  How lockdown meets the seal, and how a package that patches a prototype opts out at a measured compatibility cost, stay open.
- **Free names through the global's prototype.** `Object.prototype.fetch = …` makes a free `fetch` resolve without touching the seal.
  How to close that, and at what cost to compatibility, is undecided.
- **Which files under the project are secrets.** `.env*`, credential files, and `.git/config` are designed to be denied by the read overlay, which isn't built.
  Not yet listed are a project `.npmrc` token, `*.pem`, `.git/objects` (every secret ever committed), and the depth the overlay applies at.
  A pre-accepted write to a build root plus an unconfined `deploy` is a path out for any of them.
