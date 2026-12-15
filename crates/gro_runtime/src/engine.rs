//! The engine: V8's process-wide setup, apart from any one runtime.
//!
//! V8 takes some settings once per process, before its platform starts or its
//! first isolate exists, and every runtime the process makes shares them.
//! [`EngineOptions`] carries those settings and [`init_engine`] applies them,
//! before the first runtime; [`RuntimeOptions`](crate::RuntimeOptions) carries
//! what each runtime decides for itself.
//!
//! [`init_engine`] returns an [`Engine`], the token every runtime start takes
//! ([`crate::run_main`], [`crate::run_file_unboxed`],
//! [`crate::snapshot::make_snapshot`]). Only
//! [`init_engine`] makes one, so no runtime starts on an engine nobody
//! chose, and the token names the options the engine has and its process's
//! [`Confinement`]: the engine starts only once the process is confined or
//! named unconfined, since V8's worker threads start with it and a box
//! installed after them would leave them outside. [`init_eval_engine`]
//! returns an [`EvalEngine`], the token [`crate::eval::eval`] takes, which
//! only an engine in eval's box has, so no caller can evaluate a module
//! outside the box; [`init_run_engine`] a [`RunEngine`], the token
//! [`crate::run_generated`] takes, which only an engine in the run's box
//! has, so a command of Gro's never runs outside it. An engine in eval's
//! box must run the JIT its box was installed for ([`EvalConfined::jit`]),
//! since a jitless box refuses the executable mappings the JIT makes:
//! [`init_engine`] refuses a disagreement before V8 starts. The run's box
//! polices no executable mapping, so it takes either.
//!
//! Whatever the options, the engine draws V8's entropy from the operating
//! system's random source (`getrandom`), not from V8's own: left alone, V8
//! opens `/dev/urandom` itself and falls back to the clock, without a word,
//! when it can't. In a confined process, whose box may deny
//! `/dev/urandom`, a failed draw stops the process with a message instead
//! of letting V8 fall back to the clock; unconfined, V8's fallback stands,
//! its `/dev/urandom` read first.
//!
//! The order, before `deno_core` initializes V8 in the first
//! `JsRuntime::try_new` (its `setup::init_v8`): the entropy source, which V8
//! reads from platform init on; then V8's flags (the JIT and code generation
//! from strings), which V8 freezes once its platform starts, and to which
//! `deno_core` adds its own without touching these; then the ICU default
//! locale, which each isolate reads when its `Intl` first asks, and the ICU
//! default time zone, which each isolate reads as it starts, so ICU never
//! looks for the host's (`TZ`, `/etc/localtime`). ICU's data is
//! linked into the V8 library (`icu_use_data_file = false` in the `v8` crate's
//! build), and `deno_core` loads data of its own (`set_common_data_77`) only
//! under its `include_icu_data` feature, which this crate doesn't enable, so no
//! data load comes after the locale and the zone are set.

use std::io::Write as _;
use std::sync::OnceLock;

use deno_core::v8;

use crate::confine::run::RunConfined;
use crate::confine::{Confinement, EvalConfined, Jit};

/// The engine's process-wide options. The default is what `gro run` uses:
/// the JIT on, code generation from strings allowed, and ICU's own locale
/// and time zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineOptions {
    /// The ICU default locale every runtime's `Intl` starts from, such as
    /// `en-US`. `None` keeps ICU's own default, which it takes from the
    /// host (`LC_ALL`, then `LC_MESSAGES`, then `LANG`).
    pub locale: Option<&'static str>,
    /// The ICU default time zone every runtime's `Date`, `Intl`, and
    /// `Temporal` start from, by an id ICU knows, such as `UTC`. `None`
    /// keeps ICU's own default, which it takes from the host (`TZ`, then
    /// `/etc/localtime`).
    pub time_zone: Option<&'static str>,
    /// Whether V8's JIT runs. [`Jit::Off`] is V8's `--jitless`: JS runs in
    /// the interpreter alone, with no code compiled at run time, and
    /// `WebAssembly` is absent from every global scope, since it needs the
    /// compilers. In a confined process it must agree with the box's.
    pub jit: Jit,
    /// V8's `--disallow-code-generation-from-strings`: `eval`, the
    /// `Function` constructors (async and generator ones included), and a
    /// string passed to `setTimeout` or `setInterval` throw an `EvalError`.
    pub disallow_code_generation_from_strings: bool,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            locale: None,
            time_zone: None,
            jit: Jit::On,
            disallow_code_generation_from_strings: false,
        }
    }
}

