# crates/

Gro's Rust workspace: Gro's JS runtime, its binary (built as `fgro`, printing
`gro`), and the tools that build and measure it. Gro's root
[CLAUDE.md](../CLAUDE.md) §Rust workspace has the commands and the perf rule;
this file holds what an editor of `crates/` must not miss. Read it before editing anything here.
[vendor/CLAUDE.md](../vendor/CLAUDE.md) holds the vendored crates' rules.

## Crates

`gro_runtime`, `gro_cli`, `gro_sys`, and `gro_bench` are Linux-only: each
crate root holds a `compile_error!` for any other OS, and none has a non-Linux
arm (a `cfg` on the architecture or the C library is fine).

- `gro_runtime` - the JS host, over deno_core and deno_web patched in `vendor/`:
  the resolver, the loader, the builtin modules, the native members behind them
  (`host/`), the engine, the box (`confine/`), the machine's trust store
  (`trust_store.rs`), `gro eval`'s protocol (`eval/`), the policy file and its
  diff (`policy/`), and a command's closure (`verb/`). Start at its `lib.rs`
- `gro_cli` - the binary. `main.rs`'s module doc says which first argument is
  which and maps the commands to their docs, `start.rs` holds a run's start in
  its box, and `verb/` the pre-pass of a command of Gro's
- `gro_sys` - the raw system calls the safe std API lacks, each behind a safe
  API; its `lib.rs` maps its modules
- `gro_v8` - the V8 calls rusty_v8 exposes only as `unsafe`, behind a safe API.
  `v8` is pinned to the exact version `deno_core` re-exports through
  `deno_v8`, so a `deno_core` upgrade moves the pin with it
- `gro_bench` - the measurement harness, independent of the runtime crates
- `xtask` - dev automation (`cargo xtask`); its `main.rs` lists the commands

## Invariants

The code and its module docs hold the detail. These are the rules an edit can
break without noticing, each with the file that owns it.

### Every crate

- **`unsafe`** only in `gro_sys` and `gro_v8`, each block allowed by its
  function's `#[expect]` and explained by a `// SAFETY:` comment. Those two
  re-declare the workspace's whole lint table, since Cargo replaces a crate's
  table whole, and an xtask test (`crates/xtask/src/lints.rs`) holds them
  equal but for `unsafe_code` and `undocumented_unsafe_blocks`. `deno_core::scope!` and the `v8` scope macros hide `unsafe` outside
  the lint; the runtime uses them for handle scopes.
- The name the binary prints as a command, in help, hints, errors, and the version line, is
  `gro_runtime::BINARY_NAME`, never a literal. A path to the built file names
  `fgro`.
- Failures are enums (`ResolveErrorKind`, `FailureReason`), never parsed from a
  message.
