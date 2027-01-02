//! What gro keeps for a runtime while it lives: one [`RuntimeState`], in a
//! slot of the runtime's isolate, put there where the runtime is made
//! (`runtime.rs`) and never replaced. Its fields are data, or hold cells of
//! their own.
//!
//! Its [`RunState`], the authority and everything the native members hold,
//! is a run's alone. Eval's runtime has none, so a member called there finds
//! no grant to pass its check and no state for its body to reach.
//!
//! `deno_core` keeps state of its own for its ops and `deno_web`'s, the
//! `OpState`, which no other code of gro's reads: what gro needs of it, the
//! queue and the count a later settlement goes by and the store of blobs, is
//! taken once, as the runtime's state is made ([`install`],
//! [`RunState::new`]).
//!
//! The isolate drops the slot as it's disposed, once `rusty_v8` holds it to
//! be gone, so a `v8::Global` here is left to go with V8's heap. A
//! `v8::Weak` must not be: dropped then it frees what V8's callback still
//! points to, and a collection that ends as V8 is torn down would read it.
//! So whoever tears a runtime down has [`release`](RunState::release) drop
//! each first, and a new table of weak references joins it there.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use deno_core::{JsRuntime, V8CrossThreadTaskSpawner};
use deno_web::BlobStoreTrait;

use crate::bootstrap::terminal::StylesOn;
use crate::bootstrap::{Determinism, Instances};
use crate::host::HostData;
use crate::host::abort::SignalState;
use crate::host::blake3::Blake3State;
use crate::host::body::BodiesState;
use crate::host::error_class::ErrorClasses;
use crate::host::exit::ExitState;
use crate::host::fetched::FetchedState;
use crate::host::fs::FsState;
use crate::host::fs::watch::WatchState;
use crate::host::later::LaterState;
use crate::host::native::NativeNamespaces;
use crate::host::net::client::NetState;
use crate::host::stdin::StdinState;
use crate::host::tsv::TsvState;
use crate::loader::RefusalLog;
use crate::web_script::WebScriptSources;
use crate::{Authority, ConsoleOptions};

/// What every runtime has.
pub struct RuntimeState {
    /// How the console prints, and where.
    pub console: ConsoleOptions,
    /// Whether it may read the clock, randomness, and the machine's facts.
    pub determinism: Determinism,
    /// Where it finds the web scripts it loads.
    pub web_scripts: WebScriptSources,
    /// The blobs' parts, the store `deno_web`'s ops use.
    pub blobs: Arc<dyn BlobStoreTrait>,
    /// A run's state, `None` for eval's runtime.
    pub run: Option<RunState>,
}

/// What a run alone has, which the native members read.
pub struct RunState {
    /// What the run is granted, which every member checks first.
    pub authority: Authority,
    /// The data the embedder gave the run.
    pub data: HostData,
    /// The instances of a builtin the authority declares for packages.
    pub instances: Instances,
    /// The run's record of refusals.
    pub refusals: RefusalLog,
    /// The run's error classes.
    pub classes: ErrorClasses,
    /// The namespaces the run's rows have made.
    pub namespaces: NativeNamespaces,
    /// The blake3 module's hashers.
    pub blake3: Blake3State,
    /// The bodies that arrive in pieces.
    pub bodies: BodiesState,
    /// What makes the responses the host fetched.
    pub fetched: FetchedState,
    /// The fs module's roots and open files.
    pub fs: FsState,
    /// The net module's handles and the fetches under way.
    pub net: NetState,
    /// What follows the signals a watch or a `spawn` call was given.
    pub signals: SignalState,
    /// The stdin module's reader.
    pub stdin: StdinState,
    /// The watch module's watchers.
    pub watch: WatchState,
    /// The tsv module's ignore stacks.
    pub tsv: TsvState,
    /// The pending settlements.
    pub later: LaterState,
    /// The exit module's state, for a run that grants it.
    pub exit: Option<ExitState>,
    /// Whether the console sent a stream it's escaped for a color or style,
    /// which can be one it left on ([`RunOutcome::styled`](crate::RunOutcome::styled)).
    pub styled: Cell<bool>,
    /// The styles the console left on, kept only where a message to stderr
    /// resets them
    /// ([`ConsoleOptions::resets_styles`](crate::ConsoleOptions::resets_styles)).
    pub styles_on: Cell<StylesOn>,
}