impl EngineOptions {
    /// The V8 flags these options set, as V8 parses them: empty when they
    /// set none.
    pub(crate) fn v8_flags(&self) -> String {
        let mut flags = Vec::new();
        if self.jit == Jit::Off {
            flags.push("--jitless");
        }
        if self.disallow_code_generation_from_strings {
            flags.push("--disallow-code-generation-from-strings");
        }
        flags.join(" ")
    }
}

/// Why [`init_engine`] refused.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The engine was set up already, with other options.
    #[error("the engine is already set up with other options: {0:?}")]
    OptionsConflict(EngineOptions),
    /// The engine was set up already, in a process confined otherwise.
    #[error("the engine is already set up, {}", match .set_up {
        SetUpConfinement::Confined => "confined to another box",
        SetUpConfinement::Unconfined => "unconfined",
    })]
    ConfinementConflict {
        /// How it was set up.
        set_up: SetUpConfinement,
    },
    /// The process's box, eval's, was installed for one JIT choice and the
    /// options make the other: a jitless box would fail the JIT's executable
    /// mappings, and a box for the JIT would allow them to a jitless engine.
    #[error(
        "the box was installed for an engine with the JIT {}, and the engine's options turn it {}",
        if matches!(.box_jit, Jit::On) { "on" } else { "off" },
        if matches!(.box_jit, Jit::On) { "off" } else { "on" }
    )]
    JitConflict {
        /// The JIT the box was installed for.
        box_jit: Jit,
    },
}

/// How an engine already set up was confined, which an
/// [`EngineError::ConfinementConflict`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetUpConfinement {
    /// In a confined process, inside a box other than the one asked for, or
    /// where an unconfined engine was asked for.
    Confined,
    /// Unconfined, where a confined engine was asked for.
    Unconfined,
}

impl SetUpConfinement {
    /// How `confinement` confines an engine.
    const fn of(confinement: &Confinement) -> Self {
        match confinement {
            Confinement::Eval(_) | Confinement::Run(_) => Self::Confined,
            Confinement::Unconfined => Self::Unconfined,
        }
    }
}

/// What the engine was set up with.
#[derive(Debug)]
struct Setup {
    /// Its options.
    options: EngineOptions,
    /// Its process's confinement.
    confinement: Confinement,
}

/// What the engine was set up with. A static because the engine is process
/// state by nature: V8 keeps these settings for the life of the process,
/// whichever runtime asked first.
static ENGINE: OnceLock<Setup> = OnceLock::new();

/// The engine, set up: proof that [`init_engine`] ran in this process, with
/// which options, and how the process is confined. Every runtime start takes
/// one.
#[derive(Debug, Clone, Copy)]
pub struct Engine(&'static Setup);

impl Engine {
    /// The options the engine was set up with.
    #[must_use]
    pub const fn options(self) -> &'static EngineOptions {
        &self.0.options
    }

    /// The process's confinement, as the engine was set up with it.
    #[must_use]
    pub const fn confinement(self) -> &'static Confinement {
        &self.0.confinement
    }
}

/// An [`Engine`] set up in a process held in its box.
///
/// The token [`crate::eval::eval`] takes: made only by
/// [`init_eval_engine`], from an [`EvalConfined`] that only the box's
/// installation makes, so an engine set up unconfined never has one.
#[derive(Debug, Clone, Copy)]
pub struct EvalEngine {
    /// The engine.
    engine: Engine,
    /// The box its process is held in.
    confined: &'static EvalConfined,
}

impl EvalEngine {
    /// The engine, for what any engine's token answers.
    #[must_use]
    pub const fn engine(self) -> Engine {
        self.engine
    }

    /// The box the engine's process is held in.
    #[must_use]
    pub const fn confined(self) -> &'static EvalConfined {
        self.confined
    }
}

