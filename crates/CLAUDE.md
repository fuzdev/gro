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

- `gro_runtime` - the JS host: a deno_core `JsRuntime` with `deno_webidl`,
  `deno_web`, and Gro's bootstrap extension (deno_core and deno_web
  patched, in `vendor/`); the resolver, the loader, the builtin modules,
  the host ops behind them (`host/`), the engine, the box (`confine/`, with
  the acceptance check of the directories outside the project it reads,
  `confine/acceptance.rs`), the machine's acceptance store (`accepted.rs`),
  `gro eval`'s protocol (`eval/`), and the verb's pre-pass (`verb/`: the grants table
  `src/builtin_grants.json`, carried by `include_str!`, and a command's
  closure). Start at its `lib.rs`
- `gro_cli` - the binary: its own words `run`, `eval`, `policy` (with
  `policy accept` and `policy revoke`), `--version`, `--help` and `help`, and the internal `make-snapshot`, `make-embed`, and
  `make-script-cache`, and the commands of Gro's; its `main.rs`'s module doc says which first
  argument is which, and where grant flags are refused, and maps the
  commands to their docs. The name it prints, in help, hints,
  errors, the version line, and `runtime_version`, is
  `gro_runtime::BINARY_NAME`, never a literal, while the `[[bin]]` is
  `fgro`; paths naming the built file (xtask, `gro_bench`,
  `CARGO_BIN_EXE_fgro`) name the file instead;
  its `verb/` holds the verb's pre-pass (`grant_flags.rs`, the grant flags
  split as `gro run` spells them; `fallback.rs`, why a command runs on the
  Node gro and the exec of the project's Node gro; `entry.rs`, the
  generated entry; `prepass.rs`, the plan they make together, the
  closure's grants joined to the flags', run before any thread starts and
  holding no descriptor when it returns); `src/start.rs` holds a run's
  start in its box; `src/listing.rs` holds the answers to `gro` alone and
  `gro -v` alone, printed natively, running no JS
- `gro_sys` - the raw system calls the safe std API lacks (descriptors, the
  environment, `RLIMIT_DATA` and `RLIMIT_NOFILE`, a hard limit lowered, the
  thread count once settled, the default thread stack, a thread's stack
  start, `wait4`, a child held by its pidfd and waited on by tokio's
  reactor, in `child`, behind the `child` feature `gro_runtime` enables, so
  `gro_bench` builds no tokio, process groups, the signal handler that
  guards them, in `signal`, `_exit`, `access`, the filesystem calls confined
  beneath a directory descriptor by `openat2`, in `beneath`, a private user
  and network namespace entered, its loopback brought up and nested ones
  refused, in `namespace`, every capability dropped, in `capabilities`, the
  dumpable mark, a directory private to the process, held by a shared lock,
  and the sweep of those whose processes are gone, in `private_dir`, a
  directory's file handle, in `file_handle`, the effective user id, and an
  unbuffered write to a descriptor), each behind a safe API
- `gro_v8` - the V8 boundary: the calls rusty_v8 exposes only as `unsafe`,
  behind a safe API (eval's recording `ArrayBuffer` allocator,
  `record_array_buffers`, and `PendingArrayBuffer`, an `ArrayBuffer`'s bytes
  from the isolate's own allocator, held by Rust alone while the host writes
  them, which the fs reads fill); `v8` is pinned to the exact version
  `deno_core` re-exports through `deno_v8` (its `v8` dependency, a wrapper
  that re-exports `v8`), so a `deno_core` upgrade whose `deno_v8` requires
  another `v8` moves the pin with it
- `gro_bench` - the measurement harness, independent of the runtime crates;
  its `lib.rs` lists its modules and suites
- `xtask` - dev automation (`cargo xtask`): `fetch-v8`, `build`, `check`,
  `check-rust`, `check-js`, `check-reproducible`, `vendor-patch`, `bench`;
  its `main.rs` has the commands and exit codes

## Invariants