/// What a run's start gives its [`RunState`], the rest of which starts
/// empty.
pub struct RunParts {
    /// See [`RunState::authority`].
    pub authority: Authority,
    /// See [`RunState::data`].
    pub data: HostData,
    /// See [`RunState::instances`].
    pub instances: Instances,
    /// See [`RunState::refusals`].
    pub refusals: RefusalLog,
    /// See [`RunState::exit`].
    pub exit: Option<ExitState>,
}

/// What a runtime's start gives its [`RuntimeState`].
pub struct RuntimeParts {
    /// See [`RuntimeState::console`].
    pub console: ConsoleOptions,
    /// See [`RuntimeState::determinism`].
    pub determinism: Determinism,
    /// See [`RuntimeState::web_scripts`].
    pub web_scripts: WebScriptSources,
    /// The run's, `None` for eval's runtime.
    pub run: Option<RunParts>,
}

impl RunState {
    /// A run's state on `runtime`, begun with `parts`.
    #[expect(
        clippy::disallowed_methods,
        reason = "a run's later settlements go by deno_core's queue and count"
    )]
    pub fn new(runtime: &JsRuntime, parts: RunParts) -> Self {
        let RunParts {
            authority,
            data,
            instances,
            refusals,
            exit,
        } = parts;
        let state = runtime.op_state();
        let state = state.borrow();
        Self {
            authority,
            data,
            instances,
            refusals,
            classes: ErrorClasses::default(),
            namespaces: NativeNamespaces::default(),
            blake3: Blake3State::default(),
            bodies: BodiesState::default(),
            fetched: FetchedState::default(),
            fs: FsState::default(),
            net: NetState::default(),
            signals: SignalState::default(),
            stdin: StdinState::default(),
            watch: WatchState::default(),
            tsv: TsvState::default(),
            later: LaterState::new(
                state.borrow::<V8CrossThreadTaskSpawner>().clone(),
                state.external_ops_tracker.clone(),
            ),
            exit,
            styled: Cell::new(false),
            styles_on: Cell::default(),
        }
    }

    /// Drops what the run's handles name, a hasher, a body's source, an open
    /// file, a started child, and every weak reference to a handle with it,
    /// while the isolate lives: for a runtime no code runs on again, before
    /// it's torn down. A child still running is killed later, as its task goes
    /// with the event loop's runtime, and so does a pending read's source,
    /// but for one whose result is posted (`later.rs`).
    pub fn release(&self) {
        self.blake3.clear();
        self.bodies.clear();
        self.fs.close_files();
        self.net.clear();
        self.tsv.clear();
        self.watch.clear();
        if let Some(spawn) = &self.data.spawn {
            spawn.release_children();
        }
    }
}

/// Puts the state `parts` begin in `runtime`'s isolate, before anything
/// runs there.
#[expect(
    clippy::disallowed_methods,
    reason = "gro reads the blobs in the store deno_web's ops keep them in"
)]
pub fn install(runtime: &mut JsRuntime, parts: RuntimeParts) {
    let RuntimeParts {
        console,
        determinism,
        web_scripts,
        run,
    } = parts;
    let run = run.map(|run| RunState::new(runtime, run));
    let blobs = Arc::clone(
        runtime
            .op_state()
            .borrow()
            .borrow::<Arc<dyn BlobStoreTrait>>(),
    );
    runtime.v8_isolate().set_slot(Rc::new(RuntimeState {
        console,
        determinism,
        web_scripts,
        blobs,
        run,
    }));
}

/// The state of the runtime whose isolate is `isolate`, held apart from the
/// isolate, so the caller goes on using its scope. `None` for a runtime not
/// started by `runtime.rs`, as the one a snapshot is made in is.
pub fn state_of(isolate: &v8::Isolate) -> Option<Rc<RuntimeState>> {
    isolate.get_slot::<Rc<RuntimeState>>().map(Rc::clone)
}

#[cfg(test)]
pub mod testing;
