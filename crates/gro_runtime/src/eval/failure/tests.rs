use std::io;
use std::path::{Path, PathBuf};

use url::Url;

use super::super::DynamicImport;
use super::super::envelope::access;
use super::*;
use crate::file_id::FileId;
use crate::loader::grant::GrantRefusal;
use crate::loader::graph::Recording;
use crate::loader::graph::{Position, StripFailure};
use crate::resolver::{Origin, Resolution, ResolveErrorKind, Root, Roots, UrlFault};

/// A graph of `/p/main.js` with `failures` recorded, each at its own
/// site and reached as given.
fn graph(failures: &[(&str, Reached, FailureReason)]) -> Graph {
    let entry = Resolution {
        url: Url::parse("file:///p/main.js").unwrap(),
        file_id: FileId {
            dev: 1,
            ino: 1,
            born: None,
        },
        root: Root {
            dir: PathBuf::from("/p"),
            origin: Origin::Project,
        },
        files_consulted: Vec::new(),
    };
    let mut graph = Graph::new(&entry, Roots::new(PathBuf::from("/p")), Recording::Full);
    for (specifier, reached, error) in failures {
        let failure = Failure {
            at: Some(Position { line: 2, column: 8 }),
            reason: error.clone(),
        };
        graph.fail(specifier, Some("file:///p/main.js"), *reached, failure);
    }
    graph
}

const STATIC: Reached = Reached::Import(Reach::Static);
const DYNAMIC: Reached = Reached::Import(Reach::Dynamic);

fn load_kind(error: FailureReason) -> ErrorKind {
    Failed::new(Step::Load, "failed")
        .into_error(&graph(&[("./x.js", STATIC, error)]), Jit::Off)
        .kind
}

/// A load's kind comes from its static failure's variant, never its
/// message: a resolution's is `resolve`, an ungranted builtin's
/// included, a strip refusal, import
/// attributes, a `type` its file doesn't match, or a module past its byte
/// cap `link`, and what only a
/// host bug, a file replaced on disk, a failed read, or a read outside
/// the box causes `internal`, a resolution's included.
#[test]
fn a_load_failure_takes_its_kind_from_the_recorded_failure() {
    let not_found = ResolveErrorKind::NotFound { ts_sibling: None };
    for (error, kind) in [
        (
            FailureReason::Resolve(not_found.clone()),
            ErrorKind::Resolve,
        ),
        (FailureReason::DriverImport, ErrorKind::Resolve),
        (
            FailureReason::NotGranted {
                builtin: &crate::resolver::BUILTINS[0],
                refusal: GrantRefusal::Eval,
            },
            ErrorKind::Resolve,
        ),
        (
            FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::ImporterNoLocalPath)),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Resolve(ResolveErrorKind::ReadReplacedSinceFirstRead(
                "/p/package.json".into(),
            )),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Resolve(ResolveErrorKind::ReadReplacedSinceLookup(
                "/p/package.json".into(),
            )),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Load(LoadFailure::Strip {
                failure: StripFailure::Parse,
                at: None,
            }),
            ErrorKind::Link,
        ),
        (
            FailureReason::Load(LoadFailure::UnsupportedAttribute),
            ErrorKind::Link,
        ),
        (
            FailureReason::Load(LoadFailure::BuiltinAttributes(
                &crate::resolver::BUILTINS[0],
            )),
            ErrorKind::Link,
        ),
        (
            FailureReason::Load(LoadFailure::ModuleType(
                crate::loader::graph::ModuleTypeMismatch::Untyped,
            )),
            ErrorKind::Link,
        ),
        (FailureReason::Load(LoadFailure::TooLarge), ErrorKind::Link),
        (
            FailureReason::Load(LoadFailure::ReplacedSinceLookup),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Load(LoadFailure::Read(io::ErrorKind::PermissionDenied)),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Load(LoadFailure::OutsideBox),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Load(LoadFailure::NeverResolved),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Load(LoadFailure::NoLocalPath),
            ErrorKind::Internal,
        ),
        (
            FailureReason::Load(LoadFailure::Format(not_found)),
            ErrorKind::Internal,
        ),
        (FailureReason::UnknownImporter, ErrorKind::Internal),
    ] {
        assert_eq!(load_kind(error.clone()), kind, "{error:?}");
    }
}

/// With no static failure, a failed load is `link` (a syntax error, a
/// missing export binding), whatever failed dynamically; a failure's
/// site and position are reported.
#[test]
fn a_load_with_no_static_failure_is_link() {
    let dynamic = graph(&[("./y.js", DYNAMIC, FailureReason::DynamicImport)]);
    let error = Failed::new(Step::Load, "SyntaxError").into_error(&dynamic, Jit::Off);
    assert_eq!(
        (error.kind, error.specifier, error.importer, error.at),
        (ErrorKind::Link, None, None, None)
    );
    let error = Failed::new(Step::DriverLoad, "refused").into_error(
        &graph(&[(
            "./x.js",
            STATIC,
            FailureReason::Resolve(ResolveErrorKind::NotFound { ts_sibling: None }),
        )]),
        Jit::Off,
    );
    assert_eq!(error.kind, ErrorKind::Resolve);
    assert_eq!(error.specifier.as_deref(), Some("./x.js"));
    assert_eq!(error.importer.as_deref(), Some("file:///p/main.js"));
    assert_eq!(error.at.as_deref(), Some("file:///p/main.js:2:8"));
}

