//! Building a runtime: its mode, the `deno_core` runtime over a loader, and the
//! bootstrap's per-run steps.

use std::rc::Rc;

use deno_core::JsRuntime;
use gro_v8::ArrayBufferRecord;

use crate::bootstrap::{self, Determinism, Ops, functions};
use crate::code_cache::scripts::{ScriptCaches, ScriptEngine};
use crate::engine;
use crate::host::HostData;
use crate::host::exit::{ExitState, ExitStep};
use crate::loader::Loader;
use crate::phases::{self, Phase};
use crate::prices::{self, EvalDefault};
use crate::report::{report, report_js};
use crate::runtime_state::{RunParts, RuntimeParts, install, state_of};
use crate::snapshot::{StartupSnapshot, WebScripts};
use crate::stack;
use crate::web_script::WebScriptSources;
use crate::{Authority, ConsoleOptions, StartError, eval};

/// What kind of runtime to build: `gro run`'s, or eval's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `gro run`'s: V8's own heap limits, the timers, the clock, and
    /// every op.
    Run,
    /// Eval's: the heap capped at `eval::HEAP_LIMIT`, `Atomics.wait`
    /// refused, the ops in `bootstrap::REFUSED_OPS` and the host functions
    /// `bootstrap::functions` names refused, and `determinism: deny` installed when the runtime starts.
    Eval,
}

/// The runtime of a run or an eval that is over, with the event loop's
/// runtime under it, handed back whole so the embedder decides what its
/// teardown is worth.
///
/// Dropping it tears both down: the isolate is disposed and its heap
/// unmapped, then the event loop's runtime is shut down. That is what an
/// embedder that goes on running wants, so it's what happens unless
/// [`SpentRuntime::forget`] is called, which skips the teardown for a
/// process about to exit: the OS reclaims what the teardown would free, for
/// less. Nothing of the run is kept in it for the embedder to read.
#[must_use = "dropping it tears the runtime down; a process about to exit can `forget` it"]
pub struct SpentRuntime {
    /// The JS runtime, unset only while it is being dropped.
    runtime: Option<JsRuntime>,
    /// The event loop's runtime, which the JS runtime is dropped inside.
    event_loop: tokio::runtime::Runtime,
}

impl SpentRuntime {
    /// The spent `runtime`, which `event_loop` drove.
    pub(crate) const fn new(runtime: JsRuntime, event_loop: tokio::runtime::Runtime) -> Self {
        Self {
            runtime: Some(runtime),
            event_loop,
        }
    }

    /// The exit code the run's program set with `set_exit_code`, if it
    /// did, and if the runtime is a run's.
    pub(crate) fn exit_code(&mut self) -> Option<u8> {
        let state = state_of(self.runtime.as_mut()?.v8_isolate())?;
        state.run.as_ref()?.exit.as_ref()?.code()
    }

    /// Whether the run's console sent a stream it's escaped for a color or
    /// style ([`RunOutcome::styled`](crate::RunOutcome::styled)).
    pub(crate) fn is_styled(&mut self) -> bool {
        self.runtime
            .as_mut()
            .and_then(|runtime| state_of(runtime.v8_isolate()))
            .is_some_and(|state| state.run.as_ref().is_some_and(|run| run.styled.get()))
    }

    /// Leaves the runtime as it is and never tears it down: its memory
    /// and threads stay until the process exits. For a process about to
    /// exit, as `gro` is after a run or an eval; one that goes on running
    /// drops it instead.
    pub const fn forget(self) {
        std::mem::forget(self);
    }
}

impl std::fmt::Debug for SpentRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpentRuntime").finish_non_exhaustive()
    }
}

impl Drop for SpentRuntime {
    fn drop(&mut self) {
        // the JS runtime first, inside the event loop's context, as it was made
        let _context = self.event_loop.enter();
        let Some(mut runtime) = self.runtime.take() else {
            return;
        };
        let state = state_of(runtime.v8_isolate());
        if let Some(run) = state.as_ref().and_then(|state| state.run.as_ref()) {
            run.release();
        }
        // the isolate's slot holds the last of it
        drop(state);
        drop(runtime);
    }
}

