use deno_core::error::{JsError, JsStackFrame};

use super::{MAX_MEMBER_ERRORS, Report, describe, header, location, push_stack, report_js};

/// A message breaks into lines before each frame's `at`, four spaces
/// before it as a stack's frames have, and its other line breaks stay
/// inside its line, a break before other spaces, none, a tab, or text
/// merely starting with `at` among them.
#[test]
fn a_message_breaks_only_before_a_frame() {
    let lines = |text: &str| {
        let mut report = Report { lines: Vec::new() };
        report.push_message(text);
        report.lines
    };
    assert_eq!(lines("a"), ["a"]);
    assert_eq!(lines(""), [""]);
    assert_eq!(lines("a\nhint: b\n"), ["a\nhint: b\n"]);
    assert_eq!(
        lines("a\n    at x:1:2\nb\nat y\n  at w\n\tat z\n  atom"),
        ["a", "    at x:1:2\nb\nat y\n  at w\n\tat z\n  atom"]
    );
    let mut report = Report { lines: Vec::new() };
    report.push_message("m\n    at f");
    report.push("    at g");
    assert_eq!(report.lines(), ["m", "    at f", "    at g"]);
    assert_eq!(report.to_string(), "m\n    at f\n    at g");
    assert_eq!(String::from(report), "m\n    at f\n    at g");
}

/// A stack that starts with its header gives each frame up to the
/// next, a line break in one kept in its line, and skips the header,
/// frames its message names included; any other stack gives its lines
/// starting with `at`, and no other text of it.
#[test]
fn a_stack_gives_its_frames_after_its_header() {
    let frames = |stack: &str, header: &str| {
        let mut report = Report { lines: Vec::new() };
        let pushed = push_stack(&mut report, stack, header, "");
        assert_eq!(pushed, !report.lines.is_empty(), "{stack}");
        report.lines
    };
    let header = "TypeError: m\n    at file:///a.ts:1:2";
    assert_eq!(
        frames(&format!("{header}\n    at async file:///b.js:1:1"), header),
        ["    at async file:///b.js:1:1"]
    );
    assert!(frames(header, header).is_empty());
    assert_eq!(
        frames(
            "Error: m\n    at file:///odd\nhint: x.js:1:7\n    at f (file:///b.js:2:3)",
            "Error: m"
        ),
        [
            "    at file:///odd\nhint: x.js:1:7",
            "    at f (file:///b.js:2:3)"
        ]
    );
    assert_eq!(
        frames("Error: m\nnot a frame\n    at x", "Error: m"),
        ["    at x"]
    );
    assert_eq!(
        frames("Error: mm\n    at x\nnot a frame", "Error: m"),
        ["    at x"]
    );
    assert_eq!(
        frames("set\n    at x\nhint: not a frame\n  at y", "Error: m"),
        ["    at x", "  at y"]
    );
    assert!(frames("Error: other", "Error: m").is_empty());
}

/// A header is `name: message`, either alone when the other is empty,
/// `Error` for a missing name, and nothing when both are empty.
#[test]
fn a_header_is_formatted_as_v8_s_stack_starts() {
    assert_eq!(header(Some("TypeError"), Some("m")), "TypeError: m");
    assert_eq!(header(None, Some("m")), "Error: m");
    assert_eq!(header(None, None), "Error");
    assert_eq!(header(Some("E"), Some("")), "E");
    assert_eq!(header(Some(""), Some("m")), "m");
    assert_eq!(header(Some(""), None), "");
}

/// A cause is described by its header, as its stack starts, an empty
/// name printing the message alone; a thrown value that isn't an error
/// by what V8 printed of it, without its `Uncaught`.
#[test]
fn a_cause_is_described_by_its_header() {
    let error = |name: Option<&str>, message: Option<&str>, exception_message: &str| JsError {
        name: name.map(str::to_owned),
        message: message.map(str::to_owned),
        stack: None,
        cause: None,
        exception_message: exception_message.to_owned(),
        frames: Vec::new(),
        source_line: None,
        source_line_frame_index: None,
        aggregated: None,
        additional_properties: Vec::new(),
        stack_is_custom: false,
    };
    assert_eq!(describe(&error(Some(""), Some("m"), "Uncaught m")), "m");
    assert_eq!(
        describe(&error(
            Some("TypeError"),
            Some("m"),
            "Uncaught TypeError: m"
        )),
        "TypeError: m"
    );
    assert_eq!(describe(&error(Some("E"), Some(""), "Uncaught E")), "E");
    assert_eq!(
        describe(&error(None, Some("m"), "Uncaught Error: m")),
        "Error: m"
    );
    assert_eq!(describe(&error(None, None, "Uncaught 5")), "5");
    assert_eq!(
        describe(&error(None, None, "Uncaught (in promise) #<Object>")),
        "#<Object>"
    );
    assert_eq!(describe(&error(None, None, "x")), "x");
}

