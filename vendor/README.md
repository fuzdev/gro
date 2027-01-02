# Vendored crates

Patched copies of published crates. Each `vendor/<name>/` is the crate as
published, extracted unmodified from its checksum-verified `.crate`, plus
gro's patch, kept beside it as `vendor/<name>.patch`: the whole difference,
files gro adds included. The root `Cargo.toml` puts each in place of the
registry crate with `[patch.crates-io]` and excludes it from the workspace, so
gro's lints, formatting, and checks don't reach it (ESLint ignores `vendor/`).
Each patched site carries a one-line `gro patch:` comment in its file's
comment syntax (`// gro patch:` in Rust).

These checks hold the tree to this index:

- `cargo xtask check-rust` (and `check`) downloads each crate's `.crate`
  from `static.crates.io` with `curl`, once, caching it under
  `target/vendor/<sha256>/`, verifies the SHA-256 recorded below, applies the
  patch, and fails unless the result equals the vendored tree, contents and
  executable bits, naming each file that differs
  (`crates/xtask/src/vendor.rs`)
- its unit tests check that every file a patch touches is listed below, that
  every file it modifies carries a marker, and that each tree's markers are
  the ones its patch adds

`cargo xtask vendor-patch`, below, reads the same cache. Offline, seed it
from cargo's registry cache, which holds the same bytes once cargo has
downloaded it (`cargo fetch`, or a build): copy
`~/.cargo/registry/cache/*/<name>-<version>.crate` to
`target/vendor/<sha256>/<name>-<version>.crate`. Either way the file is
checked against the recorded SHA-256, and one that doesn't match is deleted
and downloaded again.

The patch is regenerated from the tree, never edited by hand:

```sh
cargo xtask vendor-patch deno_core
```

It writes `vendor/deno_core.patch` as `git diff` does, with `--- a/<path>`
and `+++ b/<path>` headers relative to the crate's root, the vendored tree
against the extracted `.crate`.

## deno_core

