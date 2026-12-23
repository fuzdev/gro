//! Stripping TypeScript's types in process, and the refusal a failed strip
//! fails the load with: its reason and position as data, and its message.
//! Free of `deno_core` types.

use std::fmt::Write as _;

use tsv_ts::{
    ErrorKind, ErrorReport, Goal, Imports, ImportsOptions, StripError, StripOptions,
    StripRefusedConstruct,
};
use url::Url;

use super::graph::{Position, StripFailure};
use crate::stack::push_file_name;

/// A refused strip: why, where in the source, and the message the load fails
/// with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripRefusal {
    /// Why.
    pub failure: StripFailure,
    /// Where it starts, as a V8 frame prints it (1-based line and UTF-16
    /// column), when tsv reports a point.
    pub at: Option<Position>,
    /// The message: what was wrong, a fix for a refused construct, and the
    /// position, `\n    at <url>:<line>:<column>`, the URL percent-decoded
    /// as a frame's is.
    pub message: String,
}

/// Strips the types from `source`, the TypeScript module at `url`, returning
/// the JS, or the refusal the load fails with.
///
/// The strip recurses with the source's nesting, on the caller's stack, which
/// must hold tsv's contract (`tsv_ts::STACK_SIZE`; see `run_main`). Input
/// past tsv's depth limits fails the load rather than overflowing it.
pub fn strip_module(source: &str, url: &Url) -> Result<String, StripRefusal> {
    // a module goal only: V8 evaluates every module as one, so no script retry
    match tsv_ts::strip_with(source, StripOptions::new().goal(Goal::Module)) {
        Ok(stripped) => Ok(stripped.code),
        Err(error) => Err(strip_refusal(&error, url)),
    }
}

/// Strips the types from `source`, the TypeScript module at `url`, as
/// [`strip_module`] does, and reads its imports in the same parse
/// (`tsv_ts::strip_and_parse_imports_with`, whose code is
/// `tsv_ts::strip_with`'s), returning the JS and the imports, or the
/// refusal the load fails with. [`strip_module`]'s stack contract holds.
pub fn strip_module_with_imports(
    source: &str,
    url: &Url,
) -> Result<(String, Imports), StripRefusal> {
    match tsv_ts::strip_and_parse_imports_with(source, StripOptions::new().goal(Goal::Module)) {
        Ok((stripped, imports)) => Ok((stripped.code, imports)),
        Err(error) => Err(strip_refusal(&error, url)),
    }
}

/// Reads the imports of `source`, the JS module at `url`, as a module, by
/// tsv's TypeScript grammar, which reads every JS module V8 does, returning
/// them, or the refusal the load fails with when tsv can't parse it: a
/// module tsv refuses that V8 would run, past tsv's depth limits among them,
/// loads only from a directory `--allow-read=` names. [`strip_module`]'s
/// stack contract holds.
pub fn js_module_imports(source: &str, url: &Url) -> Result<Imports, StripRefusal> {
    tsv_ts::parse_imports_with(source, ImportsOptions::new().goal(Goal::Module)).map_err(|error| {
        let failure = if error.kind() == ErrorKind::TooDeep {
            StripFailure::TooDeep
        } else {
            StripFailure::Parse
        };
        let report = error.to_report();
        let message = format!(
            "cannot parse the JS for its imports: {}. Fix: add --allow-read= naming the entry's \
             directory, which loads it and what it imports from disk without that parse",
            report
                .as_ref()
                .map_or_else(|| error.to_string(), |report| report.message.clone())
        );
        let Some(ErrorReport { start, .. }) = report else {
            return StripRefusal {
                failure,
                at: None,
                message,
            };
        };
        let at = Position {
            line: start.line,
            column: start.column + 1,
        };
        StripRefusal {
            failure,
            at: Some(at),
            message: message + &position_line(url, at),
        }
    })
}