/// A location V8 reported prints its file name percent-decoded, as a
/// frame's does, and none prints without each of its parts.
#[test]
fn a_location_prints_its_file_decoded() {
    let frame = |file_name: Option<&str>, line_number: Option<i64>| JsStackFrame {
        type_name: None,
        function_name: None,
        method_name: None,
        file_name: file_name.map(str::to_owned),
        line_number,
        column_number: Some(9),
        eval_origin: None,
        is_top_level: None,
        is_eval: false,
        is_native: false,
        is_constructor: false,
        is_async: false,
        is_promise_all: false,
        is_wasm: false,
        promise_index: None,
    };
    assert_eq!(
        location(&frame(Some("file:///p/s%20p%23h%2525/a.js"), Some(1))).as_deref(),
        Some("    at file:///p/s p#h%25/a.js:1:9")
    );
    assert_eq!(
        location(&frame(Some("file:///p/a.js"), Some(2))).as_deref(),
        Some("    at file:///p/a.js:2:9")
    );
    assert_eq!(location(&frame(None, Some(1))), None);
    assert_eq!(location(&frame(Some("file:///p/a.js"), None)), None);
    assert_eq!(
        location(&JsStackFrame {
            column_number: None,
            ..frame(Some("file:///p/a.js"), Some(1))
        }),
        None
    );
}

/// An `AggregateError`'s members print after its frames in Node's form,
/// as `console.error` prints them: `{`, `[errors]: [`, each member four
/// spaces deeper with its frames, a comma after each but the last, a
/// member's `cause` as `[cause]:` two spaces deeper and its own members
/// deeper again, then `]` and `}`; a cause's members after its frames;
/// and an error with no members, or none `deno_core` read, prints none.
#[test]
fn an_aggregate_s_members_print_in_node_s_form() {
    let error = |name: &str, message: &str, at: &str| JsError {
        name: Some(name.to_owned()),
        message: Some(message.to_owned()),
        stack: Some(format!("{name}: {message}\n    at {at}")),
        cause: None,
        exception_message: format!("Uncaught {name}: {message}"),
        frames: Vec::new(),
        source_line: None,
        source_line_frame_index: None,
        aggregated: None,
        additional_properties: Vec::new(),
        stack_is_custom: false,
    };
    let inner = JsError {
        aggregated: Some(vec![error("Error", "c", "f:5")]),
        ..error("AggregateError", "nested", "f:4")
    };
    let caused = JsError {
        cause: Some(Box::new(error("RangeError", "why", "f:3"))),
        ..error("TypeError", "a", "f:2")
    };
    let both = JsError {
        cause: Some(Box::new(error("Error", "because", "f:9"))),
        aggregated: Some(vec![error("Error", "e", "f:10")]),
        ..error("AggregateError", "both", "f:8")
    };
    let cause = JsError {
        aggregated: Some(vec![error("Error", "d", "f:7")]),
        ..error("AggregateError", "under", "f:6")
    };
    let outer = JsError {
        aggregated: Some(vec![caused, inner, both]),
        cause: Some(Box::new(cause)),
        ..error("AggregateError", "all", "f:1")
    };
    assert_eq!(
        report_js(&outer).lines(),
        [
            "Uncaught AggregateError: all",
            "    at f:1 {",
            "  [errors]: [",
            "    TypeError: a",
            "        at f:2 {",
            "      [cause]: RangeError: why",
            "          at f:3",
            "    },",
            "    AggregateError: nested",
            "        at f:4 {",
            "      [errors]: [",
            "        Error: c",
            "            at f:5",
            "      ]",
            "    },",
            "    AggregateError: both",
            "        at f:8 {",
            "      [cause]: Error: because",
            "          at f:9,",
            "      [errors]: [",
            "        Error: e",
            "            at f:10",
            "      ]",
            "    }",
            "  ]",
            "}",
            "Caused by: AggregateError: under",
            "    at f:6 {",
            "  [errors]: [",
            "    Error: d",
            "        at f:7",
            "  ]",
            "}",
        ]
    );
    for aggregated in [None, Some(Vec::new())] {
        let none = JsError {
            aggregated,
            ..error("AggregateError", "empty", "f:1")
        };
        assert_eq!(
            report_js(&none).lines(),
            ["Uncaught AggregateError: empty", "    at f:1"]
        );
    }
    // a member that isn't an error prints as V8 printed it, and a member
    // with no members of its own prints no list, its cause or not
    let value = |shown: &str| JsError {
        name: None,
        message: None,
        stack: None,
        exception_message: format!("Uncaught {shown}"),
        ..error("", "", "")
    };
    let values = JsError {
        aggregated: Some(vec![
            value("1"),
            value("x"),
            value("#<Object>"),
            value("null"),
            JsError {
                aggregated: Some(Vec::new()),
                ..error("AggregateError", "none", "f:2")
            },
            JsError {
                aggregated: Some(Vec::new()),
                cause: Some(Box::new(error("Error", "why", "f:4"))),
                ..error("AggregateError", "caused", "f:3")
            },
        ]),
        ..error("AggregateError", "values", "f:1")
    };
    assert_eq!(
        report_js(&values).lines(),
        [
            "Uncaught AggregateError: values",
            "    at f:1 {",
            "  [errors]: [",
            "    1,",
            "    x,",
            "    #<Object>,",
            "    null,",
            "    AggregateError: none",
            "        at f:2,",
            "    AggregateError: caused",
            "        at f:3 {",
            "      [cause]: Error: why",
            "          at f:4",
            "    }",
            "  ]",
            "}",
        ]
    );
}