- upstream: `deno_core` 0.414.0, the `.crate` published on crates.io, SHA-256
  `6d4e15856ece38597e21e95e1e4f76e078c01d9e9ea5f20f93c4cdfde8ae8812` (the
  checksum crates.io's index records for it)
- patch: [deno_core.patch](deno_core.patch)
- `LICENSE`, added: the MIT text the crate's file headers name, which the
  published crate doesn't ship

The patch makes a V8 startup snapshot a function of its inputs: the same
sources make the same blob, byte for byte, in every process and checkout.
`cargo xtask build --verify` checks it: the `fgro` that made the snapshot makes
it again, and the two are compared. Each of the patch's other changes is a section below,
after the snapshot's.

Which uncaught error a run reports when several are pending changes only at
a `deno_core` upgrade: [run.md](../src/docs/run.md#the-report)'s
table states it, the cases that differ from Node included, and the upgrade
procedure below names where it lives.

### Hash order in the snapshot

Snapshot serialization wrote several `HashMap`s and `HashSet`s in iteration
order, which is random per process, so the blob changed every run. The patch
sorts first at each site.

- `modules/module_map_data.rs`, `ModuleNameTypeMap::drain`: walks the submaps
  in creation order and each submap's entries by name
- `modules/module_map_data.rs`, `ModuleMapData::serialize_for_snapshotting`:
  sorts `lazy_esm_specifiers` by name, and sorts `loaded_script_results` by
  name before registering them with V8, whose registration order also orders
  V8's part of the blob
- `runtime/snapshot.rs`, `SnapshottedData::encode`: writes `ext_source_maps`
  sorted by key

Reportable upstream: yes, as a reproducible-snapshot fix.

### A freed buffer copied into the snapshot

`JsRuntime::store_js_callbacks` hands JS `ArrayBuffer`s over `ContextState`'s
`tick_info`, `immediate_info`, and `timer_info`, with a no-op deleter since
`ContextState` owns the bytes. `JsRuntimeForSnapshot::snapshot` destroys the
realm, freeing `ContextState`, before V8 creates the blob, so V8 read freed
memory and copied whatever then occupied it into the blob, a use-after-free
read.

- `runtime/jsrealm.rs`, `ContextState`: a new field, `shared_info_buffers`,
  holding those buffers
- `runtime/jsruntime.rs`, `JsRuntime::store_js_callbacks`: keeps each buffer
  in `shared_info_buffers`
- `runtime/jsrealm.rs`, `JsRealmInner::destroy`: detaches the buffers before
  the state is freed

A detached buffer serializes empty, and a runtime started from the snapshot
hands JS fresh buffers as before. In ordinary teardown no JS runs after
`destroy`, so the detach changes nothing but closing the dangling views.

Reportable upstream: yes, as a memory-safety bug.

### No source maps

The binary applies no source maps, as Node doesn't by default: a position names the
code that ran (TypeScript needs none, since the type strip keeps every line and
column). `deno_core` maps locations through a module's inline map wherever it
reads one: a `JsError`'s frames, the call sites a program's
`Error.prepareStackTrace` reads, and a failed import's position.

- `source_map.rs`, `SourceMapper::apply_source_map`: returns `Unchanged`
  first, the one place every mapping goes through
- `source_map.rs`, `SourceMapper::add_source_map_url`: keeps nothing, so a
  bundle's inline map isn't retained for each module that carries one

`ext_source_maps` stays as it is: no extension gro links has one, and the
snapshot carries the same bytes.

Reportable upstream: no, a policy of gro's.

### The call sites' key, public

gro's prepare-stack-trace callback keeps an error's call sites where
`deno_core`'s `JsError` reads its frames from, under `deno_core`'s private
symbol.

- `error.rs`, `call_site_evals_key`: `pub`, was `pub(crate)`

Reportable upstream: yes, for embedders that set their own callback.

### A source-phase import of a synthetic module

A synthetic module (an extension's `synthetic_esm_modules` facade, which
`deno_core` builds from its backing script's exports) has no source, and its
load skipped the check that refuses a source-phase import of a JS
module. `import.source` of one then reached the `expect` that reads the
module's source and panicked, aborting the process.

- `modules/recursive_load.rs`, `RecursiveModuleLoad::register_and_recurse_impl`:
  a source-phase request for a synthetic module is refused with a
  `ReferenceError`, as one for a JS module is, before the module is
  built

Reportable upstream: yes, as a panic reachable from JS.

### An `import()`'s attributes, passed to the loader

`deno_core` parses an `import()`'s attributes, then resolves the call with
none, so a loader never sees them and can't refuse one: gro refuses every
attribute under a key but `type`, and any attribute of a builtin module, as
it does a static import's. A static import's reach the loader already.

- `modules/map/dynamic.rs`, `ModuleMap::load_dynamic_import`: takes the
  call's attributes and resolves with them
- `runtime/bindings.rs`, `host_import_module_with_phase_dynamically_callback`:
  passes the attributes it parsed

Reportable upstream: yes, so a loader sees the attributes of both forms of
import.

### One module per synthetic module's specifier

A load registers a synthetic module it reaches by building one from the
backing script's exports (`load_ext_script` runs the script once and keeps
its result), whether or not a module of that specifier was built already,
and the new one replaced the old under its name. Only an evaluation-phase
`import()` of a module already built is answered from the module map, so
an `import.defer()` of a synthetic module always built another: after
`import(x)`, `import.defer(x)`, `import(x)`, the last import got another
namespace than the first, of the same values. A load whose module another
load built after it began, which a loader that answers in a later turn
allows, built another the same way.

- `modules/map/ext_script.rs`, `ModuleMap::build_synthetic_esm_module`:
  returns the module already registered under the specifier, if there is
  one, before building one

Its other callers looked the module up first already
(`lazy_load_synthetic_esm_module`, the `import()` fast path, and
`try_resolve_synthetic_esm`, from V8's resolve callback), so only a load's
registration (`RecursiveModuleLoad::register_and_recurse_impl`) changes. A
build that fails registers nothing, so the next import runs the backing
script again, as before.

`gro_cli`'s `an_import_defer_between_imports_of_a_builtin_gets_its_one_module`
holds it. An upgrade whose `deno_core` looks the specifier up before
building drops this hunk and keeps the test.

Reportable upstream: yes, as one module per specifier, which the fast path
and the resolve callback keep already.

### The op functions' addresses

A snapshot names an op's function by the first external reference that
holds its address, so two ops whose functions a build merged into one are
written as one, and a start that puts another implementation at one op's
references, as eval does at each op it refuses, runs the other op by it
too. gro checks the addresses when it makes a snapshot
(`crates/gro_runtime/src/snapshot.rs`), and `deno_core` keeps an op's
functions private.

- `runtime/jsruntime.rs`, `JsRuntime::op_function_addresses`, added beside
  `op_names`: each op's name with the address of its slow function and of
  its fast one, when it has one, in the order of the external references,
  as a runtime without op metrics lists them

Reportable upstream: no, a check of gro's own.

### A task posted between the queue's check and its waker's register

The event loop drains the queue a `V8CrossThreadTaskSpawner` posts to with
`V8TaskSpawnerFactory::poll_inner`, which checked the queue's flag first and
registered the event loop's waker after, only when it found nothing. A post
wakes the waker it takes out of its slot, so the slot is empty after a
turn a post woke, and each turn calls `poll_inner` again after running what
it took. A task posted from another thread between that call's check and
its register found no waker and woke nothing: the event loop slept with
the task queued until something else woke it, and a run with nothing else
pending never woke.

- `tasks.rs`, `V8TaskSpawnerFactory::poll_inner`: registers the waker
  first and then checks, the order `AtomicWaker` asks for; the two
  registers after the check are gone

A post after the register finds the waker, and one before the check is
found by it; one between the two wakes the event loop once more than it
needs, which costs a turn. An upgrade whose `poll_inner` registers before
it checks drops this hunk. `gro_runtime`'s
`a_post_after_a_turn_that_ran_every_posted_task_wakes_the_event_loop`
holds it; the ignored stress test races the window itself.

Reportable upstream: yes, as a lost wakeup.

### A JSON module's parse error, named

A JSON module whose text V8's JSON parse refuses failed with V8's
`SyntaxError` as it is, which names a position and never the file, so a
failed static import, `import()`, or `gro gen` named no module to fix.
Node puts the module's path ahead of the message, `<path>: <message>`.

- `modules/map.rs`, `ModuleMap::new_json_module`: on a failed parse,
  rewrites the exception's `message` in place as Node does, through
  `prefix_json_parse_error`, added: the path of a `file:` URL, else the
  module's name as it is, then `: ` and V8's message. The error is the one
  V8 threw, still a `SyntaxError`, and its `stack`, which V8 formats when
  it's first read, begins with the new message

`gro_runtime`'s `a_json_module_that_fails_to_parse_names_its_path` holds it.

Reportable upstream: yes, as an error naming the file it's about.

### An internal specifier, told without a URL parse

`is_internal_module_specifier` parsed the whole name as a URL to read its
scheme, for each module a run registers and, before it read the flags,
for the referrer of each import `ModuleMap::resolve` resolves, so every
import of a run parsed its referrer whole though the answer was `false`
whenever no snapshot was being made and no internal module was loading.

- `modules/map.rs`, `is_internal_module_specifier`: the scheme is the text
  before the name's first `:`, since every name it's given is a serialized
  URL: a module's name is the `ModuleSpecifier` its load resolved to, an
  extension's literal specifier, or a synthetic module's name, and a
  referrer is one of those, a script's name, which gro gives the same way,
  or a name without a `:` (`.`, the empty string), which neither reading
  finds internal. A debug build checks each answer
  against the parse, so every name a debug test run passes holds them
  equal
- `modules/map.rs`, `ModuleMap::is_internal_referrer`: reads
  `will_snapshot` and `loading_internal_modules` first, and the referrer's
  scheme only when one is set; the answer is the same

A name whose scheme a URL parse would normalize (an uppercase letter,
leading spaces) or one no URL parses but whose text before the first `:` is
`ext`, `node`, or `checkin` would read otherwise; no name gro registers or
resolves from is either. `gro_cli`'s debug tests, run by
`cargo xtask build --verify`, hold the two readings equal on every name
they pass.

Reportable upstream: yes, as a URL parse per import.

### An op's error of a class with no builder, named for it

An op's error reaches JS by one of two paths. A slow call's goes through
`buildCustomError`, which calls the builder registered for the error's
class and returned `undefined` when none was, so the op threw `undefined`
and its message was lost. A fast call's is built natively
(`build_js_error_class_exception` in `error.rs`), which falls back to an
`Error` named for the class. Of the io-specific classes `deno_error` gives an io error
by its kind (`BrokenPipe`, `NotFound`, `AlreadyExists`, and the rest), only
`Interrupted` has a builder, and `op_print` returns one: a write to a
stream whose reader is gone raises `BrokenPipe`.

- `00_infra.js`, `buildCustomError`: when no builder made an error, makes
  an `Error` of the message whose own `name`, writable, enumerable, and
  configurable, is the class, as the fast call's path does; the stack and
  additional properties follow as for any other

`gro_runtime`'s
`an_op_s_error_of_a_class_with_no_builder_is_an_error_named_for_it` holds
the two paths equal from either start.

Reportable upstream: yes, as an op's error lost to `undefined`.

### No microtask checkpoint inside a builtin's `import()`

An evaluation-phase `import()` of a synthetic module nothing has evaluated
builds and evaluates it inside the call, and then performed a microtask
checkpoint before it read the evaluation's promise, unless a top-level
evaluation was running. The checkpoint ran every job the importer had
queued, so a `.then` queued just before a first `import()` of a builtin in
a timer had run when the call returned, where Node runs it after.

- `modules/map/ext_script.rs`, `ModuleMap::lazy_load_synthetic_esm_module`:
  no checkpoint at either evaluation, of a cached module or of one just
  built; a promise still pending is an error rather than a read of its
  result, which V8 refuses on a pending promise

The promise is settled when `evaluate` returns: building the module
evaluates it already, and its evaluation steps
(`synthetic_module_evaluation_steps` in `modules/map.rs`) return a promise
resolved with `undefined`, which V8 keeps as the module's. Every synthetic
module gro builds goes through that build, so the cached branch, a module
registered but not evaluated, isn't reached. The lazy ESM paths keep their
checkpoints: gro registers no lazy ESM source.

`gro_cli`'s `a_first_import_of_a_builtin_runs_no_queued_job_inside_the_call`
holds it for every builtin.

Reportable upstream: yes, as run-to-completion broken inside an `import()`
of an extension's module.

### A module's throw over its jobs' rejections, a drain's rejections first

Which error a run reports when a module throws beside its jobs'
rejections, and when a drain's rejections are reported against the next
turn's work, is [run.md](../src/docs/run.md#the-report)'s table.
The sites:

- `runtime/exception_state.rs`: `module_evaluation_rejections`, the reasons
  module evaluations rejected with, cleared in `prepare_to_destroy`, and
  `take_pending_promise_rejections`, which takes the pending rejections
  with each whose reason is the same value (SameValue, so a primitive
  reason may match a job's rejection of an equal value, which prints the
  same) as one of those first, consuming it
- `modules/map/evaluation.rs`, `mod_evaluate`'s `on_rejected`: records the
  reason before rethrowing it, the value the rejection it makes carries
- `runtime/jsruntime.rs`, `dispatch_rejections`, and `ops_builtin_v8.rs`,
  `op_drain_pending_rejections`, the two paths that hand rejections to JS:
  take them through `take_pending_promise_rejections`
- `runtime/jsruntime.rs`, `poll_event_loop_inner`: before the turn's
  foreground tasks, the jobs a call the embedder made since the last turn
  queued are run (eval's driver calls run no checkpoint of their own), then
  the pending rejections are dispatched, unless that drain dispatched an
  exception, which is the turn's error then
  ([below](#a-microtasks-throw-reported-before-the-turns-work))

`gro_cli`'s `a_module_s_throw_is_reported_over_its_jobs_rejections`,
`a_rejection_before_a_module_s_throw_is_reported`, and eval's
`a_module_s_throw_is_module_threw_over_its_jobs_rejections` and
`a_driver_s_rejection_handled_in_its_drain_is_no_failure` hold it.

Reportable upstream: yes, as an unhandled rejection order that differs from
Node's.

### Very many rejections, reported and handled

A turn's rejections were handed to JS as a call's arguments, three for each.
Arguments are on the stack, so at about 40,000 rejections the call threw a
`RangeError`, which was reported in place of the first rejection. And the
pending rejections were a list, which each handler added to a rejected
promise walked whole, so handling many in the turn they were made in took
time by the square of their number.

- `runtime/jsruntime.rs`, `dispatch_rejections`, and `01_core.js`,
  `__handleRejections`: hand them over as one array, whose elements are its
  own, so a read reaches no index accessor of a program's
- `ops_builtin_v8.rs`, `op_drain_pending_rejections`, the other path that
  hands them over: makes its array with its elements. It set each by index,
  which runs a setter of a program's on `Array.prototype`, so one that
  emptied the array hid a rejection and the run exited 0
- `runtime/exception_state.rs`, `pending_promise_rejections`: a map by
  promise, each entry with its place in the order the rejections came, which
  `next_promise_rejection` counts. `track_promise_rejection` adds to it and
  removes from it by promise, and `take_pending_promise_rejections` sorts
  what it takes by place

`gro_cli`'s `the_first_of_very_many_rejections_is_reported` and
`very_many_rejections_handled_in_their_turn_are_no_failure`, and eval's
`the_first_of_very_many_rejections_is_the_error`, hold it, and `gro_cli`'s
`an_index_setter_hides_no_rejection` the array's elements.

Reportable upstream: yes, as an error reported in place of the program's, and
as quadratic time.

### A next tick before a drain's rejections, under a module's throw

gro's bootstrap reports an event listener's throw from `deno_core`'s
next-tick queue; where that report falls against a module's throw and a
drain's rejections, the timer loop's case included, is
[run.md](../src/docs/run.md#the-report)'s table. The sites:

- `runtime/jsruntime.rs`, `poll_event_loop_inner`: at the turn's start, a
  scheduled tick is drained, which runs the ticks and their jobs, else the
  jobs alone are run, before the pending rejections are dispatched
- `runtime/jsruntime.rs`, `drain_next_tick_and_macrotasks`: before the slow
  path runs the ticks, the pending rejections are dispatched when a module
  evaluation rejected (`module_evaluation_rejections` holds its reason)
- `00_infra.js`, `FixedCircularBuffer`'s constructor: the queue's slots get
  no prototype, so a hole's read and write in `push` and `shift` reach no
  index accessor a program put on `Array.prototype` or `Object.prototype`.
  A guardrail against a program's patch of its own realm, not a boundary

`deno_core`'s timer loop (`02_timers.js`'s `runNextTicks` between two
callbacks due in one turn) drains the ticks in JS, without the second
site's dispatch. gro's code queues no tick but the listener's report, so
the two `jsruntime.rs` sites change nothing for a run whose listeners never
throw. `gro_cli`'s
`a_listener_s_throw_is_reported_between_a_module_s_throw_and_rejections`
holds those two,
`a_listener_s_throw_is_reported_over_a_module_s_throw_when_a_timer_is_due_after_it`
the timer loop's order, and
`a_program_s_index_accessor_reaches_no_queued_report` the slots.

Reportable upstream: yes, as Node's order of a next tick, a module's throw,
and an unhandled rejection.

### A deferred import settled in a later turn, deferred

An `import.defer()` evaluates the module's async dependencies first, and
when the promise of their evaluation is settled already, resolves with the
deferred namespace, whose first property access evaluates the module. When
it was still pending, the import waited with the evaluation-phase imports, and their settling asserted
the module evaluated and resolved with its namespace; a deferred module is
only instantiated, so the assertion aborted the process.

- `modules/map/dynamic.rs`, `ModuleMap::dynamic_import_resolve`: a
  defer-phase import, read from its entry in `dynamic_import_map`, resolves
  with the deferred namespace, and only an evaluation-phase import asserts
  the module evaluated

An async dependency that throws rejects the import through
`dynamic_import_reject`, which holds no assertion, as it rejected already.

`gro_cli`'s `an_import_defer_settles_after_its_async_dependency`,
`an_import_defer_settles_after_a_timer_resumes_its_async_dependency`, and
`an_import_defer_rejects_when_its_async_dependency_throws` hold it.

Reportable upstream: yes, as a panic reachable from JS.

### A microtask's throw reported before the turn's work

A `queueMicrotask` callback's throw is reported through
`op_dispatch_exception`, which stores the error and asks V8 to terminate,
a stop V8 acts on at its next stack check. When another job of the same
drain that calls a function follows the callback (a callback, a handler,
an `await`'s continuation), that job's entry acts on the stop, the
checkpoint ends there, and when the checkpoint ran at call depth zero, as
the event loop's own checkpoints do, V8 drops the stop as it returns. The
error stayed stored with no stop left, and the turn ran on to its close
phase's check: the turn's timers ran, and an exception dispatched after,
like a rejection no one handled from the same drain, replaced the stored
error as the turn's error, where Node reports the callback's throw and
runs neither. A drain that runs inside JS, like the timer loop's between
two callbacks due in one turn, hands the stop on to the code that called
it and ends the turn at once.

- `runtime/jsruntime.rs`, `poll_event_loop_inner`: a stored error is the
  turn's error, read as the close phase's check reads it
  (`check_exception_condition`), after each of the turn's drains that
  runs the program's jobs at call depth zero before its close phase:
  after the turn's starting drain, before its rejections are dispatched
  and the turn's foreground tasks run; after the module work
  (`ModuleMap::poll_progress`), whose settled imports' checkpoints run
  their handlers, before the turn's timers and ops run; and after the
  checkpoint that drains the timers' callbacks and the ops' handlers,
  before the turn's ticks and rejections are dispatched
- `runtime/exception_state.rs`, `set_dispatched_exception`: the first
  exception dispatched stays the one reported, as Node's first uncaught
  error ends the process. Code runs to dispatch another only after a stop
  V8 dropped or `deno_core` cancelled, so this holds the report wherever no check above stands
  between the two

When the callback is its drain's last job, the stop is still pending and
these checks report the same error the stop would have ended the turn
with, before any more work. A `TryCatch` at call depth zero that a stop
is acted on under clears it as well when dropped, as a module
operation's does ([below](#no-import-work-after-a-dispatched-exception)).

`gro_cli`'s `a_microtask_s_throw_is_reported_over_its_drain_s_later_work`
holds the three checks: the first by its case whose turn settles a
`WebAssembly.compile` (a foreground task's handler would run), the second
by its case whose `import()` handler arms a timer, and the third only
together with the first exception kept, by its cases whose drain is a
timer's callback's or an op's handler's: after the checkpoint it follows,
no code of the program's runs before the close phase's check, so alone
it changes nothing observable. `gro_cli`'s
`a_microtask_s_throw_is_reported_over_a_listener_s_throw_before_it` holds
the first exception kept: a listener's throw, reported from a tick that
runs after the drain, is dispatched after the callback's.

Reportable upstream: yes, as an uncaught error replaced by a later one,
and the event loop's work run after it.

### No import work after a dispatched exception

A `queueMicrotask` callback's throw is reported through
`op_dispatch_exception`, which stores the error and asks V8 to terminate,
a stop V8 acts on at its next stack check. The event loop reports one a
drain dispatched before its module work
([above](#a-microtasks-throw-reported-before-the-turns-work)), but one a
checkpoint inside the module work dispatches, a settled import's handler
having queued the callback, meets the module work after it. When the
callback is the last job of its drain, instantiating the module an
`import()` loaded acted on the stop under a `TryCatch` at call depth zero,
whose drop cleared it, and V8 hands a termination to that `TryCatch` as
`null`. So the import rejected with `null` and its handlers ran with it, a
`.catch` or a `try` around its `await`; unhandled, the rejection's report
replaced the stored error, `Uncaught (in promise) null`; and evaluating a
module a static `import defer` had linked failed the run with
`deno_core`'s own error, that it can't evaluate a dynamically imported
module once execution is terminated. When another job that calls a
function follows the callback in its drain, that job acts on the stop and
V8 drops it as the checkpoint returns, so no stop is left: the import
loaded, evaluated its module, and ran its handlers as though nothing had
been thrown, and only then was the stored error reported.

- `modules/map/dynamic.rs`: `drain_prepare_dyn_imports`,
  `drain_dyn_imports`, and `evaluate_dyn_imports` take no next item while
  an exception is dispatched, so an exception dispatched in a
  settlement's checkpoint inside the module work stops the work after it;
  what's left stays pending and the check after the module work reports
  the stored error. They read the stored error, not the stop, so they
  hold when a later job dropped the stop too
- `modules/map.rs`, `ModuleMap::instantiate_module`, and
  `modules/map/dynamic.rs`, `drain_dyn_imports`' defer phase, at the
  evaluation of the module's async dependencies: a termination V8 acted
  on there is asked for again before the `TryCatch` drops, so the next
  entry into JS stops, a stop with no error stored, as `gro eval`'s
  timeout and heap cap make, included. Eval refuses every `import()`,
  but its static loads of the driver and the entry instantiate here: a
  load that fails on a stop converts its error through
  `exception_to_err`, which cancels the request and asks again only
  when the isolate is still terminating, the load fails, eval reports
  the stop its limits recorded, and the timeout's watchdog asks for the
  stop again on each tick

An evaluation-phase import of a module already instantiated whose
evaluation acts on a stop (`dynamic_import_module_evaluate`) still fails
the turn with `deno_core`'s error and asks for nothing again: the first
site keeps a dispatched exception from reaching it, and the error ends the
event loop, so none of the program's code runs after it.
`gro_cli`'s
`a_microtask_s_throw_is_reported_over_an_import_started_in_its_drain`
holds the first site's guard in `drain_dyn_imports`, which it fails
without, through its case whose callback a failed import's handler
queues; its cases whose callback runs in the turn's starting drain, the
one where a later job dropped the stop included, are reported by the
check after that drain, before any import work. `gro_runtime`'s
`a_stop_acted_on_by_an_import_s_instantiation_stays_a_stop` holds the
second at `instantiate_module`. The guards in `drain_prepare_dyn_imports` and
`evaluate_dyn_imports` and the defer phase's request are invariants that
nothing observable reaches today: a prepared or evaluated import's item
only settles it, and the checkpoint after acts on a stop still pending,
while one a later job dropped leaves no such item ready in the turn,
since the import still has its load ahead; and a stop asked for before a
defer-phase item is acted on by its instantiation first, while a module a
static `import defer` linked had its async dependencies evaluated with
its importer, so their evaluation here runs no JS.

Reportable upstream: yes, as an import's handlers run after an uncaught
error, and the error reported as `null`.

### No WebAssembly streaming handler

`deno_core` hands V8 a handler for `WebAssembly.compileStreaming` and
`instantiateStreaming` as it makes the isolate, and V8 installs the two only
when there is one. The handler panics when no JS registered a function
through `op_set_wasm_streaming_callback`, and V8 holds a compile's
background job open from the call until its source settles, so one that never
does kept the event loop polling at full CPU.

- `runtime/setup.rs`, where the isolate is made: sets no handler
- `ops_builtin_v8.rs`, `wasm_streaming_callback`: the handler, unused, is
  allowed to be

gro's bootstrap installs its own two over `Response`, so V8's never exist.
The ops the handler's function would call stay registered, called by nothing.

Reportable upstream: yes, as an event loop that spins on a source that never
settles.

### No inspector

`deno_core` carries an inspector, V8's debugger protocol served to DevTools.
gro never turned it on, and its options are read as a runtime runs, so
its code and the protocol's in V8 were linked into the binary for nothing.

- `lib.rs`: no `mod inspector` and none of its `pub use`s
- `runtime/jsruntime.rs`: no `inspector`, `is_main`, `worker_id`, or
  `wait_for_inspector_disconnect_callback` option, no
  `PollEventLoopOptions::wait_for_inspector`, and none of the runtime's state,
  methods, or turns of the event loop for them, the idle mark for V8's
  profiler included, which only a session starts
- `error.rs`, `dispatch_exception`: always terminates, where a session
  evaluating an expression had the exception instead

`inspector.rs` stays as published, compiled by nothing, so the patch reapplies
over an upstream change to it. So do the crate's tests of it
(`runtime/tests/misc.rs`), which no longer compile and which gro never builds.
An upgrade whose kept code uses the inspector fails to compile.

A debugger in gro would drop this part of the patch. It would then need what
`deno_core` leaves to its embedder: a server of the protocol's WebSocket, a
grant to listen, and the flag that sets the `inspector` option.

Reportable upstream: yes, as a feature to build without the inspector.

## deno_web

- upstream: `deno_web` 0.292.0, the `.crate` published on crates.io, SHA-256
  `72f9428fa024ca2d495429ea858cc1c2ffdafc1a776fe0ebe6a238ef3c570720` (the
  checksum crates.io's index records for it)
- patch: [deno_web.patch](deno_web.patch)
- `LICENSE`, added: the MIT text the crate's file headers name, which the
  published crate doesn't ship

### The lazy scripts, declared by the embedder

`deno_core`'s `extension!` declares each lazily loaded script by a path
it builds from `env!("CARGO_MANIFEST_DIR")`, which `--remap-path-prefix`
doesn't rewrite. Vendored, that's the checkout's directory, so the binary
named the path of the checkout it was built in, and builds of one commit
from two checkouts differed.

- `lib.rs`, the `extension!` call: declares no `lazy_loaded_js` and no
  `lazy_loaded_esm`

gro declares the scripts a run can load, by file name
(`gro_runtime::snapshot::DENO_WEB_SCRIPTS`), from the directory the build
names when it runs (`gro_runtime::snapshot::WebScripts`), and a start from
a snapshot declares none, since it reads none from disk. gro loads none of
the lazy ES modules, `locks.js` and `webtransport.js`, so their declaration
goes with no replacement. The snapshot is the same bytes.
`cargo xtask build --verify`'s run with the build tree hidden and
`cargo xtask check-reproducible` hold it.

Reportable upstream: no, a policy of gro's.

### Only the modules gro loads

`deno_web` carries web APIs gro installs no global for: the geometry
classes (`DOMMatrix` and its kin), the stylesheet classes, `ImageData`,
`BroadcastChannel`, `MessageChannel`, and the lock manager. Upstream declares
and links their ops and classes, which no gro runtime registers, and the
geometry module's CSS parsing needs `cssparser`.

- `lib.rs`, the `mod` list: no `broadcast_channel`, `css_stylesheet`,
  `css_value`, `f64`, `geometry`, `image_data`, `locks`, or `message_port`,
  and no `pub use` of `create_css_style_sheet`, `InMemoryBroadcastChannel`, or
  the message ports' names
- `lib.rs`, the `extension!` call: none of those modules' ops or classes,
  no `enable_css_parser_features` or `bc` option, and none of their state
- `Cargo.toml`: no `cssparser` dependency, which only `css_value.rs` and
  `geometry.rs` use

The modules' files stay as published, compiled by nothing, so the patch
reapplies over an upstream change to them. The scripts of these APIs
(`01_broadcast_channel.js`, `16_image_data.js`, `17_geometry.js`,
`18_css_stylesheet.js`) and the others no script gro loads names
(`01_mimesniff.js`, `04_global_interfaces.js`, `10_filereader.js`,
`12_location.js`) stay too, undeclared (the lazy scripts' entry above), as
does `13_message_port.js`, which gro's bootstrap answers for.
An upgrade whose kept code uses a module left out fails to compile, and
one whose loaded script names a script gro doesn't declare fails
`gro_runtime`'s walk of the scripts (`bootstrap/web_scripts.rs`). The
crate's own benches still call `init` with the two options; they're
never built.

Reportable upstream: no, gro's.

### Only the ops gro's scripts read

No script gro loads reads five ops of the modules it keeps. No gro runtime
registers them, and the binary linked each for nothing.

- `lib.rs`: no `op_base64_decode_into`, `op_base64url_decode`,
  `op_base64url_decode_into`, or `op_base64url_encode_from_buffer`, nor
  `base64_decode_into_slice`, which only they call
- `console/mod.rs`: no `mod preview`, whose one op is `op_preview_entries`;
  `preview.rs` stays on disk, compiled by nothing

The crate's own tests of `base64_decode_into_slice`, in `lib.rs`, no longer
compile; they're never built. `gro_runtime`'s tests fail on an op `deno_web`
declares that no script gro loads reads, and on one a script reads that the
runtime doesn't register (`bootstrap/web_scripts.rs`).

Reportable upstream: no, gro's.

### An inspection hook's `seen`, a token

The console hands a value's inspection method
(`Symbol.for('Deno.privateCustomInspect')` or
`Symbol.for('Deno.customInspect')`) its options, and their `seen` was the
stack of objects enclosing the value in what's printed, read back after the
method returned. So a method inside `{handle, child: {spy}}` reached the
handle and everything it held, and could rewrite the stack for the rest of
the print.

- `console/inspect.rs`, `materialize_ctx`: `seen` is a frozen object with
  no prototype and no property a script can name; the stack is under a V8
  private symbol on it (`seen_key`), and the function returns the stack
  with the options
- `console/inspect.rs`, `try_custom_inspect`: empties that stack once the
  method returns or throws (`end_seen`), so a token kept past its method
  stands for nothing; `readback_ctx` is gone
- `console/inspect.rs`, `seen_of`, added: the stack a live token stands
  for, and nothing for any other value
- `console/mod.rs`, `apply_options`: a `seen` option sets the stack only
  through `seen_of`, so a method that hands its options back to `inspect`
  keeps `[Circular]`, and any other value, an array included, is ignored

Every printed byte is the same, `[Circular]` through the web classes' own
methods included. `gro_cli`'s authority rows (`tests/escape/authority.rs`)
hold it.

Reportable upstream: yes, as a method reaching the objects around it.

### The color tables, read-only

A method's options carry `stylize`, which holds the console's color
tables under `Symbol.for('Deno.privateConsoleStylize')`, and a method
could rewrite a table, recoloring every later print.

- `01_console.js`: freezes `styles`, `colors`, and each color's pair once
  they're defined, and the pair of tables `createStylizeWithColor` marks
  its function with (`ObjectFreeze`, taken from the primordials)

Reportable upstream: yes, as one print's code changing another's output.

### A table of a value that can't be iterated

`console.table` makes its rows of what a value's iterator gives, and threw what
the iterator threw: for a `Proxy` around a `Headers`, a `Map`, or a `Set`, for
an object that only inherits from one's prototype, and for an iterator of a
program's own that throws. Node iterates none of these, makes its rows of the
value's own keys, and throws for none.

- `console/mod.rs`, `table_impl`: when iterating throws, the rows are the
  value's own keys', as for a value with no iterator, unless the execution is
  being terminated

`gro_cli`'s `a_table_of_what_cant_be_iterated_is_its_own_keys` holds it.

Reportable upstream: yes, as a print that throws.

### No `Deno.cwd`

`getCwd`, which colored error stacks read to mark the working directory,
called `globalThis.Deno.cwd`. gro has no `Deno` global, so it was a
program's when there was one.

- `01_console.js`, `getCwd`: returns `undefined`

Reportable upstream: no, gro's.

### An invalid URL's error, without the URL

`new URL(text, base)` and the `href` setter put the text and the base in the
message of the `TypeError` they throw for a URL that isn't one. Either can hold
a credential, in its user info or its query, and an error is what a program
logs.

- `00_url.js`, `getSerialization`: the message is `Invalid URL`

`gro_cli`'s `an_invalid_url_s_error_prints_none_of_it` holds it.

Reportable upstream: yes, as a credential printed by an error. Node's message
is the same, though its error keeps both as properties.

### A long query's `searchParams`

Setting a URL's `search` or `href` replaces the list its `searchParams`
holds, if that was read before, by a splice the new parameters were spread
into. Arguments are on the stack, so a query of about 120,000 parameters
threw a `RangeError` there, once the URL itself was set: `href`'s setter threw
it, and `search`'s caught it, and either way `searchParams` went on holding
the old query beside the new URL.

- `00_url.js`, `URL`'s `#updateSearchParams`: empties the list and pushes each
  parameter, the list still the one object, which a `forEach` under way reads

`gro_cli`'s `a_long_query_reaches_a_url_s_search_params` holds it.

Reportable upstream: yes, as a URL and its `searchParams` that disagree.

### The streams' read request, exported

A reader's `read()` resolves a promise with a plain `{value, done}`, whose
`then` a program's `Object.prototype.then` supplies, so whatever reads a
stream through it can be handed other bytes. The streams' own reads take a
read request instead, whose steps are called with each chunk, and
`readableStreamCollectIntoUint8Array`, the exported read made of them,
resolves with the bytes, which have the same `then`.

- `06_streams.js`, its exports: `readableStreamDefaultReaderRead`, which
  gro's `Response` reads a stream's body by
  (`gro_runtime`'s `js/fetch_classes.js`)

Reportable upstream: yes, as its own `Response` can't pass WPT's
`response-stream-with-broken-then` without it.

### A byte stream's pending `read(view)`s, exported

Whoever makes a byte stream and closes it has to answer a `read(view)` that's
left, with no bytes. The standard's steps for it ("close" a `ReadableStream`)
ask whether any is left, and one whose reader was released can be: it stays
ahead of the next reader's, which waits behind it for good. The exports told
only of a reader's own.

- `06_streams.js`, its exports: `_pendingPullIntos`, the key of a
  controller's list of them, which gro's bodies are closed by
  (`gro_runtime`'s `js/fetch_classes.js`)

`gro_runtime`'s `a_byob_read_after_a_released_one_finds_the_end`
(`runtime/tests/fetched.rs`) holds it.

Reportable upstream: no, since its own streams don't need it.

### A stream's close, before its reads end

Closing a stream ran the close steps of its reader's pending reads, then
resolved the reader's `closed`. A program's code can run in those steps, by
the `then` a read's `{value, done}` inherits, and one that released the
reader there replaced the promise first, so a `closed` read earlier never
settled. The standard resolves `closed` first, as Node and Bun do.

- `06_streams.js`, `readableStreamClose`: resolves `closed` ahead of the
  close steps, so its handlers run before those of the pending read

`gro_cli`'s `a_stream_reader_s_release_is_nodes_but_where_it_says` holds it.

Reportable upstream: yes.

### Pending `read(view)`s, all filled before any settles

A byte stream whose chunk filled several pending `read(view)`s settled each
as it filled it, and a program's code can run in a settle, by the `then` a
read's `{value, done}` inherits. It ran with the next read half handled, so
one that read `controller.byobRequest` there made the call that settled them
throw an internal `AssertionError` and left the next read waiting, and one
that released the reader as a closed stream's last read settled made that
call throw too. The standard fills every one first and settles them after,
which this ports.

- `06_streams.js`,
  `readableByteStreamControllerProcessPullIntoDescriptorsUsingQueue`:
  returns the descriptors it filled, where it committed each
- `06_streams.js`, `readableByteStreamControllerCommitPullIntoDescriptors`,
  added: commits a list of them, for the callers to call after
- `06_streams.js`, `readableByteStreamControllerEnqueue`,
  `readableByteStreamControllerRespondInReadableState`, and
  `readableByteStreamControllerRespondInClosedState`: commit once all are
  filled, or, of a closed stream, taken
- `06_streams.js`,
  `readableByteStreamControllerFillPullIntoDescriptorFromQueue`: copies by
  the primordial, so no `set` a program put on `%TypedArray%.prototype` runs
  between two fills

The standard asserts, as it settles each, that the stream hasn't errored and
the reader still has a read waiting. Code in the first one's settle that
errors the stream, cancels it, or releases the reader breaks that for the
next, so the call throws an `AssertionError`, as Node's throws an internal
error of its own. Code there that enqueues more, with another read waiting,
settles the next read with the new bytes, ahead of those already filled for
it, and code that closes the stream, with no byte left in it, has the next
read give its bytes with `done` true, both as on Node. `gro_cli`'s
`reads_into_views_settle_as_nodes_do_whatever_their_then_does` holds each.

Reportable upstream: yes.

### A reader's release, with no error nobody reads

Releasing a reader made two errors, the one its `closed` rejects with and
the one its pending reads do, whether or not anything had read `closed` or
a read was pending. Making an error captures a stack, most of what a short
`for await` over a stream cost.

- `06_streams.js`, `Deferred`: `taken`, whether its promise was ever read
- `06_streams.js`, `readableStreamReaderGenericRelease`: a `closed` that
  was read is rejected as before, by `rejectClosedPromiseAsReleased`, the
  same lines moved out. One that wasn't, or that the release replaces, is a
  `ReleasedClosedPromise`, which makes its promise and its error when it's
  first read, and keeps the promise only once it's rejected, so a read cut
  short of stack is made again. Closing or erroring the stream leaves it
  as it is, which a release cut short of stack can come to
- `06_streams.js`, `readableStreamDefaultReaderRelease` and
  `readableStreamBYOBReaderRelease`: make no error when no read is pending

A program sees one difference: the `stack` of an error made by a read of
`closed` names that read, not the release. `gro_cli`'s
`a_stream_reader_s_release_is_nodes_but_where_it_says` holds what a release
does, and `a_reader_s_release_cut_short_of_stack_leaves_it_working` one that
runs out of stack.

Reportable upstream: yes.

### A reader's `closed`, on a stream of what arrives by itself

A byte stream pulls only for a pending read, so one whose source fails or
ends with none pending never settled its reader's `closed`: nothing asked the
source, and nothing said that something waited. gro's stream of a fetched
body asks to have a chunk pulled ahead from when `closed` is read, and to
hear whether anything waits on a pull, since the host's read holds the run
open. A program's own streams ask for neither.

- `06_streams.js`, `streamWaits`, `readableByteStreamWatchWaits`,
  `readableByteStreamWaitsChanged`, `readableByteStreamWatchBranches`,
  `readableStreamReaderWatchClosed`, and `readableByteStreamUnwatchClosed`,
  added: the streams whose maker asked, in a `WeakMap` no program reaches,
  each with its maker's callback. A watched stream has a high-water mark of 1
  where it had 0, so the standard's own steps keep one chunk in its queue, one
  pull at a time. The second is exported, which `gro_runtime`'s
  `js/fetch_classes.js` calls
- `06_streams.js`, the `closed` getters of both readers, which begin it, and
  `readableStreamReaderGenericRelease`, which ends it and, whether or not
  `closed` was read, tells the maker that nothing waits
- `06_streams.js`, `readableByteStreamControllerCallPullIfNeeded` and
  `readableByteStreamControllerPullInto`: tell the maker when a read joins a
  pull under way, which the reader before it may have let go of
- `06_streams.js`, `readableByteStreamTee`: the branches of such a stream are
  watched as it is, and it's waited on while the tee's read of it is pending
  and either branch is
- `06_streams.js`, `createReaderInspectProxy`, added, and both readers'
  `Deno.privateCustomInspect`: a print reads `closed` and begins nothing

`gro_runtime`'s `runtime/tests/fetched.rs` holds each, in its tests of
`closed`.

Reportable upstream: the failure is, since a fetched body of its own does the
same. The patch is gro's.

### A signal followed, without the realm's prototypes

What ends by a program's signal follows it: a signal of its own, made by
`createDependentAbortSignal`, with a step added to it by `[add]`. Both read
what a program can replace: `[add]` and the `aborted` it asks are found on
`AbortSignal.prototype`, and the list of signals is copied by a push, which a
setter on `Array.prototype` is handed the signal by. So one package could take
the signal another gives a host module, or keep it from ending anything.

- `03_abort_signal.js`, `followAbortSignals`, added:
  `createDependentAbortSignal` past its conversion of the list, which calls it
- `03_abort_signal.js`, `addAbortSteps`, added: what `[add]` does, as a function
- `03_abort_signal.js`, its exports: both, which fetch's requests and bodies,
  `watch.dir`, and a `spawn` call follow a signal by (`gro_runtime`'s `js/fetch_classes.js`)

An abort itself still runs `AbortSignal.prototype`'s own steps, as the
program's call it is. So does making a follower run what a program put as
`AbortSignal`'s parent class. A package that patches either, or puts a
setter on `Array.prototype`, which an abort's own list is pushed through, can
still take or stop another's signal: this is a guardrail. `gro_cli`'s
`every_builtin_is_the_same_in_a_patched_realm_and_uses_none_of_it`
(`tests/host/patched.rs`) holds it.

Reportable upstream: no, since its own APIs find `[add]` the same way.

### Functions compiled with their scripts

V8 compiles a function the first time it's called unless it's a function
expression in parentheses, which it compiles with the function or script around it.
gro's snapshot holds the bytecode of what ran while it was made, so a
function a start or a first print calls is compiled there by being called,
but deno_web's that read the clock would write the build's clock into the
snapshot, and the console's print can't run while a snapshot is made,
since the `ConsoleWrap` it makes is a cppgc object. Each run compiled them
instead: `setTimeOrigin` at every start, `now` at the first
`performance.now()`, which Gro's commands call, and the console's `log` and
`#getWrap` at the first print.

- `15_performance.js`, `setTimeOrigin` and `now`: function expressions in
  parentheses, bound by `const`, where they were declarations; nothing
  calls either before its line
- `01_console.js`, `Console`'s `log` and `#getWrap`: arrows in
  parentheses, so V8 compiles them when the console is made; `#getWrap` is
  a private field holding the arrow, where it was a private method, the
  same `this.#getWrap()` for each caller

The snapshot holds their bytecode and no time: no clock is read while it's
made. `gro_runtime`'s start still sets the time origin per process, which
`gro_cli`'s `time_origin_is_per_process` holds, and
`cargo xtask build --verify` that the snapshot is the same bytes when made
again.

Reportable upstream: no, it's for gro's snapshot.

## Upgrading a vendored crate

1. Bump the version in the root `Cargo.toml`. `deno_core`, `deno_web`, and
   `deno_webidl` are one release line and move together, so upgrading either
   vendored crate re-vendors both by the steps below. For `deno_core`, move
   the `v8` pin with it when the new version needs another `v8`: its `v8`
   dependency is the `deno_v8` crate, a wrapper that re-exports `v8`, and
   the V8 archive's pin moves too (`crates/xtask/src/v8_archive.rs`, and in
   `.cargo/config.toml` both the `RUSTY_V8_ARCHIVE` path and the
   `RUSTY_V8_ARCHIVE_SHA256` line). Then `cargo update -p <name>` each crate
   whose version moved.
   With the old copy still patched in, cargo warns the patch is unused and
   locks the registry crate at the index's checksum; `cargo fetch` then
   downloads the new `.crate`s and verifies each against it.
2. Record the new `.crate`'s SHA-256 above (`sha256sum` of
   `~/.cargo/registry/cache/*/<name>-<version>.crate`, which equals the
   `checksum` cargo wrote to `Cargo.lock`).
3. Replace `vendor/<name>/` with that `.crate` extracted (a gzipped tarball),
   then reapply the patch in it (`patch -p1 -i ../<name>.patch`), adapting
   each site, dropping any part upstream has fixed, and updating the entries
   above.
4. `cargo update -p <name> --offline` points `Cargo.lock` back at the path.
   Until it does, every `cargo xtask` fails: the alias passes `--locked`,
   and the lock names the registry crate the patch now replaces.
5. `cargo xtask vendor-patch <name>` regenerates the patch from the tree,
   then `cargo xtask check` reruns the vendor check and, in its snapshot
   build, the check that the snapshot reproduces byte for byte.
6. For `deno_core` and `deno_web`, review each op the upgrade adds, removes,
   or renames: the pin in `crates/gro_runtime/tests/`, `op_names.txt`, the ops
   the runtime registers, fails until it matches. An op a script the runtime
   loads reads joins `bootstrap::WEB_OPS` (a class, `WEB_CLASSES`), and one no
   script reads joins the ones the patch leaves out of `deno_web`; the tests
   of `bootstrap/web_scripts.rs` check both against the scripts. An op the
   runtime registers that compiles code, imports, or reads the clock or
   randomness joins `bootstrap::REFUSED_OPS` (eval refuses only registered
   ops).
7. For `deno_core`, check that it still asks the loader's
   `should_load_synthetic_esm` afresh at each site that would build or
   evaluate a synthetic module (the `import()` fast path in
   `modules/map/dynamic.rs`, a load's root and its registration in
   `modules/recursive_load.rs`), keeping no answer: gro answers from the
   stack left at that moment (`crates/gro_runtime/src/loader/headroom.rs`).
   An answer kept from a deep first import would refuse every later import
   of the builtin, which the loader never loads, and one kept from a shallow
   import would build a module short of stack. `gro_cli`'s
   `a_first_import_short_of_stack_is_built_from_the_event_loop` sweeps first
   imports up from near the stack's limit and fails on an import that
   doesn't get the module.
8. For `deno_core`, check what the later form
   (`crates/gro_runtime/src/host/later.rs`) takes from it: the
   `ExternalOpsTracker` in `OpState`, read once as a run's state is made
   (`runtime_state.rs`), whose count keeps the event loop pending
   (`EventLoopPendingState::is_pending`) and keeps a top-level `await`
   from reading as stalled; the `V8CrossThreadTaskSpawner` it puts in each
   runtime's `OpState`; `dispatch_task_spawner`'s drain of that spawner's
   queue, up to three times a poll with a microtask checkpoint after each
   and then a wake; and the patch above that registers the queue's waker
   first.
   `gro_runtime`'s `host::later` tests fail on the first two
   (`a_top_level_await_waits_for_a_later_settlement` on the stalled-await
   check), and
   `a_post_after_a_turn_that_ran_every_posted_task_wakes_the_event_loop`
   fails on the patch's loss. The ignored stress test
   `a_herd_of_threads_posting_at_once_never_leaves_the_event_loop_asleep`
   (`cargo test -p gro_runtime --lib -- --ignored a_herd_of_threads`)
   catches it only by chance, a few rounds in ten thousand.
9. For `deno_core`, check each site that decides which uncaught error a run
   reports when several are pending: in Rust, `poll_event_loop_inner`'s
   turn start and `drain_next_tick_and_macrotasks` (`runtime/jsruntime.rs`),
   and the record of a module evaluation's rejection (`mod_evaluate`'s
   `on_rejected` in `modules/map/evaluation.rs`, and
   `take_pending_promise_rejections` in `runtime/exception_state.rs`); in
   JS, every call of `runNextTicks` (`02_timers.js`'s `processTimers` and
   `listOnTimeout`, and `01_core.js`'s `runImmediates`, which gro never
   reaches, having no `setImmediate`). Then rerun `gro_cli`'s tests of them,
   `cargo test -p gro_cli --test run reports::`,
   `cargo test -p gro_cli --test host imports::`,
   `cargo test -p gro_cli --test run basics::an_import_defer`, and eval's
   `kinds::` and `driver::` from `cargo xtask build --verify`, and hold
   [run.md](../src/docs/run.md#the-report)'s table to what the
   upgraded crate does, each row run on gro and on Node.