/// An [`Engine`] set up in a process held in the run's box.
///
/// The token [`crate::run_generated`] takes: made only by
/// [`init_run_engine`], from a [`RunConfined`] that only the run's box's
/// installation makes, so a command of Gro's never runs its generated entry
/// in a process the box doesn't hold. A guardrail against gro's own bug,
/// held by the compiler; the box itself is the boundary.
#[derive(Debug, Clone, Copy)]
pub struct RunEngine {
    /// The engine.
    engine: Engine,
}

impl RunEngine {
    /// The engine, for what any engine's token answers.
    #[must_use]
    pub const fn engine(self) -> Engine {
        self.engine
    }
}

/// The options of the engine this process set up, if it has.
pub(crate) fn current_options() -> Option<&'static EngineOptions> {
    ENGINE.get().map(|setup| &setup.options)
}

/// [`init_engine`] in a process held in the run's box, `confined`,
/// returning the token only an engine in that box has.
///
/// # Errors
///
/// As [`init_engine`]: the engine was set up already with other options,
/// or confined otherwise (unconfined among them).
pub fn init_run_engine(
    confined: RunConfined,
    options: &EngineOptions,
) -> Result<RunEngine, EngineError> {
    let engine = init_engine(Confinement::Run(confined), options)?;
    match engine.confinement() {
        Confinement::Run(_) => Ok(RunEngine { engine }),
        // `init_engine` returns only an engine confined as asked
        confinement => Err(EngineError::ConfinementConflict {
            set_up: SetUpConfinement::of(confinement),
        }),
    }
}

/// [`init_engine`] in a process held in the box `confined` names, returning
/// the token only a confined engine has.
///
/// # Errors
///
/// As [`init_engine`]: the box was installed for another JIT than
/// `options` make, or the engine was set up already with other options, or
/// confined otherwise (unconfined among them).
pub fn init_eval_engine(
    confined: EvalConfined,
    options: &EngineOptions,
) -> Result<EvalEngine, EngineError> {
    let engine = init_engine(Confinement::Eval(confined), options)?;
    match engine.confinement() {
        Confinement::Eval(confined) => Ok(EvalEngine { engine, confined }),
        // `init_engine` returns only an engine confined as asked
        confinement => Err(EngineError::ConfinementConflict {
            set_up: SetUpConfinement::of(confinement),
        }),
    }
}

/// Sets the engine up with `options` in a process confined as `confinement`
/// says, once per process, before the first runtime starts, and returns the
/// token runtimes start with.
///
/// A second call with equal options and an equal confinement does nothing but
/// return the token again, so callers needn't track whether it ran.
///
/// # Errors
///
/// Returns [`EngineError::JitConflict`], before anything is set up, when
/// `confinement` is eval's box installed for another JIT than `options`
/// make;
/// [`EngineError::OptionsConflict`] when the engine was set up already with
/// options other than `options`; and [`EngineError::ConfinementConflict`]
/// when it was set up confined otherwise.
///
/// # Panics
///
/// When the locale contains a NUL byte, which no locale name does, or ICU
/// knows no time zone by the id.
pub fn init_engine(
    confinement: Confinement,
    options: &EngineOptions,
) -> Result<Engine, EngineError> {
    if let Confinement::Eval(confined) = &confinement
        && confined.jit() != options.jit
    {
        return Err(EngineError::JitConflict {
            box_jit: confined.jit(),
        });
    }
    let mut confinement = Some(confinement);
    let applied = ENGINE.get_or_init(|| {
        // never a default: an engine set up unconfined in a confined process
        // would fail open
        #[expect(
            clippy::expect_used,
            reason = "the closure runs at most once, before anything else takes the confinement"
        )]
        let confinement = confinement
            .take()
            .expect("the confinement is taken once, by the engine's setup");
        apply(options, &confinement);
        Setup {
            options: options.clone(),
            confinement,
        }
    });
    let Some(confinement) = confinement else {
        return Ok(Engine(applied));
    };
    if &applied.options != options {
        Err(EngineError::OptionsConflict(applied.options.clone()))
    } else if applied.confinement != confinement {
        Err(EngineError::ConfinementConflict {
            set_up: SetUpConfinement::of(&applied.confinement),
        })
    } else {
        Ok(Engine(applied))
    }
}