/// The refusal of a failed strip. Its message is tsv's (a parse error's
/// says it's one, and a depth limit's that it's a limit), a fix for
/// a refusal, and the position as a V8 frame prints it (1-based line and
/// UTF-16 column).
fn strip_refusal(error: &StripError, url: &Url) -> StripRefusal {
    const PARSE_PREFIX: &str = "cannot parse the TypeScript: ";
    const STRIP_PREFIX: &str = "cannot strip the TypeScript: ";
    let (failure, prefix, fix) = match error {
        // a depth limit is a bound on the input, not a verdict on its grammar
        StripError::Parse(parse) if parse.kind() == ErrorKind::TooDeep => {
            (StripFailure::TooDeep, STRIP_PREFIX, None)
        }
        StripError::Parse(_) => (StripFailure::Parse, PARSE_PREFIX, None),
        // the message is the construct's own `cannot strip ...`
        StripError::Refused { construct, .. } => {
            (StripFailure::Unsupported(*construct), "", fix(*construct))
        }
        // a failure a later tsv adds, until it gets an arm: tsv's own report
        // of it, never the caret frame its `{:#}` adds, which no other load
        // error prints
        _ => (StripFailure::Other, STRIP_PREFIX, None),
    };
    // no report, so no `at` line: a source past the 4 GiB cap, or a later
    // failure tsv reports nothing for, printed by its one-line `Display`
    let Some(ErrorReport { message, start, .. }) = error.to_report() else {
        return StripRefusal {
            failure,
            at: None,
            message: format!("{prefix}{error}"),
        };
    };
    let mut message = format!("{prefix}{message}");
    if let Some(Fix { how, erasable }) = fix {
        message.push_str(". Fix: ");
        message.push_str(how);
        if erasable {
            message.push_str(" (TypeScript's erasableSyntaxOnly option reports these)");
        }
    }
    let at = Position {
        line: start.line,
        column: start.column + 1,
    };
    StripRefusal {
        failure,
        at: Some(at),
        message: message + &position_line(url, at),
    }
}

/// The line a refusal's message ends with, naming its position as a V8 frame
/// prints one, `\n    at <url>:<line>:<column>`, the URL percent-decoded
/// ([`push_file_name`]), so a report spells the module as its frames do.
fn position_line(url: &Url, at: Position) -> String {
    let mut line = String::from("\n    at ");
    push_file_name(&mut line, url.as_str());
    write!(line, ":{}:{}", at.line, at.column).unwrap_or_default();
    line
}

/// How to write a refused construct as TypeScript whose types strip away.
#[derive(Debug, Clone, Copy)]
struct Fix {
    /// The rewrite.
    how: &'static str,
    /// Whether TypeScript's `erasableSyntaxOnly` option reports the construct,
    /// so a project can catch the rest of them before running.
    erasable: bool,
}