/// What `gro run`'s native members read, put in the run's state
/// before anything runs: the run's authority, which every native member
/// and the namespace's function check first, the run's data the members make, and the
/// step `exit` ends the process by. The default grants nothing.
#[derive(Debug, Clone, Default)]
pub struct HostState {
    /// The run's authority.
    pub authority: Authority,
    /// The run's data.
    pub data: HostData,
    /// The step `exit` ends the process by, which a run that grants `exit`
    /// must have.
    pub exit_step: Option<ExitStep>,
}

/// Starts `gro run`'s runtime over `loader` from `snapshot` when there is
/// one, else from the sources with `deno_web`'s read from `web_scripts`
/// ([`crate::RuntimeOptions::web_scripts`]), its native members holding `host` and the loader's record of refusals,
/// and runs the bootstrap's per-run steps with the console as `console`
/// says, returning why either failed. Must run inside a tokio runtime,
/// which `deno_core` drives its event loop with.
///
/// # Errors
///
/// Returns [`StartError::NoExitStep`] for a run that grants `exit` without
/// a step to end the process by, and [`StartError::Runtime`] with the
/// report of what failed when the runtime or its bootstrap fails.
pub fn start_runtime(
    snapshot: Option<StartupSnapshot>,
    web_scripts: Option<WebScripts>,
    console: ConsoleOptions,
    host: HostState,
    loader: Rc<Loader>,
) -> Result<JsRuntime, StartError> {
    let HostState {
        authority,
        data,
        exit_step,
    } = host;
    let exit = match (&authority, exit_step) {
        (Authority::Confined { project, .. }, _) if project.exit.is_none() => None,
        (_, Some(step)) => Some(ExitState::new(step)),
        (_, None) => return Err(StartError::NoExitStep),
    };
    let run = RunParts {
        authority,
        data,
        instances: loader.instances(),
        refusals: loader.refusal_log(),
        exit,
    };
    let runtime = new_runtime(
        snapshot,
        web_scripts,
        loader,
        Mode::Run,
        None,
        console,
        Some(run),
    )
    .map_err(StartError::Runtime)?;
    start(runtime).map_err(StartError::Runtime)
}

/// Starts eval's runtime as [`start_runtime`] starts `gro run`'s, built as
/// [`Mode::Eval`] says, its array buffers allocated by an allocator that
/// records whether its latest allocation failed, returned with the
/// runtime. It takes no authority: the namespace's function and any native member
/// find none, so each refuses.
pub fn start_eval_runtime(
    snapshot: Option<StartupSnapshot>,
    web_scripts: Option<WebScripts>,
    console: ConsoleOptions,
    loader: Rc<Loader>,
) -> Result<(JsRuntime, ArrayBufferRecord), String> {
    let (create_params, record) = gro_v8::record_array_buffers(eval_create_params());
    let runtime = new_runtime(
        snapshot,
        web_scripts,
        loader,
        Mode::Eval,
        Some(create_params),
        console,
        None,
    )?;
    Ok((start(runtime)?, record))
}

/// Runs the bootstrap's per-run steps on `runtime`.
fn start(mut runtime: JsRuntime) -> Result<JsRuntime, String> {
    phases::mark(Phase::Runtime);
    bootstrap::start(&mut runtime).map_err(|error| report_js(&error))?;
    phases::mark(Phase::Bootstrap);
    Ok(runtime)
}

/// The blob of `caches` made for the engine this process set up, empty
/// where it set up none of theirs (`code_cache::scripts`); with the
/// `testing` feature, the one its report's variable names instead.
fn script_cache(caches: ScriptCaches) -> &'static [u8] {
    #[cfg(feature = "testing")]
    if let Some(engine) = crate::code_cache::testing::engine() {
        return caches.get(engine);
    }
    engine::current_options()
        .and_then(ScriptEngine::of)
        .map_or(&[], |engine| caches.get(engine))
}