/// Applies `options` to V8 in a process confined as `confinement` says, in
/// the order the module doc gives.
fn apply(options: &EngineOptions, confinement: &Confinement) {
    // each a function item, which V8's binding requires: it stores no pointer
    match confinement {
        Confinement::Eval(_) | Confinement::Run(_) => {
            v8::V8::set_entropy_source(fill_entropy_or_abort);
        }
        Confinement::Unconfined => v8::V8::set_entropy_source(fill_entropy),
    }
    let flags = options.v8_flags();
    if !flags.is_empty() {
        v8::V8::set_flags_from_string(&flags);
    }
    if let Some(locale) = options.locale {
        v8::icu::set_default_locale(locale);
    }
    if let Some(zone) = options.time_zone {
        assert!(
            v8::icu::set_default_time_zone(zone),
            "ICU knows no time zone {zone}"
        );
    }
}

/// V8's entropy source: fills `buffer` from the operating system's random
/// source, returning whether it could. V8 falls back to its own seeding
/// when it couldn't.
fn fill_entropy(buffer: &mut [u8]) -> bool {
    #[cfg(test)]
    tests::ENTROPY_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    getrandom::fill(buffer).is_ok()
}

/// V8's entropy source in a confined process: fills `buffer` as
/// [`fill_entropy`] does, and when it can't, prints why and aborts the
/// process, since V8's fallbacks there are the clock alone.
fn fill_entropy_or_abort(buffer: &mut [u8]) -> bool {
    if fill_entropy(buffer) {
        return true;
    }
    // written ignoring errors: a closed stderr must not panic before the abort
    let _ = writeln!(
        std::io::stderr(),
        "error: the operating system's random source failed, and in a confined process V8's \
         only other source is the clock, so the process stops"
    );
    std::process::abort();
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{EngineError, EngineOptions, init_engine};
    use crate::confine::{BoxRoots, Confinement, EvalConfined, Jit};
    use crate::test_support::TestDir;
    use crate::{STACK_SIZE, run_main};

    /// How many times V8 has asked [`fill_entropy`](super::fill_entropy) in
    /// this process. Only V8 calls it, so a count above zero means V8 has the
    /// source.
    pub(super) static ENTROPY_CALLS: AtomicUsize = AtomicUsize::new(0);

    /// The unit tests share one process and the default engine, so whichever
    /// test sets it up first, a run here has V8 asking the source.
    #[test]
    fn v8_draws_its_entropy_from_the_source() {
        let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
        let dir = TestDir::in_system_temp("entropy");
        let entry: PathBuf = dir.path().join("main.mjs");
        std::fs::write(&entry, "Math.random();\n").unwrap();
        let cwd = dir.path().to_owned();
        let result = std::thread::Builder::new()
            .stack_size(STACK_SIZE)
            .spawn(move || {
                run_main(engine, &crate::test_support::source_options(), &entry, &cwd).result
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(result.is_ok(), "{result:?}");
        assert!(ENTROPY_CALLS.load(Ordering::Relaxed) > 0);
        // the default sets no flag
        assert_eq!(EngineOptions::default().v8_flags(), "");
        // and the source fills, so V8 never falls back to its own seeding
        assert!(super::fill_entropy(&mut [0; 8]));
        // set up with the default options, so equal ones are accepted and
        // others refused
        assert!(init_engine(Confinement::Unconfined, &EngineOptions::default()).is_ok());
        let other = EngineOptions {
            locale: Some("en-US"),
            ..EngineOptions::default()
        };
        assert!(matches!(
            init_engine(Confinement::Unconfined, &other),
            Err(EngineError::OptionsConflict(options)) if options == EngineOptions::default()
        ));
    }

    /// A box and an engine that disagree on the JIT are refused before
    /// anything is set up, either way round, whatever engine the process
    /// has: the check reads no state.
    #[test]
    fn a_box_for_another_jit_is_refused() {
        for (box_jit, jit) in [(Jit::Off, Jit::On), (Jit::On, Jit::Off)] {
            let confined = EvalConfined::for_test(BoxRoots::new(Vec::new()), box_jit);
            let options = EngineOptions {
                jit,
                ..EngineOptions::default()
            };
            let error = init_engine(Confinement::Eval(confined), &options).unwrap_err();
            assert!(
                matches!(error, EngineError::JitConflict { box_jit: found } if found == box_jit),
                "{error:?}"
            );
        }
    }
}