- `gro_runtime` reads no environment variable but its test and measurement
  features' own (`lib.rs`'s module doc), all off in the binary that ships. What
  a run takes from the process the binary reads once, as the run starts, and
  hands in through `RuntimeOptions` (`gro_cli/src/run.rs`'s module doc).

### What the build embeds

- Embedded JS (`js/bootstrap.js`, `js/fetch_classes.js`, `js/form_data.js`, `js/printing.js`, the backing scripts in
  `bootstrap/template.rs`, every module of the embed) is 7-bit ASCII.
- The embed (`embed.rs`) is the modules of `src/lib` that `src/embed.json`
  lists. `make-embed` refuses an `embed.json` whose `host_modules` aren't the
  builtin table's rows, so a builtin that lands moves that list with it.
- The code caches of the embed (`code_cache.rs`), of Gro's peers
  (`code_cache/peers.rs`), and of the web scripts (`code_cache/scripts.rs`)
  are V8's bytecode, which V8 reads unhardened. They carry the binary's trust,
  so no file, variable, or flag may hand a run other bytes, and a file loaded
  from disk gets a cache only when its own bytes match the entry's BLAKE3.
- `src/peer_cache.json` pins the peers' files. `make-embed` fails on a file
  that differs and never rewrites the list; its test prints the list to pin.

### Builtin modules

- The table in `resolver/builtin.rs` is the one source of the builtin modules,
  and of the specifiers reserved without being served. A builtin embeds no
  module of `src/lib` and declares no types: its types are its Node module's.
- A backing script (`bootstrap/template.rs`) only asks the host for its
  namespace. It names no global but `undefined`, reads no member of an
  intrinsic, and decides nothing. It stays safe to end at any call and to run
  again, and so must the function it calls; nothing checks that function.
- Every row's members are native, declared through `native_members!`
  (`host/native.rs`), and made by the one function a backing script calls,
  `host::namespace`: each checks the grant before anything else. A member that
  settles later is `host/later.rs`'s. What `net`'s root reaches is read from the
  run's grant (`host/net/client.rs`).
- Gro declares no `deno_core` op but the refusal eval puts in place of the ops it
  refuses. A native function the bootstrap or a web script calls joins the table
  in `bootstrap/functions.rs`, which says whether eval gets it or the refusal.
  They're handed over at each start and no snapshot holds one, so the bootstrap
  calls none while it's evaluated. What reads a fetched body has a table
  beside it, which a run hands to the fetch classes' script with its first
  fetched response (`host/fetched.rs`).
- What the host keeps for a runtime is a field of `RuntimeState`, and what only
  a run has, of its `RunState`, which eval's runtime lacks (`runtime_state.rs`).
  Nothing of gro's goes in `deno_core`'s `OpState`: clippy refuses its name
  and `JsRuntime::op_state`. A table of `v8::Weak`s joins `RunState::release`.
- A member throws only a family it declares (`throws FAMILY(name)`,
  `host/error_class.rs`).
- A handle's method refuses a receiver without the brand, and decides from the
  handle's state, never from the run's grants, which gate only that the run
  holds the row (`host/handle.rs`).
- What an `fs` handle's op may do is the handle's scope. The run's table of
  roots is read only to refuse moving a root's directory and to word a
  refusal's hint, and no lookup leaves a root (`host/fs.rs` maps its children).
  An op's I/O takes owned arguments, so it can move off the thread, but for a
  read's fill of V8's buffer and an open file's methods.
- These fail when the surface moves, and each is updated by review, not by
  regenerating it blind:
  - `gro_runtime/tests/native_members.txt`, `bootstrap_functions.txt`,
    `op_names.txt`, and `refused_op_names.txt` pin the
    members, the functions the bootstrap is handed, and the ops. `bootstrap::REFUSED_OPS` lists the ops eval refuses, and `WEB_OPS` and
    `WEB_CLASSES` what is registered of `deno_web`
  - `gro_runtime/tests/host_modules.txt` pins the host modules, the one list
    `src/test/` reads too
  - `src/test/builtin_types.test.ts` holds the members to each row's Node
    module, and `gro_cli/tests/host/differential.rs` their values to what that
    module printed (`node oracle.js --write` in `tests/fixtures/host`)
  - `gro_runtime/tests/net_fetch_cases.js` holds the cases of `net.fetch` both
    runtimes run. `src/test/net.parity.test.ts` writes what the Node module gives
    (`GRO_UPDATE_NET_FETCH=1`), and `net_fetch_differences.json` says where the
    binary gives a case something else, and why. A case shows no header each
    runtime sends of its own, and of a failed fetch's `cause` its `code` alone, where
    the system named the error. `gro_cli/tests/run_net.rs` holds the flag, its
    refusals, and its hints on `gro` itself. `--verify` fails on a binary that holds
    the name of any `GRO_TEST*` variable
  - `gro_cli/tests/host/patched.rs` exercises every function of a row in a realm of
    trapped intrinsics, and fails on one `patched/use.js` has no entry for

### Resolving and granting

- The resolver (`resolver/`) is pure: no deno_core types, and it reads only
  through the `SourceTree` trait. The loader owns the admitted roots.
- A builtin wins over any package, and any other specifier of `@fuzdev/gro` is
  Gro's embedded module, never a package (`resolver/embedded.rs`).
- The loader checks each import of a builtin against the run's `Authority` at
  link time, for a static import and `import()` alike (`loader/grant.rs`).
  Eval imports no builtin. A confined run's package needs both the run's grant
  and the policy file's acceptance, by the package's real root. Under any
  authority, `-A` included, an embedded module imports only grant-free
  builtins. `-A` lifts no refusal but a grant's.
- The policy file (`policy.rs`) is read once, before the box and any JS. Its
  `packages` widen no run, box, pin, or fallback.
- A package accepted `fs` or `net` imports an instance of its own
  (`bootstrap.rs`'s `Instances`), never the project's namespace. Its `net`
  reaches the overlap of its entry and the run's grant; the network helper is
  sent the run's grant alone.
- `bootstrap::extensions` drops what `deno_core` would load past the loader's
  refusal, so a synthetic module's name must be one the resolver refuses from
  source.

### The box and the process

- No runtime starts before the process is confined or named unconfined, and the
  types hold it (`engine.rs`): `run_generated` and `run_file` take the
  `RunEngine` only a `RunConfined` makes, and `eval` the `EvalEngine` only an
  `EvalConfined` makes, so a command of Gro's never runs outside the box.
- One thread at each step up to the box: a thread run on the way is joined
  before the next step. The order of the steps is written once for eval, in
  `confine_eval`'s doc (`gro_cli/src/eval.rs`), and once for a run, in
  `gro_cli/src/start.rs`'s and `confine/run.rs`'s module docs. Every fallback
  comes before the first change to the process.
- A rule of the box opens before the box goes up, by real path (read and
  execute only) or beneath a held descriptor with every symlink refused, the
  only way to write (`confine/rules.rs`). Only a rule marked optional may be
  absent. A run's rules come only from its plan (`confine/plan.rs`) and open
  after the inherited descriptors close.
- A program's box (`confine/program.rs`) is nested in the run's, at every
  launch of a boxed run. It writes its tool directories, its own temporary
  directory, and what `--allow-run-write=` names for it, never what
  `--allow-write=` names. Tool directories are written without `MakeSym`,
  `MakeFifo`, or `Refer`.
- A launch in a program's box reserves its slot of the signal handler's tables,
  spawns, takes the pidfd, and arms on the box's own short-lived thread, never
  splitting those across threads (`host/spawn/launch.rs`'s `spawn_held`). The
  handler on any thread but the main one hands the signal to the main thread.
  `gro_cli`'s `boxed_launch` test injects signals between the steps.
- A boxed run's connections to the hosts it's granted are its network helper's
  (`host/net/helper.rs`), a process outside the run's box and in its own
  (`confine/net_helper.rs`), started and waited for by `start_net_helper` and
  `await_net_helper` in `gro_cli/src/start.rs`. Only a
  run `--allow-net=` grants a host has one, and one that may start a program, or
  whose project's root is `/`, is refused the flag where the machine makes it no
  process list (`net_has_a_process_list`). A child's `net`
  connects in the run's own process, to the run's own loopback alone
  (`host/net/loopback.rs`). The helper checks every host, port, and address
  itself, and takes nothing the run sends but a request and the stream to relay
  over, whose flags the run can change, so no call on it may wait
  (`relay::RunStream`). Its grant is the pair's first message, sent before it's
  started and never in its arguments, which any program can read, and that message
  is what tells its start from `gro net-helper` typed by hand. It makes `https:`'s TLS too
  (`host/net/tls.rs`), against the system's certificate authorities, opened
  before its box goes up. Of that a request says only its scheme: no option,
  variable, or request changes what's trusted. It sends the run no descriptor,
  and its box holds no call that could. The run's end of the pair (`HelperEnd`)
  is one of the two sockets above stderr the run's box may go up with; the other
  is its end of the one to the process that waits outside its process list and
  gives the terminal's foreground back (`TerminalEnd`). A change to
  what the helper calls reruns `gro_cli`'s `net_helper` test, whose cases its
  allowlist (`confine/seccomp/net_helper.rs`) was read from.
- The run's seccomp denylist (`confine/seccomp/denylist.rs`) classifies every
  `x86_64` call number and refuses those above the highest. Its tests hold it
  to the build machine's kernel headers, so a new call fails them until it's
  classified. A change to eval's allowlist reruns the census
  ([below](#evals-seccomp-allowlist)).
- A start from the snapshot binds no op again, and every web script loads
  through the bootstrap's `load`, a run's by gro's own loader (`web_script.rs`),
  never by `deno_core`'s `op_load_ext_script`. No snapshot is made of ops whose
  functions share an address with a refused one's (`snapshot.rs`'s module doc
  has both).
- Every command exits through `end` in `gro_cli/src/main.rs`, a program's
  `exit` from inside its member, but for eval's out-of-memory backstop. A run
  that ends on its own hands its runtime back first (`SpentRuntime`), and
  `run::exit_code` alone decides a run's exit code. A host module that buffered
  stdout or stderr would have to write it before the runtime is handed back and
  before `exit`; none buffers (`host/stdio.rs`). Nothing waits for the thread
  that reads stdin, which a pipe nobody writes would hold: it's none of tokio's,
  whose pool is waited for as its runtime is dropped (`host/stdin.rs`). No
  in-process test grants an exit step that returns. A run with a process list of its own goes on in a new
  process: the one it started as ends inside `gro_sys` (`process_list.rs`), by the
  run's code or signal, never through `end`.
- A refusal by rule, or for a grant a handle lacks, fails the run caught or
  not, and is recorded (`loader/refused.rs`) with the grant that would have
  allowed it, from which the binary prints its hints.

## Tests

Most suites' module docs have what they hold and what they need. What a plain
`cargo test` doesn't tell you:

- **A snapshot build runs more.** Confined eval, a command of Gro's, and
  `gro run` in its box run only from one, so those tests are ignored in a plain
  `cargo test`, or print that they skipped (`tests/confine.rs`), and run from
  `cargo xtask build --verify`: most of `gro_cli`'s `eval/`, `verb*`, and
  `run_boxed.rs`, `run_net.rs`, `start_refused.rs`, the escape suite's rows in the box, and
  single cases elsewhere, each naming the reason in its `ignore`. Under a plain
  build `gro run` is refused but under `GRO_FALLBACK=all`, or for a test under
  `GRO_TEST_UNBOXED=1`, which only a plain build reads and which prints no note,
  so a case that runs in both takes that (`support::take_unboxed`).
- **Needs of the host**, by suite: Landlock ABI 6, unprivileged user and mount
  namespaces, `python3`, the checkout's `node_modules`, and a `node` on `PATH`
  that is no version manager's shim. A plain `cargo test` needs the first too,
  with `python3`, a `node` on `PATH`, and git at `/usr/bin/git`, which a
  modeled case pins (`tests/run_box/`, `tests/boxed_launch.rs`,
  `gro_runtime/tests/denylist.rs`), and pid namespaces with an unmasked
  `/proc`, which a container's often isn't: `gro_sys`'s `process_list` test
  fails without them, and `gro_cli`'s cases that need them say on stderr that
  they aren't run. Suites of `gro_sys` and `gro_cli` start util-linux's
  `unshare`, `setpriv`, and `prlimit`, a plain `cargo test`'s among them.
  `tests/net_helper/` needs `python3` too, and where a process may make
  namespaces, `ip`. `tests/start_refused.rs` alone needs `strace`, 6.6 or
  later, with tracing a child allowed. A test of what a mode refuses needs a
  user the modes bind, neither root nor one holding `CAP_DAC_OVERRIDE` or
  `CAP_DAC_READ_SEARCH`; one that calls its crate's `require_modes_bind` fails
  first for any other user, naming why.
- `--verify` names each of `gro_cli`'s integration tests (`INTEGRATION_TESTS`
  in `crates/xtask/src/snapshot.rs`), and an xtask test fails on a file of
  `gro_cli/tests/` no run names.
- **The web-platform-tests aren't in the repo.** `gro_cli/tests/wpt/pin.json`
  names the commit and files, and `cargo xtask fetch-wpt` writes them under
  `target/wpt/`, from `../wpt`'s git objects when that checkout holds the
  commit and otherwise by a fetch of that commit; `check-rust` and `--verify`
  run it first. Without them `tests/wpt.rs` and `tests/net_helper/` fail,
  naming the command. The tests the pin names as `served`, those of `fetch`,
  are run instead by
  `net_helper`'s `web_platform_tests` case (`tests/net_helper/served.rs`):
  `net.fetch` in a run's box, against upstream's own Python server, pinned with
  them and run outside the box on loopback. A case gro fails is listed in
  `tests/wpt/expectations.json` with its reason, and a listed case that passes
  or is gone fails too. To move the pin, change the commit, run `fetch-wpt`,
  and review each case that moves.
- The tests run the `fgro` that `cargo test` builds, with `testing` features on.
  Only `--verify`'s off-build-tree run and `tests/escape/in_process.rs`, which
  needs `cc`, check the shipped file.
- The escape suite's promises (`tests/escape/promises.rs`) each have a kept
  fault (`tests/escape/faults.json`), an anchored edit that breaks the
  promise with a test on its row that must fail with it planted, or a
  stated reason for none. Each fault also names its `expect`, what a line of
  the failure begins with when the fault's own check fails, so another
  check failing first isn't a catch; the census refuses one that many
  failures print. A fault with no promise is named
  `plan_`, breaking the plan's grants or refusals, `suite_`, breaking a
  part of the suite, `box_`, breaking the box's start or a wall of it as
  installed that no promise names, or `fs_`, breaking the builtin `fs` or
  its Node twin where a walk's invariant sees it (`gro_cli`'s
  `tests/host/differential.rs`, the walks alone on each runtime). The
  escape suite's census, in the gate, holds each fault to the tree;
  `cargo xtask faults [NAME...]` plants each in a copy of this checkout,
  under the target directory, and runs its test, so the checkout can be
  edited meanwhile. It rebuilds for each fault, too slow for
  `cargo xtask check`, so its gate is CI's `faults` job; locally, after
  changing a fault's file or test, run that file's: a name is a fault's, a
  promise's, or the path of the file edited or tested. A
  fault whose test runs from a snapshot build alone is run with the
  `snapshot` feature, against the copy's snapshot directory made with the
  fault planted, so it needs what `cargo xtask build` and that test need
  (the checkout's `node_modules`, and `strace` for `start_refused.rs`). A
  fault whose text moved is redone or deleted, never skipped.
- The escape suite runs again on the priced build, where `walls_off.rs` reruns
  the battery with each wall of a command's box off and pins which rows each
  removal opens (`tests/fixtures/escape/walls_off.txt`). A diff there is a
  change to what holds a row: regenerate it with `UPDATE_FIXTURES=1` only
  where that's meant. A line a fact of the host decides (the ping sockets,
  the sweep's numbers past the table and its x32 calls) is pinned both ways: regeneration rewrites this
  host's way, and the other way is copied from a host of that fact, as CI's
  failure prints its table.
- The plan's properties (`gro_runtime`'s `confine/tests/properties.rs`)
  hold that the plan refuses exactly what its module doc owes, and assert, of
  a model of the box (`confine/model/`), the promises over the product of
  instances `confine/model/instance.rs` describes once: layout, inputs, the
  facts its disk gives, and the paths probed. Beside the promises, the
  model's answers are held, both ways, to the box's exact list
  (`confine/model/listed.rs`), what each subject may do at each path written
  from the instance alone, never the plan. `run_box`'s `modeled_*` cases lay
  out that description's `SAMPLE`, which the properties hold to be planned
  instances of the product, and hold the facts read and the kernel to the
  same list there, so a mistake the plan and the model share still fails.
  A disagreement printed there is a bug in the description, the list, or
  the plan, and a change to how a rule grants moves the list. The
  properties also hold that the sample shows the kernel every change to
  one reason of the list a probe could see, so an instance the product
  gains may need one in the sample. A
  tool set is one some closure grants, and `gro_cli`'s
  `src/start/closures.rs` holds the box's inputs of every closure the
  pre-pass plans to be an instance's of the product, so a closure the
  product lacks fails there. The model and the list leave out
  Landlock's refer rule, symlinks, a program's own temporary directory, and
  gro's own code, whose rights need its `fs` roots.
- A row of the escape suite (`tests/escape/`) that stops holding is a bug in
  gro until it's shown to be one in the suite. A row that gets through quotes
  the sentence of `src/docs/` that states it, so an edit to that sentence
  moves the row.
- `node oracle.js --write` regenerates the `expected.json` beside it, under
  Node (`host`, `verb_differential`, and `clean_differential` in `gro_cli`'s
  `tests/fixtures/`, and `resolution` in `gro_runtime`'s).
- A test that closes descriptors, clears the environment, caps memory, enters
  a namespace, drops capabilities, or signals runs in a child process, with no
  libtest harness.
- `cargo test -p gro_sys` alone skips the cases behind its features; a
  workspace `cargo test`, or `-p gro_sys --features testing,child`, runs them.
- When `tsv_ts` or `v8` is upgraded, run by hand the ignored test of
  `gro_runtime`'s `loader/tests/v8_requests.rs`, with `GRO_TEST_CORPORA` naming
  a corpora checkout. It holds the imports Gro reads before a run to the ones
  V8 requests, and CI has no corpora.

## Eval's seccomp allowlist

The allowlist comes from a census: what the runtime calls once the box is up, on a real kernel.
To take one, in a scratch copy of the repo:

1. Change the allowlist's mismatch action in `seccomp_filters` to `SeccompAction::Log` (`SECCOMP_RET_LOG`), allowing the candidate list, and build with `cargo xtask build`.
2. Run the eval tests' fixtures and real projects' config modules through `gro eval`, with and without `--jit` and `--graph`, and with a driver.
3. Read the kernel's audit records, `type=1326 ... syscall=N`, with `journalctl -k`.
   The printk rate limit drops records, shown as `kauditd_printk_skb: N callbacks suppressed`,
   so pause between runs.
4. Add each call logged, and repeat until a run logs nothing and nothing is suppressed.

Then restore `ENOSYS`, run `cargo xtask build --verify`, and check those config modules exit as before.
Take it again when deno_core, tokio, V8, the Rust toolchain, or the host's glibc or kernel moves
(glibc 2.41 on Linux 6.11 or later takes `getrandom` from the vDSO, so what a census sees depends on both).
A call the census didn't see is added only as a sibling, with a reason the code states.

## Reproducible builds

A clean checkout of one commit, the same toolchain (the system's C compiler
and library included), and the same cargo home build the same `fgro`, byte for
byte, wherever the checkout is. So nothing outside the commit may reach the
binary but bytes the commit names, like the peers' files `src/peer_cache.json`
pins. `fgro` embeds its commit, so a dirty tree builds other bytes, and the
version it names is `package.json`'s, which xtask stamps (Cargo's stays
`0.0.0`). `cargo xtask check-reproducible` holds it for the release build;
`crates/xtask/src/reproducible.rs` says what it refuses and what it can't see.

## Benchmarks

`gro_bench` times runtimes × workloads in fresh processes, interleaved, with
an A/A noise row, and appends one JSON line per run to
`crates/gro_bench/history.jsonl`; its `lib.rs` describes the suites, and
`crates/xtask/src/bench/mod.rs` the flags. A change to a workload project's
committed files bumps its suite's `version` and re-pins its `blake3`. Record a
suite on a quiet machine, after `cargo xtask build --release`:
`cargo xtask bench crates/gro_bench/suites/baseline/suite.json --attest-quiet`
(or `suites/eval/suite.json`, or `suites/verb/suite.json`, whose Node row
reads the checkout's built `dist/`). The perf rule's
A/Bs run each of them (gro's root `CLAUDE.md`), building the release `fgro` at
the base revision in a clone, on that revision's own locked packages, so an A/B
across a lock bump counts the bumped peers' code against the head
(`crates/xtask/src/bench/base.rs`). Of those three, only the verb's suite runs
a command of Gro's, so only it reaches the pre-pass, the closure, and the
embed's load; the baseline's `gro run` rows start in the run's box too. The verb
suite's `workspace`, `genfiles`, and `genfiles_gen` rows start a
program (`git`, for `--workspace`), pricing a program's box and its launch, and
the two `genfiles` rows alone walk an unpinned package's JS (svelte's server
entry), of which `genfiles_gen` alone loads genfiles.
For a change to what a web global costs a call (`structuredClone`, `Headers`,
`Response`, the streams) or to how a string reaches a builtin module, run
`cargo xtask bench crates/gro_bench/suites/calls/suite.json --counters --base <rev>`
too, by hand: each row is one such operation in a loop. Read a move under the
table's 2% flag as noise, since two runs of one build can sit more than 1%
apart. It isn't one of the perf rule's three, and CI doesn't run it. Its rows
are for what is being changed: add the ones a change needs before it.
To profile by hand (`perf record`, `perf report`, `perf annotate`), build with
`cargo xtask build --profiling` (gro's root `CLAUDE.md`), which makes
`<target>/gro_snapshot/profiling/fgro`. The release `fgro` has neither symbols
nor unwind tables (`gro_cli/build.rs`), so neither a debugger nor `perf
--call-graph dwarf` can walk its stack, a core dump's included. A panic still
prints its message and place, and its backtrace holds one address at most; V8's
report of a fatal error, out of memory among them, still says what it was, and
its C stack trace holds one address. To look into a crash of it, reproduce the crash with
the profiling build.
