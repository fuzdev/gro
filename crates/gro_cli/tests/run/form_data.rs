//! `FormData` beyond the web-platform-tests (`tests/wpt.rs`): what gro does
//! where Node does otherwise, what the console prints of one, and what a
//! program can reach while one is written out as a body.

use crate::fetch_classes::assert_is_nodes_but;
use crate::{fixtures, run};

/// `threw TypeError` with `$message`, as `form_data.js` prints it.
macro_rules! type_error {
    ($message:literal) => {
        concat!("threw TypeError TypeError undefined: ", $message)
    };
}

/// The error of a member called on something that's no `FormData`.
const WRONG_RECEIVER: &str =
    "threw TypeError TypeError ERR_INVALID_THIS: Value of \"this\" must be of type FormData";

/// The error of the constructor given anything.
const NO_FORMS: &str = type_error!(
    "Failed to construct 'FormData': Argument 1 can only be undefined, since gro has no HTML forms"
);

/// The lines of `form_data.txt`, what Node prints for `form_data.js`, that
/// gro prints otherwise, by design, with gro's:
///
/// - the console's hook has a name of its own
/// - an error names the call that failed, in webidl's words where webidl makes
///   it, and prints no value, where Node prints a string given with a filename
/// - what only inherits from a blob is no blob, as for a body: a string, or
///   refused when a filename comes with it
/// - a file with an empty name is written with an empty `filename`, as HTML has
///   it, where Node leaves the parameter out, which makes the file a string to
///   whoever reads the form
/// - each body has a boundary of its own, where Node 26 has one a form
/// - a file is written under the name it was made with, not one a program
///   defined over it
const DIFFERS: &[(&str, &str)] = &[
    ("new_null", NO_FORMS),
    ("new_object", NO_FORMS),
    ("new_string", NO_FORMS),
    ("new_form", NO_FORMS),
    (
        "members",
        r#"["Symbol(Deno.privateCustomInspect)","Symbol(Symbol.iterator)","Symbol(Symbol.toStringTag)","append","constructor","delete","entries","forEach","get","getAll","has","keys","set","values"]"#,
    ),
    (
        "append_none",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'append' on 'FormData': 2 arguments required, but only 0 present",
    ),
    (
        "set_none",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'set' on 'FormData': 2 arguments required, but only 0 present",
    ),
    (
        "append_one",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'append' on 'FormData': 2 arguments required, but only 1 present",
    ),
    (
        "set_one",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'set' on 'FormData': 2 arguments required, but only 1 present",
    ),
    (
        "append_text_and_filename",
        type_error!(
            "Failed to execute 'append' on 'FormData': Argument 2 is not a Blob, which a filename needs"
        ),
    ),
    (
        "set_text_and_filename",
        type_error!(
            "Failed to execute 'set' on 'FormData': Argument 2 is not a Blob, which a filename needs"
        ),
    ),
    (
        "append_text_and_undefined",
        type_error!(
            "Failed to execute 'append' on 'FormData': Argument 2 is not a Blob, which a filename needs"
        ),
    ),
    (
        "set_text_and_undefined",
        type_error!(
            "Failed to execute 'set' on 'FormData': Argument 2 is not a Blob, which a filename needs"
        ),
    ),
    (
        "append_child_of_a_blob",
        type_error!(
            "Failed to execute 'append' on 'FormData': Argument 2 is not a Blob, which a filename needs"
        ),
    ),
    (
        "set_child_of_a_blob",
        type_error!(
            "Failed to execute 'set' on 'FormData': Argument 2 is not a Blob, which a filename needs"
        ),
    ),
    (
        "delete_none",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'delete' on 'FormData': 1 argument required, but only 0 present",
    ),
    (
        "get_none",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'get' on 'FormData': 1 argument required, but only 0 present",
    ),
    (
        "getAll_none",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'getAll' on 'FormData': 1 argument required, but only 0 present",
    ),
    (
        "has_none",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'has' on 'FormData': 1 argument required, but only 0 present",
    ),
    (
        "forEach_none",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'forEach' on 'FormData': 1 argument required, but only 0 present",
    ),
    (
        "for_each_number",
        type_error!("Failed to execute 'forEach' on 'FormData': Argument 1 is not a function"),
    ),
    ("receiver_append_object", WRONG_RECEIVER),
    ("receiver_append_child", WRONG_RECEIVER),
    ("receiver_append_proxy", WRONG_RECEIVER),
    ("receiver_delete_object", WRONG_RECEIVER),
    ("receiver_delete_child", WRONG_RECEIVER),
    ("receiver_delete_proxy", WRONG_RECEIVER),
    ("receiver_get_object", WRONG_RECEIVER),
    ("receiver_get_child", WRONG_RECEIVER),
    ("receiver_get_proxy", WRONG_RECEIVER),
    ("receiver_getAll_object", WRONG_RECEIVER),
    ("receiver_getAll_child", WRONG_RECEIVER),
    ("receiver_getAll_proxy", WRONG_RECEIVER),
    ("receiver_has_object", WRONG_RECEIVER),
    ("receiver_has_child", WRONG_RECEIVER),
    ("receiver_has_proxy", WRONG_RECEIVER),
    ("receiver_set_object", WRONG_RECEIVER),
    ("receiver_set_child", WRONG_RECEIVER),
    ("receiver_set_proxy", WRONG_RECEIVER),
    ("receiver_forEach_object", WRONG_RECEIVER),
    ("receiver_forEach_child", WRONG_RECEIVER),
    ("receiver_forEach_proxy", WRONG_RECEIVER),
    ("receiver_entries_object", WRONG_RECEIVER),
    ("receiver_entries_child", WRONG_RECEIVER),
    ("receiver_entries_proxy", WRONG_RECEIVER),
    (
        "body_no_filename",
        r#"["multipart/form-data; boundary=B","--B\r\nContent-Disposition: form-data; name=\"a\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\nx\r\n--B--\r\n"]"#,
    ),
    ("streamed_text", "[129,true]"),
    ("blob_text", r#"["multipart/form-data;boundary=B",129]"#),
    ("streamed_file", "[171,true]"),
    ("blob_file", r#"["multipart/form-data;boundary=B",171]"#),
    (
        "with_get",
        type_error!("Failed to construct 'Request': a request with method GET can't have a body"),
    ),
    ("boundaries", "8"),
    ("own_name", "false"),
];

#[test]
fn form_data_is_nodes_but_where_it_says() {
    assert_is_nodes_but("form_data", DIFFERS);
}

/// The console prints a form's entries and hides each string whose name can
/// mean a credential behind `<redacted>`, however it's printed: alone, nested,
/// as a subclass's, behind a proxy, and as `console.table`'s rows. A file is
/// printed by its name, size, and type. A program that calls the hook the
/// console calls is handed the same, and `get` returns the value.
#[test]
fn the_console_hides_a_credential_in_a_form() {
    let run = run("form_data_console.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let expected = std::fs::read_to_string(fixtures().join("form_data_console.txt")).unwrap();
    assert_eq!(run.stdout, expected);
    for printed in [&run.stdout, &run.stderr] {
        assert!(printed.contains("<redacted>"), "{printed}");
        assert!(!printed.contains("LEAKED"), "{printed}");
    }
}

/// No member of a prototype, and no accessor on `Object.prototype` or
/// `Array.prototype`, that a program replaced runs while a form is made or
/// written out, and a file is written under the name it was made with. Reading
/// the body afterwards calls none either. The exception is an entry given a
/// blob to name: making its file iterates an empty array, whose iterator the
/// program can replace, and nothing that yields is kept.
#[test]
fn nothing_of_the_program_s_runs_while_a_form_is_written() {
    let run = run("form_data_patched.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let text = "--B\\r\\nContent-Disposition: form-data; name=\\\"password\\\"\\r\\n\\r\\nhunter2\\r\\n\
        --B\\r\\nContent-Disposition: form-data; name=\\\"file\\\"; filename=\\\"real.txt\\\"\\r\\n\
        Content-Type: a/b\\r\\n\\r\\nbytes\\r\\n\
        --B\\r\\nContent-Disposition: form-data; name=\\\"late\\\"\\r\\n\\r\\na\\r\\nb\\r\\n\
        --B\\r\\nContent-Disposition: form-data; name=\\\"named\\\"; filename=\\\"n%22\\\"\\r\\n\
        Content-Type: application/octet-stream\\r\\n\\r\\nx\\r\\n--B--\\r\\n";
    assert_eq!(
        run.stdout,
        format!(
            "{{\"made\":[],\"named\":[\"Array.Symbol(Symbol.iterator)\",\"ArrayIterator.next\"],\
             \"written\":[],\"sent\":[],\"read\":[],\
             \"boundary\":true,\"differs\":true,\"text\":\"{text}\"}}\n"
        )
    );
}