They live in the code. Each file named is the authority for its area, in its
module doc; these are the rules an editor of `crates/` must not miss there,
and the contracts no one module doc owns.

- **`unsafe`** only in `gro_sys` and `gro_v8`. Every crate takes the workspace
  lints with `unsafe_code` forbidden; those two re-declare the whole table
  with it at `deny` (Cargo replaces a crate's table whole), and an xtask unit
  test (`crates/xtask/src/lints.rs`) checks each equals the workspace's but
  that and `clippy::undocumented_unsafe_blocks`. Each `unsafe` block is
  allowed by its function's `#[expect]` and explained by a `// SAFETY:`
  comment. `deno_core::scope!` and the `v8` scope macros hide `unsafe` inside
  dependency macros, outside the lint; the runtime uses them for handle scopes.
- The embedded source (`crates/gro_runtime/js/bootstrap.js`) must be 7-bit
  ASCII, or the build fails, and so must the backing scripts' literals
  (`bootstrap/template.rs`). A builtin embeds no module of `src/lib`: what it
  shares with its Node module is behavior, held by the differential cases,
  never source.
- The embed (`gro_runtime::embed`) is Gro's own library, the modules
  `src/embed.json` lists, stripped at build time into one blob of `u32`
  offsets and text, never a table of references the binary would relocate
  at every start, beside the modules it leaves out to run on Node and the
  `peerDependencies` of `package.json`. `cargo xtask build` makes it on
  every build, outside the snapshot's stamp, by the plain `fgro make-embed`,
  which refuses an `embed.json` whose `host_modules` aren't the builtin
  table's rows and its unbuilt ones, and a peer range the resolver's
  `semver` doesn't read; `--verify` holds the binary's own blob to what
  `src/lib` and `package.json` make then. A run loads it through
  `RuntimeOptions::embed`, which the binary hands in (`gro_runtime` embeds no
  library itself), decoded the first time a specifier of `@fuzdev/gro`
  needs it, and serves its modules unstripped at `gro:lib/<path>`, their
  origin `Origin::Embedded`, which holds no grant by its own imports under
  any authority (under `-A` a package it imports holds every row),
  its package imports from the project root's `node_modules`, each held to
  the range of Gro's peer dependency (`resolver/semver.rs`)
  (`resolver/embedded.rs`'s module doc has the resolution).
- The embed's code cache (`gro_runtime::code_cache`) is V8's bytecode of
  each embedded module, compiled eagerly by a runtime started from
  `snapshot.bin`, keyed by the embed's BLAKE3. The same `make-embed` makes
  it with the embed, writing the two as a pair, and stage two embeds it
  aligned in read-only data. The binary pairs it with its embed by module
  count only, and no run checks the key: `--verify` does, having the
  snapshot binary remake the cache and match it byte for byte, while a
  plain `cargo xtask build` is consistent because one `make-embed` writes
  both files. V8 reads it unhardened, so no file, variable, or flag hands a
  run other bytes: it carries the binary's trust, as the snapshot does, and
  protects nothing. The embed also carries each module's imports, parsed
  by tsv when `make-embed` writes it (`embed.rs`'s layout), so the policy
  walk reads them and parses no embedded code: the embed's own bytes, under
  the same trust.
- The peers' code cache (`gro_runtime::code_cache::peers`) is the same
  runtime's cache of the files of Gro's peers the embed loads, which
  `src/peer_cache.json` pins by BLAKE3; `make-embed` reads them from the
  checkout's `node_modules` (`npm ci` first), fails on bytes that differ
  from a pin, and never rewrites the list: its test derives the closure with
  the run's resolver and prints the list to pin. A run decodes it with the
  embed, checking no key, and the loader hands a file loaded from disk a
  cache only when its code matches an entry by length and BLAKE3, so V8
  never reads one beside other bytes. Its trust is the embed cache's. Each
  entry carries the file's imports, parsed when the cache was made, which
  the policy walk reads in place of a parse only for a file whose
  bytes match that entry the same way.
- The scripts' code cache (`gro_runtime::code_cache::scripts`) is V8's
  bytecode of the snapshot's residual web scripts, compiled lazily as
  `deno_core`'s `load_ext_script` compiles them (the body of a function of
  `__bootstrap`), one blob per engine, since V8 rejects a cache made under
  another engine's flags: `make-script-cache <engine>` makes each in a
  process set up with that engine's flags, reading the scripts from the
  binary's own table or, for a plain binary, the ones `residual.txt` names,
  and stage two embeds the three with the snapshot (`StartupSnapshot`). A
  runtime hands its loader the blob of its process's engine, and the
  loader hands a script a cache only when its specifier and the BLAKE3 of
  its source match an entry. A run's blob also holds each builtin backing
  template once, compiled under `bootstrap::BACKING_PREFIX`, no script's
  name, and found by its source for any script named with that prefix: V8
  names a script it deserializes by the origin it's compiled at, which is
  how the namespace op knows the row, so a template's cache serves every
  row and instance with its own namespace.
  `--verify` remakes each blob in its engine's process and matches it byte
  for byte. Its trust is the embed cache's.
- The resolver (`resolver/`) is a pure module: no deno_core types, reading
  only through the `SourceTree` trait. The loader owns the admitted roots
  (`Roots`) and passes them into `resolve_from`, with Gro's library as data
  (`GroLibrary`), which the graph loads only for a specifier that needs it
  (`needs_gro_library`), so a plain build's copy is made outside the
  resolver. Failures are enums (the
  resolver's `ResolveErrorKind`, the loader's `FailureReason`), never parsed
  from a message; eval's error kind comes from the step that failed and the
  graph's record.
- The builtin table (`resolver/builtin.rs`) is the one source of the builtin
  modules: the bootstrap names each row's backing script and synthetic module
  from it, and no snapshot holds a backing script, which `deno_core` runs at
  a run's first import of the row (`bootstrap.rs`'s module doc).
  - A backing script (`bootstrap/template.rs`) only asks the host for its
    namespace: it names no global but `undefined`, reads no member of an
    intrinsic, and decides nothing; whatever has identity or state is the
    host's, in `OpState`. Its test holds every row's script to the two texts
    in the module doc, byte for byte.
  - Every row's members are native (`host/native.rs`): made from the table
    `native_members!` declares, the first time a run asks for the row's
    namespace through the one op, `op_gro_namespace`, which knows the row by
    the script that calls it. No host op is a `deno_core` async op: an
    `async` member returns a promise the host settled before returning it,
    and a `later` member one the host settles in a later turn, counted
    while pending so the event loop waits (`host/later.rs`'s module doc has
    the rules).
  - A first `import()` of a builtin short of stack is built from the event
    loop (`loader/headroom.rs`), and a backing script stays safe to end at
    any call and to run again (`bootstrap.rs`'s module doc has the rules).
    The op a script calls must be safe to call again, and nothing checks
    that.
  - `crates/gro_cli/tests/host/patched.rs` imports every row in a realm of trapped
    intrinsics and exercises everything it reaches with hostile arguments and
    receivers (its module doc; `tests/fixtures/host/patched/exercise.js`). A
    function it reaches fails until `patched/use.js` has an entry for it, and
    a use of a hostile argument until `ARGUMENT_USES` lists it for that
    function, reviewed.
  - An error row's class and guard are the host's (`host/error_class.rs`): a
    member throws only a family it declares (`throws FAMILY(name)` in
    `native_members!`), since throwing one and making its class each take a
    `DeclaredFamily`, which only the macro makes.
  - A handle is the host's (`host/handle.rs`): a frozen object of a prototype
    the host made, its state under its kind's brand, a private symbol. A
    method refuses anything without the brand and decides from the handle's
    state, never from the run's grants, which gate only that the run holds
    the row. A handle's native Rust state (a `blake3` hasher, a `tsv` ignore
    stack) lives in a `NativeTable` of the run's, which drops it once the
    handle is collected.
  - An `fs` handle's state is plain data, and only a root holds a descriptor
    (`host/fs.rs`'s module doc maps its children and owns the `openat2`
    lookups beneath a handle; `host/fs/roots.rs`'s owns the run table of
    roots, the views whose scopes join within each alone (the project's,
    and each package's the policy file accepts `fs`, a guardrail), their
    nesting, and the rule that keeps a root's directory where it is,
    `host/fs/walk.rs`'s the walk of an absolute path from a view's entries,
    each the base it's opened beneath,
    `host/fs/reads.rs`'s and `host/fs/listing.rs`'s the reads and
    listings, and `host/fs/writes.rs`'s the writes): what a handle's op may
    do is the handle's scope, never the run's roots, which only that rule
    reads, to refuse, and a refusal's hint, to name what would let it
    through; and no lookup leaves a root. An op's I/O takes owned
    arguments, so it can move off the thread, but for a read's fill of the
    buffer V8 allocated (`gro_v8::PendingArrayBuffer`, not `Send`), which
    stays on the isolate's thread.
  - The resolver returns a table hit ahead of any package lookup, then any
    other specifier of `@fuzdev/gro` as Gro's embedded module, never a
    package, and in Gro's own checkout a project module's path to a host
    module's own file in `src/lib` as that builtin, a resolution rule, not
    a protection (`resolver/embedded.rs`); the loader checks a row against the run's `Authority` at link
    time, for a static import and `import()` alike (`loader/grant.rs`):
    with none (eval's) nothing is imported, a grant-free row included,
    checked before the grant; a confined run's (`Authority::Confined`)
    package module is granted only what both the run grants and the
    project's policy file accepts for its package, by the package's real
    root, and a grant-free row links for the project and a package alike;
    the file (`policy.rs`), read once on the main thread before the box
    and any JS (`gro_cli`'s verb pre-pass, or `run.rs` for `gro run`): its
    `packages` are read by that check alone, so they widen no run, box, pin,
    or fallback; its `tasks` are read by the verb's pre-pass, which runs a
    listed task on gro under its entry's closure; an unconfined run (`Authority::Unconfined`,
    `gro run -A`) grants every module every row, and lifts no refusal but
    a grant's; an embedded module (`Origin::Embedded`) is granted no row by
    its own imports under any authority. A package accepted a grant with
    a scope (`fs`) imports an instance of the row, declared
    as the run starts (`bootstrap.rs`'s `Instances`): a namespace of its
    own over the row's shared prototypes, whose handles act as the package
    wherever they go (`host/native.rs`'s `Holder`), and one accepted it
    with no instance declared is refused at resolve, never handed the
    project's namespace (`loader/resolve.rs`); every other import of a row
    shares the project's namespace.
  - A builtin declares no types: its types are its Node module's.
    `src/test/builtin_types.test.ts` holds the native members' table, as
    `crates/gro_runtime/tests/native_members.txt` pins it, to each row's Node module: names,
    kinds, and arity. `crates/gro_cli/tests/host/differential.rs` holds every row's values
    to what its Node module printed (`tests/fixtures/host/expected.json`,
    which `node oracle.js --write` there regenerates under Node).
  - `crates/gro_runtime/tests/host_modules.txt` pins the host modules the
    table holds, each granted, grant-free, an error module, or unbuilt, the
    one list `src/test/` reads: the builtins compared with their Node
    modules, the embed's closures and its `host_modules` group, and
    `src/docs/host_modules.md`'s table.
  - The table also reserves specifiers it doesn't serve
    (`resolver/builtin.rs`), refused ahead of any package lookup; a package's
    bare import into the project root is refused
    (`ResolveErrorKind::PackageImportsProject`); the loader's refusals of a
    string-compiled `import()` and of attributes, and their order, are
    `loader/mod.rs`'s.
- Type state: eval's box, `confine::EvalPrepared` →
  `EvalPrepared::confine` → `EvalConfined`, named `Confinement::Eval`; the
  run's, `confine::run`'s tokens in its order (`probe_floor`'s
  `LandlockFloor` → `RunClosed` → `RunNetworked` → `RunHardened` →
  `RunPrepared` → `RunPrepared::confine` → `RunConfined`), named
  `Confinement::Run`, which every command of Gro's and `gro run` run in;
  or `Confinement::Unconfined` named by `gro run` in no box (`-A`, or
  where the box can't go up), `make-snapshot`, and unit tests.
  `engine::init_engine` takes a `Confinement` and returns an `Engine`,
  which `run_main`, `run_file_unboxed` (`gro run` in no box), and
  `make_snapshot` require;
  `init_eval_engine` takes an `EvalConfined` and returns the `EvalEngine`
  `eval::eval` requires; and `init_run_engine` takes a `RunConfined` and
  returns the `RunEngine` `run_generated` and `run_file` require, so a
  command of Gro's never runs outside the box.
  No runtime starts before the process is confined or named unconfined; an
  engine in eval's box whose JIT disagrees with the box's is
  `EngineError::JitConflict`; the run's box takes either.
- The box's Landlock rules are `confine/rules.rs`'s `BoxRules`, each a
  handle opened before the box goes up and the rights it grants beneath it.
  A rule opens by real path (reading and executing only) or beneath a
  directory's descriptor with every symlink on the path refused (any right,
  the only way to write), and each is required or optional, its absence
  alone allowed, never dropped. A run's rules open only from its plan
  (`confine/plan.rs`, derived purely from the run and the disk's facts),
  by `RunHardened::prepare`, so none opens before the inherited
  descriptors close. A program's own box (`confine/program.rs`), nested
  in the run's, names only handles the run's box held past it, none on
  the private directory or a directory holding it, taking what its write
  set (`ProgramWrites`) names (the tool directories its own grants-table
  entry names in `write`, written plain, without Landlock's `MakeSym`,
  `MakeFifo`, or `Refer`, and what `--allow-run-write=` names for it) and
  never what `--allow-write=` names, and its own temporary directory,
  made beneath the held private directory's handle, an entry already
  there refused, named by its key's place in the run's table of
  programs (`ProgramKey`: a granted name, or a find's pin, so a find
  sharing a granted program's pin never shares its box). Every launch in a
  run started from a `RunEngine` installs its program's box: the verb takes
  the held rules (`RunConfined::take_program_rules`), refusing a spawning
  run that holds none, and `SpawnRun::start` keeps them in `ProgramBoxes`,
  which builds a box at its program's first launch on the run's thread and
  keeps it, or its first error, for every launch after; the launch fetches
  it before the `Command` is made, so its `TMPDIR`, its `TMP` and `TEMP`
  where it has them, and its XDG data, cache, and state variables name its
  directory (`confine::program::REDIRECTED`). A run in no box launches
  its programs in no box of their own. A launch in a program's box reserves its slot of
  the signal handler's tables, spawns, takes the pidfd, and arms on the
  box's own short-lived thread, never splitting those across threads
  (`host/spawn/launch.rs`'s `spawn_held`), and the handler on any thread
  but the main one hands the signal to the main thread
  (`gro_sys::signal::guard_children_on_signal`), since a thread in a
  program's box may signal its own child alone; the box's thread checks
  that hand-off first (`gro_sys::signal::check_hand_off`) and starts
  nothing where the kernel refuses it. `gro_cli`'s `boxed_launch` injects
  signals between those steps to hold them.
- One thread until the box: `gro eval` keeps its process single-threaded
  until it's confined, in the step order written once, in `confine_eval`'s
  doc in `crates/gro_cli/src/eval.rs`; the run's box takes its steps on one
  thread too, in the order `confine/run.rs`'s module doc writes and its
  tokens hold, and each step that needs one thread reads the count settled;
  a command of Gro's takes them, from the pre-pass to the box, and `gro
  run` from its entry's resolution, in the order written once in
  `crates/gro_cli/src/start.rs`'s module doc, every fallback an exec, or
  `gro run`'s run in no box, before the first change.
  Every other command runs its runtime on a thread of its own, not the main
  one, sized `gro_runtime::STACK_SIZE`.
- `bootstrap::extensions` drops every lazy ES module and every other
  extension's synthetic ones, since `deno_core` would load either past the
  loader's refusal (its doc has how), so a synthetic module's name must be
  one the resolver refuses from source.
- One grant choke point: the one host op, `op_gro_namespace`, is declared
  through `host::host_ops!`, whose first step is `require_authority`
  (`host/mod.rs`). Nothing at compile time makes a host op use the macro: a
  test fails on an op of gro's extension that's neither a host op nor on
  `bootstrap::UNGATED_OPS`.
- The same choke point for native members: each is declared through
  `native_members!`, whose callback checks the grant first and hands the
  body each argument unconverted, no native function is made outside
  `native.rs` and `error_class.rs`, and no promise resolver outside
  `native.rs` and `later.rs`; source-scanning tests hold them
  (`host/native.rs`'s module doc lists them). `tests/native_members.txt`
  pins the table as `op_names.txt` pins the ops.
- `bootstrap::REFUSED_OPS` lists the ops eval refuses. Of `deno_web`'s ops
  and classes the runtime registers only those on `bootstrap::WEB_OPS` and
  `WEB_CLASSES`, which `bootstrap/web_scripts.rs` holds to the scripts.
  `crates/gro_runtime/tests/op_names.txt`, `dropped_op_names.txt`, and
  `refused_op_names.txt` pin them, so a `deno_core`/`deno_web` upgrade that
  adds an op fails until it's reviewed (`vendor/README.md`'s upgrade steps).
- A start from the snapshot binds no op again (`skip_op_registration`):
  once a run has started, `op_load_ext_script` is called only through the
  bootstrap's `load` (`js/bootstrap.js`), which every web script's
  `core.loadExtScript` is, at the first load of a script the snapshot
  doesn't hold (a lazily loaded global's first use, or a web script's own
  load inside a function), after its check of the stack left
  (`loader/headroom.rs`), since the first call makes the ops' fast calls
  again and ends the process when that fails for want of stack; nothing
  calls `op_lazy_load_esm`. The runtime's tests start from a snapshot too,
  in child processes, as `cargo xtask build --verify` runs them;
  `snapshot.rs`'s module doc (§A start from the snapshot) has the rule and
  the tests.
- No snapshot is made of ops eval's refusals can't land on:
  `snapshot::make_snapshot` fails when a refused op's function shares its
  address with another op's (`snapshot.rs`'s module doc has why).
- `gro_runtime` reads no environment variable but the `phases` feature's
  `GRO_PHASES_FILE`, the `prices` feature's `GRO_PRICES_OFF`, and the `testing` feature's
  `GRO_TESTING_CODE_CACHE` and `GRO_TESTING_SCRIPT_CACHE_ENGINE` (`lib.rs`'s
  module doc, which also names the vendored `deno_core`'s own diagnostic
  reads, which eval clears and a run in the run's box removes, with the
  temporary and `XDG_*` directories pointed into its private directory).
  What a run takes from the process, the binary
  reads once as the run starts and hands in through `RuntimeOptions`, as
  `gro_cli/src/run.rs`'s module doc lists (§What a run is handed). The
  `phases` and `prices` features (on `gro_cli`, enabling `gro_runtime`'s) and
  `gro_runtime`'s `testing` feature, which only tests enable, are off in the binary that ships; without them
  nothing reads the variables.
- A run's or an eval's runtime is handed back when it's over
  (`SpentRuntime`), and every command exits through `end` in
  `crates/gro_cli/src/main.rs` but for eval's out-of-memory backstop. A host
  module that buffers stdout or stderr must have it written before the
  runtime is handed back and before `exit` calls the embedder's step
  (`lib.rs`'s module doc). None does: the console and the stdout and
  stderr host modules write inline and unbuffered through one path per
  descriptor, std's line buffer bypassed (`host/stdio.rs`'s module doc).
- `gro_runtime` ends its embedder's process itself in two places only
  (`lib.rs`'s module doc), beside the signal handler a run that grants a
  program installs at its first launch, which ends the process by the
  signal; such a run needs the process made ready first
  (`RuntimeOptions::spawn_env`), which for a command of Gro's is the box's
  own steps. A program's `exit` calls the step the embedder
  gave (`RuntimeOptions::exit_step`; `host/exit.rs` has why), and a run that
  grants `exit` without one fails before it starts. The binary's step is
  `run::exit_now`, and `run::exit_code` is the one place a run's exit code
  is decided. A refusal by rule, or for a grant a handle lacks, fails the
  run caught or not, recorded, with the grant that would have allowed it
  where one would (`loader/refused.rs`), from which the binary prints its hints. No in-process
  test grants a step that returns.
- A change to eval's seccomp allowlist reruns the census
  ([below](#evals-seccomp-allowlist)).
- The run's seccomp denylist (`confine/seccomp/denylist.rs`) classifies
  every `x86_64` call number, each family with its reason, and refuses
  every number above the highest classified; its tests hold the table to
  the kernel headers on the build machine, so a header that names a new
  call fails them until the table classifies it.

## Tests

Confined eval runs only from a snapshot build, so
`crates/gro_cli/tests/eval/`'s tests that evaluate are ignored in a plain
`cargo test` and run from `cargo xtask build --verify`, beside
`tests/confine.rs` (no libtest harness, whose threads would refuse the box).
They need Landlock ABI 6 and fail below it, naming the kernel's ABI, and
the case of an unset `TZ` needs unprivileged user and mount namespaces,
failing where the host refuses them, as `--verify`'s off-build-tree run does.
`tests/run_box/`, harness off too, takes the run's box's steps in a
child and reads it from inside and from outside: its cases run in any
build, but those that start V8 under the box, which need a snapshot.
They need Landlock ABI 6, and expect the network form the host's settings
give (the run's own namespace unless user namespaces are restricted), or
the host's network where a seccomp filter from outside the test refuses
`unshare`; a count of seccomp filters is held relative to the test
process's own (`support::own_filters`), which a container's adds to.
`tests/boxed_launch.rs`, harness off, launches in programs' boxes from
inside the run's, in a child, with `gro_runtime`'s `testing` feature
observing each launch's steps, so its cases signal a launch's threads
between two of them and herd launches under signals from outside; it
needs Landlock ABI 6, and `python3` for the seccomp filter that stands in
for a kernel refusing the hand-off.
A command of Gro's runs on gro only from a snapshot build, in its
box, so `tests/verb.rs`'s runs, `tests/verb_box/`, which attacks each
wall from inside a boxed `gro gen` and holds the refusals before the box
and the floor's fallback, and `tests/verb_differential.rs`, which holds
commands' output to the Node gro's
(`tests/fixtures/verb_differential/expected.json`, which `node oracle.js
--write` there regenerates under Node) but for the declared differences
each case names, run from `--verify`, ignored in a plain `cargo test`;
they need Landlock ABI 6, `python3`, the checkout's `node_modules`, and a
`node` on `PATH` that is no version manager's shim. `gro run` runs in its
box only from a snapshot build too, and from a plain one is refused but
under `GRO_FALLBACK=all`, which runs it in no box, after a note:
`tests/run_boxed.rs` holds its box from inside, run from `--verify` but
for the cases decided before the box, and the other suites that run `gro
run` run in both builds, a plain build's case taking the fallback
(`support::take_build_fallback`) and its note dropped from what they read
(`support::without_unboxed_note`), a case about the
realm's own rules where the box changes what it measures (a temporary
directory, a descriptor counted from outside) ignored in the snapshot
build.
`tests/escape/`, the escape suite, attacks what the docs say the box and the
link-time check hold from each place code runs, with the same rules on
what it needs: its kernel rows run from `--verify`, and their controls outside
the box, with the import rows, in both builds. A row that stops holding
is a bug in gro until it's shown to be one in the suite, and a row that gets
through quotes the sentence of `src/docs/` that states it.
The static imports and re-exports Gro reads of a module before it runs
are held to the module requests V8 makes of it (an `import()` V8 requests
only when it runs, so its half rests on the loader's refusal), and their
reads to a deadline and a clean refusal past tsv's depth limits on a
load's stack, by `gro_runtime`'s
`loader/tests/v8_requests.rs`: over Gro's own `src/` in every
`cargo test`, and over a corpora checkout's collections and installed
packages in an ignored test run by hand, with `GRO_TEST_CORPORA` naming the
checkout, since CI has none; run it whenever the `tsv_ts` or `v8`
dependency is upgraded, since the agreement changes only with tsv's parse,
V8's, or `loading_records`. tsv's `fuzz:packages` mutates the same
packages' code against the strip's own invariants.
`--verify` names each of `gro_cli`'s integration tests with the features it
runs under (`INTEGRATION_TESTS` in `crates/xtask/src/snapshot.rs`), and an
xtask unit test fails on a file of `crates/gro_cli/tests/` no run names.
The tests that run `fgro` run the one `cargo test` builds for them
(`CARGO_BIN_EXE_fgro`, in `tests/support/mod.rs`), with the `testing`
features of `gro_runtime` and `gro_sys` that `gro_cli`'s dev-dependencies
turn on, unlike the binary that ships; under `--verify` that one is built
with the `snapshot` feature, and only the off-build-tree run
(`off_build_tree`) and the escape suite's in-process vantage
(`tests/escape/in_process.rs`, which needs `cc`) check the shipped file itself.
`cargo test -p gro_sys` alone turns on none of `gro_sys`'s features, so it
skips `tests/child.rs`, which requires `child`, and `tests/signal.rs`'s
cases behind `testing` (the hand-off to the main thread among them); a
workspace `cargo test` runs them, where `gro_cli`'s dependencies unify both
features in, and so does `cargo test -p gro_sys --features testing,child`.
`gro_sys`'s tests that close descriptors, clear the environment, cap memory,
lower a limit, enter namespaces, drop capabilities, mark the process not
dumpable, set a umask, or signal run in a child process, harness off, as
does `gro_runtime`'s `tests/denylist.rs`, which installs the run's denylist
and runs `python3` under it for the socket cases std can't make. The
namespace cases need unprivileged user namespaces and fail, naming the
setting, where a kernel restricts them.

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
byte, wherever the checkout is; `fgro` embeds its commit, so a dirty tree
builds other bytes. The version it names is `package.json`'s, which xtask
stamps (Cargo's stays `0.0.0`), its embed is made from `src/lib` and
`package.json`'s peers, all committed, the embed's code cache from the
embed and the snapshot, the scripts' from the snapshot and its residual
scripts, and the peers' from the snapshot and the installed
files `src/peer_cache.json` pins by BLAKE3, so nothing outside the commit
reaches them but bytes the commit names; `check-reproducible` links the
checkout's `node_modules` into its clone.
`cargo xtask check-reproducible` holds it for the release build;
`crates/xtask/src/reproducible.rs` says what it refuses and what it can't
see.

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
(`crates/xtask/src/bench/base.rs`). Only the verb's suite runs a command of
Gro's, so only it reaches the pre-pass, the closure, the box's start, and the
embed's load. Its `workspace`, `genfiles`, and `genfiles_gen` rows start a
program (`git`, for `--workspace`), pricing a program's box and its launch, and
the two `genfiles` rows alone walk an unpinned package's JS (svelte's server
entry) and load genfiles.
To profile by hand (`perf record`, `perf report`, `perf annotate`), build with
`cargo xtask build --profiling` (gro's root `CLAUDE.md`), which makes
`<target>/gro_snapshot/profiling/fgro`.