#[test]
fn every_other_step_has_its_kind() {
    let graph = graph(&[]);
    for (step, kind) in [
        (Step::Start, ErrorKind::Internal),
        (Step::Internal, ErrorKind::Internal),
        (Step::DriverEvaluate, ErrorKind::ModuleThrew),
        (Step::Evaluate, ErrorKind::ModuleThrew),
        (Step::Call, ErrorKind::ModuleThrew),
        (Step::DriverExports, ErrorKind::ExportMissing),
        (Step::Export, ErrorKind::ExportMissing),
        (Step::Serialize, ErrorKind::Serialize),
        (Step::Drain, ErrorKind::LateRejection),
        (Step::Environment, ErrorKind::Environment),
    ] {
        assert_eq!(
            Failed::new(step, "x").into_error(&graph, Jit::Off).kind,
            kind,
            "{step:?}"
        );
    }
}

/// `access.dynamic` lists the refused `import()` calls, not other
/// failures.
#[test]
fn access_lists_the_refused_dynamic_imports() {
    let graph = graph(&[
        ("./b.js", DYNAMIC, FailureReason::DynamicImport),
        ("./a.js", DYNAMIC, FailureReason::DynamicImport),
        ("./c.js", STATIC, FailureReason::DriverImport),
    ]);
    let importer = "file:///p/main.js".to_owned();
    assert_eq!(
        access(&graph).dynamic,
        [
            DynamicImport {
                specifier: "./a.js".to_owned(),
                importer: importer.clone(),
            },
            DynamicImport {
                specifier: "./b.js".to_owned(),
                importer,
            },
        ]
    );
}

/// A graph with a consulted file the run didn't record reading, or with
/// a builtin module recorded, is an `internal` naming it, with no graph;
/// a path no id can name is a `null` graph failing nothing.
#[test]
fn a_host_bug_in_the_dump_is_internal() {
    let cases = [
        (
            DumpError::Unread(PathBuf::from("/p/package.json")),
            format!(
                "the graph names /p/package.json as consulted with no read of it recorded, a \
                 bug in {BINARY_NAME}, so no graph is written"
            ),
        ),
        (
            DumpError::Builtin(Url::parse("builtin:@fuzdev/gro/args.ts").unwrap()),
            format!(
                "the graph records the builtin module builtin:@fuzdev/gro/args.ts, which eval \
                 never imports, a bug in {BINARY_NAME}, so no graph is written"
            ),
        ),
    ];
    for (dump_error, message) in cases {
        let (graph, error) = dumped(Err(dump_error));
        assert!(matches!(graph, GraphField::Unavailable));
        let error = error.unwrap();
        assert_eq!(error.kind, ErrorKind::Internal);
        assert_eq!(error.message, message);
    }
    for dump_error in [
        DumpError::NotUtf8(PathBuf::from("/p")),
        DumpError::NotAPath(Url::parse("data:,x").unwrap()),
    ] {
        let (graph, error) = dumped(Err(dump_error));
        assert!(matches!(graph, GraphField::Unavailable));
        assert!(error.is_none());
    }
}

/// A read outside the box names the path, says how the box is made, and
/// hints at the fix; it is `internal`, not a resolve the code could fix.
#[test]
fn a_read_outside_the_box_names_the_path_and_the_box() {
    let error = breach_error(Path::new("/elsewhere/package.json"));
    assert_eq!(error.kind, ErrorKind::Internal);
    assert!(
        error.message.starts_with(
            "the eval was to read /elsewhere/package.json, which lies outside its box"
        ),
        "{}",
        error.message
    );
    assert!(
        error
            .message
            .contains("linked directly into its node_modules")
    );
    assert!(
        error.message.contains(
            "except a link to a directory with no package.json file of its own, to a \
             directory holding the project or another package's directory"
        ),
        "{}",
        error.message
    );
    assert_eq!(error.hint.as_deref(), Some(BREACH_HINT));
}

/// A heap stopped under a process limit with no room for its cap is
/// `memory`, its message naming the limit in force, the room the heap's
/// cap needs beside the engine (more with the JIT), and the cap.
#[test]
fn a_heap_out_of_reach_names_the_limit_and_the_room() {
    let mut options = super::super::options(Path::new("/p/main.js"), Path::new("/p"));
    options.data_limit = 700 << 20;
    let error = stop_error(Stop::HeapOutOfReach, &options);
    assert_eq!(error.kind, ErrorKind::Memory);
    assert_eq!(
        error.message,
        "the eval's heap stopped growing under the process's data limit of 700 MiB, below \
         the 800 MiB its cap of 512 MiB needs with the engine beside it, and the run was \
         stopped"
    );
    options.jit = Jit::On;
    options.data_limit = 1000 * 1000 * 1000;
    assert_eq!(
        heap_out_of_reach_error(&options, "so the process exited").message,
        "the eval's heap stopped growing under the process's data limit of 1000000000 \
         bytes, below the 1312 MiB its cap of 512 MiB needs with the engine and its JIT's \
         code range beside it, so the process exited"
    );
}
