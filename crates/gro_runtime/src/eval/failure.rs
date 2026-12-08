//! How an eval fails: the step that failed, its kind and hint, and the
//! errors the host itself raises.

use std::path::Path;

use deno_core::error::{CoreError, CoreErrorKind, JsError};

use super::dump::{DumpError, GraphDump};
use super::limits::{Stop, format_size, heap_room};
use super::{ErrorKind, EvalError, EvalOptions, GraphField, HEAP_LIMIT, MEMORY_LIMIT};
use crate::BINARY_NAME;
use crate::confine::Jit;
use crate::loader::graph::{
    Failure, FailureReason, FailureSite, Graph, LoadFailure, Reach, Reached,
};
use crate::report::{report, report_js};

/// The graph field of an eval's dump, and the error that fails the eval
/// when only a bug in the host could have made the dump's failure: a
/// consulted file with no read of it recorded, whose graph would name a
/// file with no hash, or a builtin module recorded, which eval never
/// imports and the dump has no shape for. Either fails the eval
/// rather than write a graph partial or none under a value. A path no id
/// can name is the documented `null`, failing nothing.
pub(super) fn dumped(dump: Result<GraphDump, DumpError>) -> (GraphField, Option<EvalError>) {
    match dump {
        Ok(dump) => (GraphField::Dumped(Box::new(dump)), None),
        Err(
            error @ (DumpError::Unread(_)
            | DumpError::Builtin(_)
            | DumpError::Embedded(_)
            | DumpError::Generated(_)),
        ) => (
            GraphField::Unavailable,
            Some(EvalError::new(
                ErrorKind::Internal,
                format!("{error}, a bug in {BINARY_NAME}, so no graph is written"),
            )),
        ),
        Err(DumpError::NotUtf8(_) | DumpError::NotAPath(_)) => (GraphField::Unavailable, None),
    }
}

/// The error of an eval whose loader was asked to read `path`, outside the
/// box: reached through a link the closure doesn't follow, or a
/// `package.json` symlinked out of the box.
pub(super) fn breach_error(path: &Path) -> EvalError {
    let mut error = EvalError::new(
        ErrorKind::Internal,
        format!(
            "the eval was to read {}, which lies outside its box, so it wasn't read: the box \
             is the project root and each package linked directly into its node_modules (or \
             an @scope directory there) from outside it, followed through each one's own \
             node_modules, except a link to a directory with no package.json file of its \
             own, to a directory holding the project or another package's directory, or to \
             one a world-writable directory holds; a link elsewhere (in a nested \
             node_modules, or a subdirectory's own) or a package.json symlinked out of the \
             box reaches past it",
            path.display()
        ),
    );
    error.hint = Some(BREACH_HINT.to_owned());
    error
}

/// The hint for a read outside the box.
const BREACH_HINT: &str = "link the package's own directory directly into the project's \
                           node_modules, not a directory holding the project or another \
                           package, and keep each package.json a file rather than a symlink";

/// The error of a run the host stopped.
pub(super) fn stop_error(stop: Stop, options: &EvalOptions) -> EvalError {
    match stop {
        Stop::Heap => EvalError::new(
            ErrorKind::Heap,
            format!(
                "the eval's heap reached its cap of {}, and the run was stopped",
                format_size(HEAP_LIMIT as u64)
            ),
        ),
        Stop::Memory => EvalError::new(
            ErrorKind::Memory,
            format!(
                "the eval ran out of memory outside the heap's cap: an allocation failed with \
                 the process at its memory cap of {}, or a lower one its caller set, and \
                 the run was stopped",
                format_size(MEMORY_LIMIT)
            ),
        ),
        Stop::HeapOutOfReach => heap_out_of_reach_error(options, "and the run was stopped"),
        Stop::Timeout => {
            let mut error = EvalError::new(
                ErrorKind::Timeout,
                format!(
                    "the eval ran past its timeout of {} ms, and the run was stopped",
                    options.timeout.as_millis()
                ),
            );
            if options.jit == Jit::Off {
                error.hint = Some(TIMEOUT_HINT.to_owned());
            }
            error
        }
    }
}

