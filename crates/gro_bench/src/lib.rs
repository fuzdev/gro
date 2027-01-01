//! gro's measurement harness: runs workloads under JS runtimes, one fresh
//! process per sample, and records the results.
//!
//! It is independent of the runtime crates, so it measures other runtimes
//! (Node, Deno, Bun) as readily as gro's own.
//!
//! Linux-only, as the `fgro` it measures is: it reads each sample's peak
//! memory as it's reaped and kills a hung runtime's process group through
//! `gro_sys`. Built for another OS the crate fails to compile.
//!
//! - [`suite`]: the declarative input, runtimes × workloads, read from JSON
//! - [`collection`]: a fresh copy of one corpora collection at its pinned
//!   tree, for workloads that run inside the collection's own root
//! - [`project`]: a fresh copy of a committed project, pinned by its files'
//!   hash, with a generated `node_modules`, for workloads that run inside a
//!   project
//! - [`counters`]: counter mode, each sample under `perf stat`
//! - [`phases`]: phases mode, each sample's phase timings from a phases
//!   build of fgro
//! - [`prices`]: a prices suite's price table, what each of the default
//!   runtime's defaults costs
//! - [`check`]: the untimed correctness run's checks of a row's stdout
//! - [`run`]: the process runner, which measures a suite's rows interleaved,
//!   with an A/A noise row, and refuses a run whose artifacts changed
//! - [`budget`]: the suite's size budgets, checked against the sizes measured
//! - [`schedule`]: the interleaved order of a run's samples
//! - [`watchdog`]: the deadline on each process of a runtime a run spawns
//! - [`lock`]: the exclusive lock a run holds on its work directory
//! - [`stats`]: MAD-cleaned statistics
//! - [`git`]: the git reads behind the record, each checkout's state, and
//!   the `git` command inheriting no `GIT_*` variable that xtask's git calls
//!   are built on
//! - [`record`]: the run record, one JSON line per run in an append-only
//!   history
//! - [`summary`]: what a run prints after its samples: the summary, the
//!   gate table, and an A/B's table
//! - [`report`]: a reading of the history, each row's latest record against
//!   its previous and its last attested one
//!
//! `cargo xtask bench <suite.json>` runs a suite and appends its record;
//! `cargo xtask bench report` reads the history.
//!
//! The suites, under `crates/gro_bench/suites/`:
//!
//! - `baseline`: Node (also with its compile cache on), Deno, Bun, and
//!   `fgro` on startup scripts and on `fuz_util`'s TS module graph, cold and
//!   warm (`fgro` has no on-disk cache, so its cold and warm graph rows run
//!   the same command), and `fgro` alone on a first import of a few builtin
//!   modules, which no other runtime has. The graph is `fuz_util`'s
//!   collection in a sibling `corpora` checkout, pinned by that collection's
//!   own tree id, so a corpora commit that leaves `fuz_util` alone keeps the
//!   suite valid. Its workload weights are provisional, and its file holds
//!   `fgro`'s size budgets, which `cargo xtask build --verify` also checks.
//! - `calls`: one operation of a web global in a loop a script (a
//!   `structuredClone`, a `Headers` made or iterated, a `Response` or a stream
//!   read), long enough that the start is a few percent of `fgro`'s
//!   instructions at most, under Node, Deno, Bun, and `fgro`, and `fgro` alone
//!   on a string handed to a builtin module. It has no incumbent row either:
//!   `--counters --base` judges a change to what a row covers, and a wall run
//!   sets it beside the others, start included, which can be much of a row.
//! - `eval`: `fgro eval --driver -` with zap's own driver, read from a sibling
//!   zap checkout (the suite holds no zap code), on a committed fixture
//!   project over zap's recipes and on a sibling `fuz_forge` checkout's
//!   config in place. `fgro` resolves `@fuzdev/zap` as a consumer that
//!   installs it does, by its `gro` export condition, the TypeScript source
//!   in the zap checkout the fixture links. It has no incumbent row: a change
//!   is judged by the perf rule's A/B against its base (`--counters
//!   --base`). In a phases run, `prepass` plus `confine` approximate the box's
//!   own cost.
//! - `prices`: the priced build as `fgro` with every default on and as one
//!   variant per default turned off, on the eval fixture and a config that
//!   declares nothing (`tiny/`), with zap's driver and equal values
//!   (`parity`); see [`prices`].
//! - `verb`: commands of Gro's on gro, `fgro` with no arguments (the
//!   listing) and `fgro -v`, which gro answers natively, running no JS and in
//!   no box, `fgro --v`, which Gro's CLI reads as `-v`, the lightest command
//!   that starts V8 and Gro's embedded library in its kernel box, and
//!   `check --workspace` with its steps off, in its box, beside the Node gro
//!   and judged against it on the first three, both run from the root of a
//!   copy of `fuz_util`'s collection whose `node_modules` is laid out as a
//!   real install's: Gro's peers the commands load, copied from the
//!   checkout's own `node_modules` (an A/B's base rows copy them from the
//!   base's install instead, [`suite::Runtime::packages_from`]), beside
//!   stubs for the breadth of `fuz_util`'s. Two rows run `check` in a committed project shaped like
//!   an app with genfiles (`genfiles/`: `#lib/*` imports, genfiles over a
//!   shared spec module that imports `svelte/server` and `fuz_schema`, one
//!   over a `fuz_util` module, and their outputs committed), its packages
//!   copied from the checkout's `node_modules`, never linked, so they
//!   resolve as installed ones: `genfiles` with the `workspace` row's
//!   flags, where the policy diff's walk of package JS is about half of
//!   the command, and `genfiles_gen` the same with gen on, which loads the
//!   genfiles the walk read (no `vite.config`, so no `svelte-kit sync`). Each
//!   copy is a git repository of its own, for `--workspace`. The Node row is the process the Node gro's launcher
//!   (`gro.js`) spawns, with the flags it
//!   spawns it with: `node --import` the checkout's `dist/src/register.js`
//!   (the launcher imports a `data:` module that registers the same
//!   loader),
//!   `--experimental-import-meta-resolve`, `-C development`, then its
//!   `dist/src/invoke.js`; the launcher's own process, a `node` start of its
//!   own before that one, is left out, so the row flatters Node. The copy
//!   departs from a real install twice: its stubs are all unscoped, where a
//!   real one's packages sit in scopes too, and it installs no
//!   `@fuzdev/gro`, whose `package.json` the verb's pre-pass reads in a real
//!   project. A row's kernel instructions grow with how deep the copy's path
//!   lies, since the kernel walks each module's path a component at a time
//!   when the loader opens it, so they read lower for a project at a
//!   shallower path, and the box's kernel prices are shares of them. In a
//!   phases run, the box's steps are phases of their own (`network`,
//!   `sweep`, `facts`, `plan`, `mounts`, `confine`).
//! - `verb_prices`: the priced build with every
//!   step of the box taken and as one variant per step turned off (the
//!   namespaces, the sweep, the mounts, Landlock, the filter), and with all
//!   of them off (`run_box`), on the verb's workloads that take the box,
//!   `--v` and `check --workspace`; see [`prices`].
//! - `memory`: a data module just under the loader's module cap, generated
//!   into the copy at run time (a project's `generate`), evaluated by
//!   `fgro eval` jitless and with `--jit`, Deno beside; run it under a memory
//!   limit (`systemd-run --user --scope -p MemoryMax=3G -p MemorySwapMax=0`).

#[cfg(not(target_os = "linux"))]
compile_error!("gro_bench is Linux-only: its process calls are gro_sys's, which are Linux's");

pub mod budget;
pub mod check;
pub mod collection;
pub mod counters;
pub mod error;
pub mod git;
pub mod lock;
pub mod phases;
pub mod prices;
pub mod project;
pub mod record;
pub mod report;
pub mod run;
pub mod schedule;
pub mod stats;
pub mod suite;
pub mod summary;
#[cfg(test)]
mod test_support;
pub mod watchdog;