/// The isolate's parameters for an eval: the heap capped at
/// `eval::HEAP_LIMIT`, and `Atomics.wait` refused.
fn eval_create_params() -> v8::CreateParams {
    let params = v8::Isolate::create_params().allow_atomics_wait(false);
    if prices::off(EvalDefault::HeapCap) {
        params
    } else {
        params.heap_limits(0, eval::HEAP_LIMIT)
    }
}

/// Why a start with no snapshot failed when it was given no web scripts.
const NO_WEB_SCRIPTS: &str = "a start without a snapshot reads deno_web's scripts from disk, \
                              and none was given the directory to read them from";

/// A runtime over `loader` from `snapshot` when there is one, else from
/// the extensions' sources with `deno_web`'s read from `web_scripts`, its
/// isolate built from `create_params` (V8's defaults with none), its extensions as
/// `mode` says, with the instances the loader's authority declares, its
/// console as `console` says and its run state begun with `run`, `None` for
/// eval's, its bootstrap handed the host's functions
/// ([`functions::hand_over`]), before the bootstrap's per-run steps.
fn new_runtime(
    snapshot: Option<StartupSnapshot>,
    web_scripts: Option<WebScripts>,
    loader: Rc<Loader>,
    mode: Mode,
    create_params: Option<v8::CreateParams>,
    console: ConsoleOptions,
    run: Option<RunParts>,
) -> Result<JsRuntime, String> {
    // a start from a snapshot reads no web script from disk. The table is of
    // the scripts no snapshot holds, gro's own among them: a snapshot's own
    // table, made with it, or the one this process makes, once
    let (web_scripts, table) = match (snapshot, web_scripts) {
        (Some(snapshot), _) => (None, snapshot.residual_lazy_js),
        (None, Some(web_scripts)) => {
            web_scripts.check_open()?;
            let table = bootstrap::source_residual_scripts(web_scripts.own());
            (Some(web_scripts), table)
        }
        (None, None) => return Err(NO_WEB_SCRIPTS.to_owned()),
    };
    let ops = if mode == Mode::Eval && !prices::off(EvalDefault::RefuseOps) {
        Ops::Refused
    } else {
        Ops::Kept
    };
    let instances = loader.instances();
    let cache = snapshot.map_or(&[][..], |snapshot| script_cache(snapshot.script_caches));
    loader.hand_script_cache(cache);
    let table = instances.residual(table);
    let mut runtime = JsRuntime::try_new(deno_core::RuntimeOptions {
        module_loader: Some(loader),
        // the same list the snapshot was made from, in the same order, with
        // the run's instances after the rows, which no snapshot holds
        extensions: instances.declared(bootstrap::extensions(ops, web_scripts)),
        startup_snapshot: snapshot.map(|snapshot| snapshot.bytes),
        // for the builtins' backing scripts: a web script is loaded by
        // `web_script`, from the same table
        residual_lazy_js_sources: table,
        // a snapshot holds every op's function already, and each calls this
        // runtime's implementation of its op with this runtime's
        // context: V8 resolves an op's implementation and its context
        // through the external-reference table, which `deno_core` builds
        // from this runtime's ops, a refused op's refusal included. Unset,
        // `deno_core` would make every function again at each start and
        // write it to `Deno.core.ops`, which no code reads: the snapshot's
        // modules hold the functions they took when it was made, so does the
        // bootstrap object a lazy script is called with, a builtin's
        // backing script included, and the start removes `Deno`
        skip_op_registration: snapshot.is_some(),
        create_params,
        ..Default::default()
    })
    .map_err(|error| report(&error))?;
    install(
        &mut runtime,
        RuntimeParts {
            console,
            determinism: if mode == Mode::Eval && !prices::off(EvalDefault::Deny) {
                Determinism::Denied
            } else {
                Determinism::Allowed
            },
            web_scripts: WebScriptSources {
                table,
                files: web_scripts,
                cache,
            },
            run,
        },
    );
    functions::hand_over(&mut runtime, ops)?;
    // the isolate's own settings, never the snapshot's
    stack::install(runtime.v8_isolate());
    Ok(runtime)
}

#[cfg(test)]
mod tests;