/// The fix for a refused construct, if gro knows one: a construct a later tsv
/// refuses has none until it gets an arm.
const fn fix(construct: StripRefusedConstruct) -> Option<Fix> {
    let (how, erasable) = match construct {
        StripRefusedConstruct::Enum => (
            "use a union of literal types, or an object with 'as const'",
            true,
        ),
        StripRefusedConstruct::ValueNamespace => ("use the module itself, or a plain object", true),
        StripRefusedConstruct::ParameterProperty => (
            "declare the field in the class body and assign it in the constructor",
            true,
        ),
        StripRefusedConstruct::ImportEquals => ("use an import declaration", true),
        StripRefusedConstruct::ExportEquals => ("use 'export default'", true),
        StripRefusedConstruct::TypeAssertion => ("write the assertion as 'x as T'", false),
        StripRefusedConstruct::AssertionGrouping => {
            ("wrap the assertion in parentheses: '(x as T)'", false)
        }
        _ => return None,
    };
    Some(Fix { how, erasable })
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::{StripFailure, strip_module};

    fn url() -> Url {
        Url::parse("file:///p/a.ts").unwrap()
    }

    fn strip(source: &str) -> Result<String, String> {
        strip_module(source, &url()).map_err(|refusal| refusal.message)
    }

    #[test]
    fn types_blank_in_place() {
        assert_eq!(
            strip("const a: string = 'x';\nexport type T = 1;\nf<T>(a as T);").unwrap(),
            "const a         = 'x';\n                  \nf   (a     );"
        );
    }

    #[test]
    fn source_with_nothing_to_strip_comes_back_unchanged() {
        assert_eq!(
            strip("export const a = 1;\n").unwrap(),
            "export const a = 1;\n"
        );
    }

    #[test]
    fn a_refusal_names_the_construct_its_fix_and_its_position() {
        assert_eq!(
            strip("const a = 1;\n  enum E { A }\n").unwrap_err(),
            "cannot strip an enum. Fix: use a union of literal types, or an object with 'as \
             const' (TypeScript's erasableSyntaxOnly option reports these)\n    at \
             file:///p/a.ts:2:3"
        );
        assert!(
            strip("class C { constructor(private a: number) {} }")
                .unwrap_err()
                .starts_with("cannot strip a parameter property. Fix: declare the field")
        );
    }

    /// The position's URL prints percent-decoded, as a V8 frame's does, in
    /// a strip's refusal and in an import parse's.
    #[test]
    fn a_refusal_s_position_prints_its_url_decoded() {
        let url = Url::parse("file:///p/s%20p%23h%2525/a.ts").unwrap();
        let refusal = strip_module("enum E { A }\n", &url).unwrap_err();
        assert!(
            refusal
                .message
                .ends_with("\n    at file:///p/s p#h%25/a.ts:1:1"),
            "{}",
            refusal.message
        );
        let refusal = super::js_module_imports("let x = ;", &url).unwrap_err();
        assert!(
            refusal
                .message
                .ends_with("\n    at file:///p/s p#h%25/a.ts:1:9"),
            "{}",
            refusal.message
        );
    }

    #[test]
    fn a_parse_error_says_so_and_has_its_position() {
        let message = strip("const a: = 1;").unwrap_err();
        assert!(
            message.starts_with("cannot parse the TypeScript: "),
            "{message}"
        );
        assert!(
            message.ends_with("\n    at file:///p/a.ts:1:10"),
            "{message}"
        );
        assert_eq!(message.lines().count(), 2, "{message}");
    }

    #[test]
    fn a_depth_limit_says_it_is_one_and_has_its_position() {
        let nested = format!("const a = {}1{};", "(".repeat(255), ")".repeat(255));
        let chained = format!("const a = 1{};", " + 1".repeat(7000));
        // input up to the limits needs tsv's stack in a debug build, past the
        // harness's 2 MiB threads
        let (nested, message) =
            tsv_ts::run_with_stack(|| (strip(&nested), strip(&chained))).unwrap();
        assert_eq!(
            nested.unwrap_err(),
            "cannot strip the TypeScript: Nesting exceeds tsv's depth limit of 256 wire levels\n    \
             at file:///p/a.ts:1:266"
        );
        let message = message.unwrap_err();
        assert!(
            message.starts_with(
                "cannot strip the TypeScript: Chain of operators, member accesses, calls, \
                 assertions or type suffixes exceeds tsv's length limit\n    at file:///p/a.ts:1:"
            ),
            "{message}"
        );
        assert_eq!(message.lines().count(), 2, "{message}");
    }

    #[test]
    fn only_erasable_refusals_name_the_option() {
        let message = strip("const a = -x as number ** 2;").unwrap_err();
        assert!(
            message.starts_with("cannot strip ")
                && message.contains("Fix: wrap the assertion in parentheses: '(x as T)'\n"),
            "{message}"
        );
        assert!(!message.contains("erasableSyntaxOnly"), "{message}");
        let message = strip("namespace N { export const a = 1; }").unwrap_err();
        assert_eq!(
            message.matches("erasableSyntaxOnly").count(),
            1,
            "{message}"
        );
    }

    #[test]
    fn columns_count_utf16_units() {
        // the astral character is two UTF-16 units, as V8 counts columns
        assert!(
            strip("const s = '\u{1F600}'; enum E {}")
                .unwrap_err()
                .ends_with(":1:17"),
        );
    }

    #[test]
    fn the_goal_is_a_module() {
        // `with` is a sloppy script's; a module refuses it
        let refusal = strip_module("with (a) {}", &url()).unwrap_err();
        assert_eq!(refusal.failure, StripFailure::Parse, "{}", refusal.message);
    }
}