/// The `memory` error of a heap that stopped growing under a process limit
/// with no room for its cap ([`Stop::HeapOutOfReach`]), naming the limit
/// `options` carry, the room [`heap_room`] gives, and the cap, its message
/// ending with `end`, how the run ended.
pub(super) fn heap_out_of_reach_error(options: &EvalOptions, end: &str) -> EvalError {
    let beside = match options.jit {
        Jit::Off => "the engine",
        Jit::On => "the engine and its JIT's code range",
    };
    EvalError::new(
        ErrorKind::Memory,
        format!(
            "the eval's heap stopped growing under the process's data limit of {}, below the \
             {} its cap of {} needs with {beside} beside it, {end}",
            format_size(options.data_limit),
            format_size(heap_room(options.jit)),
            format_size(HEAP_LIMIT as u64)
        ),
    )
}

/// The error of a confined eval with no startup snapshot, an `internal`.
///
/// Started from source, its runtime would read its extensions' JS from the
/// build tree, outside the box. [`eval`](super::eval) refuses one, and a
/// caller that confines refuses one with this before it confines, whatever
/// the host.
pub fn no_snapshot_error() -> EvalError {
    let mut error = EvalError::new(
        ErrorKind::Internal,
        "a confined eval starts only from a startup snapshot embedded in the binary, and this \
         build has none: started from source, the runtime reads its extensions' JS from the \
         build tree, outside the box",
    );
    error.hint = Some(format!(
        "build {BINARY_NAME} with its snapshot: cargo xtask build"
    ));
    error
}

/// The hint for a `WebAssembly` that isn't defined in a jitless eval.
const WASM_HINT: &str = "eval runs jitless unless asked, and WebAssembly comes only with V8's \
                         JIT: pass --jit to turn it on";

/// The hint for an uncaught `EvalError`.
const CODE_GENERATION_HINT: &str = "eval turns code generation from strings off, with or \
                                    without --jit: eval(), new Function(), and the other \
                                    function constructors throw an EvalError; write the code \
                                    in the module instead";

/// The hint for a jitless eval that timed out.
const TIMEOUT_HINT: &str = "eval runs jitless unless asked, in V8's interpreter alone: \
                            --jit runs compute-heavy code faster, or pass a longer --timeout";

/// The step of an eval, which decides a failure's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// Starting the runtime.
    Start,
    /// Loading and linking the driver.
    DriverLoad,
    /// Evaluating the driver.
    DriverEvaluate,
    /// Reading the driver's exports.
    DriverExports,
    /// Loading and linking the entry's graph.
    Load,
    /// Evaluating the entry's graph.
    Evaluate,
    /// Reading the export, with no driver.
    Export,
    /// Calling the driver's `default`.
    Call,
    /// Serializing the value.
    Serialize,
    /// Draining the event loop, and calling the driver's `after_drain`.
    Drain,
    /// Checking the process's environment, the time zone, before any code
    /// runs.
    Environment,
    /// The host broke an invariant of its own.
    Internal,
}

/// A failed step: which, the message, and where when the serializer says.
#[derive(Debug)]
pub(super) struct Failed {
    /// The step that failed.
    pub(super) step: Step,
    /// What failed.
    pub(super) message: String,
    /// The JS path the serializer refused.
    pub(super) at: Option<String>,
    /// The uncaught JS error, when one failed the step.
    pub(super) thrown: Option<Thrown>,
}

/// An uncaught JS error, as V8 named it: what the hints read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Thrown {
    /// Its `name`, the class for a native error (`EvalError`).
    name: Option<String>,
    /// Its `message`.
    message: Option<String>,
}

impl Failed {
    pub(super) fn new(step: Step, message: impl Into<String>) -> Self {
        Self {
            step,
            message: message.into(),
            at: None,
            thrown: None,
        }
    }

    /// The failure in `step` that `error` reports.
    pub(super) fn core(step: Step, error: &CoreError) -> Self {
        match &*error.0 {
            CoreErrorKind::Js(error) => Self::js(step, error),
            _ => Self::new(step, report(error)),
        }
    }

    /// The failure in `step` of the uncaught JS `error`.
    pub(super) fn js(step: Step, error: &JsError) -> Self {
        let mut failed = Self::new(step, report_js(error));
        failed.thrown = Some(Thrown {
            name: error.name.clone(),
            message: error.message.clone(),
        });
        failed
    }

