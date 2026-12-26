//! The streams beyond the web-platform-tests (`tests/wpt.rs`): what
//! releasing a reader does.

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