/// A member's message, or its cause's, that holds a frame's `at` breaks
/// there at its own depth, so the frame it forges reads as its own and
/// never as the aggregate's around it.
#[test]
fn a_member_s_message_forges_no_outer_frame() {
    let error = |name: &str, message: &str, at: &str| JsError {
        name: Some(name.to_owned()),
        message: Some(message.to_owned()),
        stack: Some(format!("{name}: {message}\n    at {at}")),
        cause: None,
        exception_message: format!("Uncaught {name}: {message}"),
        frames: Vec::new(),
        source_line: None,
        source_line_frame_index: None,
        aggregated: None,
        additional_properties: Vec::new(),
        stack_is_custom: false,
    };
    let forged = JsError {
        aggregated: Some(vec![JsError {
            cause: Some(Box::new(error("RangeError", "c\n    at forged:2", "f:3"))),
            ..error("Error", "m\n    at forged:1", "f:2")
        }]),
        ..error("AggregateError", "all", "f:1")
    };
    assert_eq!(
        report_js(&forged).lines(),
        [
            "Uncaught AggregateError: all",
            "    at f:1 {",
            "  [errors]: [",
            "    Error: m",
            "        at forged:1",
            "        at f:2 {",
            "      [cause]: RangeError: c",
            "          at forged:2",
            "          at f:3",
            "    }",
            "  ]",
            "}",
        ]
    );
}