    /// The envelope's error: the kind from the step and, for a load, the
    /// first failure of the static load in `graph`, with a hint when the
    /// uncaught error has one in an eval with the JIT as `jit` says.
    pub(super) fn into_error(self, graph: &Graph, jit: Jit) -> EvalError {
        let kind = match self.step {
            Step::Start | Step::Internal => ErrorKind::Internal,
            Step::DriverLoad | Step::Load => {
                return load_error(self.message, first_static_failure(graph));
            }
            Step::DriverEvaluate | Step::Evaluate | Step::Call => ErrorKind::ModuleThrew,
            Step::DriverExports | Step::Export => ErrorKind::ExportMissing,
            Step::Serialize => ErrorKind::Serialize,
            Step::Drain => ErrorKind::LateRejection,
            Step::Environment => ErrorKind::Environment,
        };
        let mut error = EvalError::new(kind, self.message);
        error.at = self.at;
        error.hint = self.thrown.as_ref().and_then(|thrown| hint(thrown, jit));
        error
    }
}

/// The hint for an uncaught `thrown` in an eval with the JIT as `jit`
/// says, keyed on V8's class and, for `WebAssembly`, on the one message V8
/// gives an undefined name, the only signal there is.
fn hint(thrown: &Thrown, jit: Jit) -> Option<String> {
    match (thrown.name.as_deref(), thrown.message.as_deref()) {
        // V8 throws an EvalError natively only for code generation refused
        (Some("EvalError"), _) => Some(CODE_GENERATION_HINT.to_owned()),
        (Some("ReferenceError"), Some("WebAssembly is not defined")) if jit == Jit::Off => {
            Some(WASM_HINT.to_owned())
        }
        _ => None,
    }
}

/// The first failure of a static load: a load records at most one, since
/// `deno_core` stops it at the first error and linking resolves nothing
/// again, and a failed driver load ends the eval before the entry's.
fn first_static_failure(graph: &Graph) -> Option<(&FailureSite, &Failure)> {
    let mut statics = graph
        .failures()
        .iter()
        .filter(|(site, _)| site.reached == Reached::Import(Reach::Static))
        .flat_map(|(site, failures)| failures.iter().map(move |failure| (site, failure)));
    let first = statics.next();
    let second = statics.next();
    // the first by site order is the run's own only while there is one
    debug_assert!(second.is_none(), "a run records at most one static failure");
    first
}

/// The error of a failed load, its kind from the first static failure
/// recorded: a resolution's is `resolve`, unless only a host bug causes it;
/// a load's is `link`, unless only a host bug or a file replaced on disk
/// causes it; none is `link`.
fn load_error(message: String, failure: Option<(&FailureSite, &Failure)>) -> EvalError {
    let Some((site, failure)) = failure else {
        return EvalError::new(ErrorKind::Link, message);
    };
    let kind = match &failure.reason {
        FailureReason::Load(
            LoadFailure::NeverResolved
            | LoadFailure::ReplacedSinceLookup
            | LoadFailure::Read(_)
            | LoadFailure::OutsideBox
            | LoadFailure::OutsideGraph
            | LoadFailure::ChangedSinceGraph
            | LoadFailure::ImportsUnread { .. }
            | LoadFailure::NoLocalPath
            | LoadFailure::Format(_),
        )
        | FailureReason::UnknownImporter
        // never static: an `import()` is refused before it loads anything, and
        // eval compiles no code from a string
        | FailureReason::DynamicImport
        | FailureReason::StringCompiledImport => ErrorKind::Internal,
        // a read that failed or changed, a breach, or a host bug, as the entry's are
        FailureReason::Resolve(kind) if !kind.is_refusal() => ErrorKind::Internal,
        FailureReason::Resolve(_)
        | FailureReason::DriverImport
        // a builtin eval doesn't import, which is every one
        | FailureReason::NotGranted { .. } => ErrorKind::Resolve,
        FailureReason::Load(
            LoadFailure::Strip { .. }
            | LoadFailure::UnsupportedAttribute
            | LoadFailure::BuiltinAttributes(_)
            | LoadFailure::ModuleType(_)
            | LoadFailure::TooLarge,
        ) => ErrorKind::Link,
    };
    let at = match &failure.reason {
        // a position in the module stripped
        FailureReason::Load(LoadFailure::Strip { at: Some(at), .. }) => {
            Some(format!("{}:{}:{}", site.specifier, at.line, at.column))
        }
        // the import's position in its importer
        _ => failure.at.and_then(|at| {
            site.importer
                .as_ref()
                .map(|importer| format!("{importer}:{}:{}", at.line, at.column))
        }),
    };
    let mut error = EvalError::new(kind, message);
    error.at = at;
    error.specifier = Some(site.specifier.clone());
    error.importer.clone_from(&site.importer);
    error
}

#[cfg(test)]
mod tests;
