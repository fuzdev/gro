//! The streams beyond the web-platform-tests (`tests/wpt.rs`): what
//! releasing a reader does, and what a program's code can break as a byte
//! stream settles its reads.

use crate::run;
use crate::support::node_lines_but;

/// The lines of `stream_release.txt`, what Node prints for
/// `stream_release.js`, that gro prints otherwise: which of the program's
/// functions the `stack` of a released reader's error names, where Node's
/// names none. It's the one that reads `closed` first after the release, or
/// the one that releases, where `closed` was read before.
const RELEASE_DIFFERS: &[(&str, &str)] = &[
    ("stack", r#"["reads"]"#),
    ("stack_read_before", r#"["releases"]"#),
];

/// Releasing a reader, of either kind, settles its `closed` and its pending
/// reads as Node does, whether `closed` is read before the release, after
/// it, or never, on a stream that's open, closed, errored, or partway
/// through closing, and leaves no rejection unhandled.
#[test]
fn a_stream_reader_s_release_is_nodes_but_where_it_says() {
    let run = run("stream_release.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let mut expected = node_lines_but("stream_release.txt", RELEASE_DIFFERS).join("\n");
    expected.push('\n');
    assert_eq!(run.stdout, expected);
}

/// A release, or a read of `closed` after one, that runs out of stack
/// throws, and leaves the stream and `closed` working: closing or erroring
/// the stream throws nothing, and `closed` settles.
#[test]
fn a_reader_s_release_cut_short_of_stack_leaves_it_working() {
    let run = run("stream_release_stack.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "{\"cut_short\":true,\"wrong\":[]}\n");
}

/// The lines of `stream_byob_then.txt`, what Node prints for
/// `stream_byob_then.js`, that gro prints otherwise: the name of the
/// internal error each throws where code in the first read's settle errors
/// the stream, cancels it, or releases its reader with another to settle.
const BYOB_THEN_DIFFERS: &[(&str, &str)] = &[
    (
        "enqueue_of_two_then_error",
        r#"["threw AssertionError",null,[[false,["7"]],"stop"]]"#,
    ),
    (
        "enqueue_of_two_then_cancel",
        r#"["threw AssertionError",null,[[false,["7"]],[true,null]]]"#,
    ),
    (
        "enqueue_of_two_then_release",
        r#"["threw AssertionError",null,[[false,["7"]],"TypeError"]]"#,
    ),
    (
        "close_of_two_then_release",
        r#"["threw AssertionError",null,[[true,[]],"TypeError"]]"#,
    ),
];

/// A byte stream's pending `read(view)`s are each filled before the first
/// settles, as Node's are, so code an `Object.prototype.then` runs in that
/// settle finds none half handled, whether a chunk or the stream's end
/// settles them.
#[test]
fn reads_into_views_settle_as_nodes_do_whatever_their_then_does() {
    let run = run("stream_byob_then.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let mut expected = node_lines_but("stream_byob_then.txt", BYOB_THEN_DIFFERS).join("\n");
    expected.push('\n');
    assert_eq!(run.stdout, expected);
}