/// The members print while [`MAX_MEMBER_ERRORS`] errors remain to
/// print, each member's cause and members counted, the report's whole
/// cause chain sharing the bound, and each member keeping one error for
/// every member after it that prints: what lies beneath a member past
/// what it leaves is cut, each list it cuts counting the rest on a line
/// of its own, and a cause it cuts counting the causes of its chain, so
/// a member over the bound still prints, and later members with it.
#[test]
fn members_print_to_a_bound_and_count_the_rest() {
    let error = |name: &str, message: &str| JsError {
        name: Some(name.to_owned()),
        message: Some(message.to_owned()),
        stack: Some(format!("{name}: {message}\n    at f")),
        cause: None,
        exception_message: format!("Uncaught {name}: {message}"),
        frames: Vec::new(),
        source_line: None,
        source_line_frame_index: None,
        aggregated: None,
        additional_properties: Vec::new(),
        stack_is_custom: false,
    };
    let aggregate = |message: &str, count: usize| JsError {
        aggregated: Some(
            (0..count)
                .map(|index| error("Error", &index.to_string()))
                .collect(),
        ),
        ..error("AggregateError", message)
    };
    // `count` members `Error: 0` on, `indent` deep, each but the list's
    // last followed by a comma
    let listed = |lines: &mut Vec<String>, indent: &str, count: usize, last: bool| {
        for index in 0..count {
            lines.push(format!("{indent}Error: {index}"));
            let comma = if last && index + 1 == count { "" } else { "," };
            lines.push(format!("{indent}    at f{comma}"));
        }
    };
    let start = |message: &str| {
        vec![
            format!("Uncaught AggregateError: {message}"),
            "    at f {".to_owned(),
            "  [errors]: [".to_owned(),
        ]
    };

    // a flat list past the bound
    let mut wide = start("wide");
    listed(&mut wide, "    ", MAX_MEMBER_ERRORS, false);
    wide.extend(["    … (2 more)", "  ]", "}"].map(String::from));
    assert_eq!(
        report_js(&aggregate("wide", MAX_MEMBER_ERRORS + 2)).lines(),
        wide
    );

    // a nested aggregate's errors all counted, one over what is left
    // cutting its own list and leaving one for the member after it, and
    // the cause's members counted with nothing left
    let nested = MAX_MEMBER_ERRORS - 6;
    let outer = JsError {
        aggregated: Some(vec![
            aggregate("a", nested),
            aggregate("b", nested),
            error("Error", "c"),
        ]),
        cause: Some(Box::new(aggregate("under", 6))),
        ..error("AggregateError", "all")
    };
    let mut expected = start("all");
    expected.extend(
        [
            "    AggregateError: a",
            "        at f {",
            "      [errors]: [",
        ]
        .map(String::from),
    );
    listed(&mut expected, "        ", nested, true);
    expected.extend(
        [
            "      ]",
            "    },",
            "    AggregateError: b",
            "        at f {",
            "      [errors]: [",
        ]
        .map(String::from),
    );
    listed(&mut expected, "        ", 3, false);
    expected.extend(
        [
            "        … (7 more)",
            "      ]",
            "    },",
            "    Error: c",
            "        at f",
            "  ]",
            "}",
            "Caused by: AggregateError: under",
            "    at f {",
            "  [errors]: [",
            "    … (6 more)",
            "  ]",
            "}",
        ]
        .map(String::from),
    );
    assert_eq!(report_js(&outer).lines(), expected);

    // a member's cause chain past the bound, its causes printing two
    // spaces deeper each until the member after it is all that is left
    let chain = (1..20).fold(error("Error", "c0"), |cause, index| JsError {
        cause: Some(Box::new(cause)),
        ..error("Error", &format!("c{index}"))
    });
    let outer = JsError {
        aggregated: Some(vec![chain, error("Error", "last")]),
        ..error("AggregateError", "chain")
    };
    let mut expected = start("chain");
    let printed = MAX_MEMBER_ERRORS - 1;
    for depth in 0..printed {
        let indent = format!("    {}", "  ".repeat(depth));
        let label = if depth == 0 { "" } else { "[cause]: " };
        expected.push(format!("{indent}{label}Error: c{}", 19 - depth));
        expected.push(format!("{indent}    at f {{"));
    }
    expected.push(format!(
        "    {}[cause]: … ({} more)",
        "  ".repeat(printed),
        20 - printed
    ));
    for depth in (0..printed).rev() {
        let comma = if depth == 0 { "," } else { "" };
        expected.push(format!("    {}}}{comma}", "  ".repeat(depth)));
    }
    expected.extend(["    Error: last", "        at f", "  ]", "}"].map(String::from));
    assert_eq!(report_js(&outer).lines(), expected);

    // a member with a cause and members, its cause keeping one error for
    // the first member and cutting its own cause
    let filler = MAX_MEMBER_ERRORS - 5;
    let mixed = JsError {
        cause: Some(Box::new(JsError {
            cause: Some(Box::new(error("Error", "root"))),
            ..error("Error", "why")
        })),
        ..aggregate("mixed", 5)
    };
    let outer = JsError {
        aggregated: Some(vec![
            aggregate("filler", filler),
            mixed,
            error("Error", "last"),
        ]),
        ..error("AggregateError", "all")
    };
    let mut expected = start("all");
    expected.extend(
        [
            "    AggregateError: filler",
            "        at f {",
            "      [errors]: [",
        ]
        .map(String::from),
    );
    listed(&mut expected, "        ", filler, true);
    expected.extend(
        [
            "      ]",
            "    },",
            "    AggregateError: mixed",
            "        at f {",
            "      [cause]: Error: why",
            "          at f {",
            "        [cause]: … (1 more)",
            "      },",
            "      [errors]: [",
            "        Error: 0",
            "            at f,",
            "        … (4 more)",
            "      ]",
            "    },",
            "    Error: last",
            "        at f",
            "  ]",
            "}",
        ]
        .map(String::from),
    );
    assert_eq!(report_js(&outer).lines(), expected);
}
