//! `FormData` beyond the web-platform-tests (`tests/wpt.rs`): what gro does
//! where Node does otherwise, what the console prints of one, and what a
//! program can reach while one is written out as a body.

use crate::fetch_classes::assert_is_nodes_but;
use crate::{fixtures, run, run_under_a_data_cap};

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
/// the body afterwards calls none either, as text or as a form, but for the
/// `then` that settling a promise looks for on what it's given, once the form is
/// made. The exception is an entry given a
/// blob to name: making its file iterates an empty array, whose iterator the
/// program can replace, and nothing that yields is kept.
#[test]
fn nothing_of_the_program_s_runs_while_a_form_is_written_or_read() {
    let run = run("form_data_patched.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let text = "--B\\r\\nContent-Disposition: form-data; name=\\\"password\\\"\\r\\n\\r\\nhunter2\\r\\n\
        --B\\r\\nContent-Disposition: form-data; name=\\\"file\\\"; filename=\\\"real.txt\\\"\\r\\n\
        Content-Type: a/b\\r\\n\\r\\nbytes\\r\\n\
        --B\\r\\nContent-Disposition: form-data; name=\\\"late\\\"\\r\\n\\r\\na\\r\\nb\\r\\n\
        --B\\r\\nContent-Disposition: form-data; name=\\\"named\\\"; filename=\\\"n%22\\\"\\r\\n\
        Content-Type: application/octet-stream\\r\\n\\r\\nx\\r\\n--B--\\r\\n";
    let failure = "Failed to read the body as form data: the boundary isn't in it";
    assert_eq!(
        run.stdout,
        format!(
            "{{\"made\":[],\"named\":[\"Array.Symbol(Symbol.iterator)\",\"ArrayIterator.next\"],\
             \"written\":[],\"sent\":[],\"read\":[],\
             \"boundary\":true,\"differs\":true,\"text\":\"{text}\",\
             \"parsed\":[\"get Object.then\"],\"decoded\":[\"get Object.then\"],\
             \"failed\":[],\"failure\":\"{failure}\",\"handed\":[true],\
             \"received\":[\"hunter2\",\"f.txt\",\"a/b\",\"bytes\"],\
             \"encoded\":[\"hunter2\",\"b c\"]}}\n"
        )
    );
}

/// A form that's kept holds the body it was read from only while a file of it
/// is still to be made: under a 1 GiB data cap, each way takes 1.5 GiB of
/// bodies whose forms all stay, a file of each made and the other made, deleted,
/// or replaced.
#[test]
fn a_read_form_lets_go_of_its_body_once_its_files_are_made() {
    let run = run_under_a_data_cap("form_data_released.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "made 96\ndeleted 96\nreplaced 96\n");
}

/// A program's array iterator can use a form while a file of it is made: the
/// file is the same one, an error leaves it to be made again, and an entry
/// taken out is still the one the caller was at.
#[test]
fn a_read_form_can_be_used_while_a_file_of_it_is_made() {
    let run = run("form_data_reentered.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "same true true a1\nthrown own a1\ndeleted a a\n"
    );
}

/// A form of the most entries `formData()` reads is read, and one more is
/// refused, however it's encoded.
#[test]
fn a_form_of_too_many_entries_is_refused() {
    let run = run("form_data_too_many.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let refused =
        "RangeError: Failed to read the body as form data: it has more than 1000000 entries";
    assert_eq!(
        run.stdout,
        format!("multipart 1000000 {refused}\nurlencoded 1000000 {refused}\n")
    );
}

/// What `formData()` says of a type that's no form's.
const NEITHER: &str =
    "its Content-Type is neither 'multipart/form-data' nor 'application/x-www-form-urlencoded'";

/// What it says of a type a program in front could read as another.
const TWO_BOUNDARIES: &str = "its Content-Type gives two boundaries";
const TWO_TYPES: &str = "its Content-Type gives two types";

/// The bodies of `form_data_read.js` whose lines in `form_data_read.txt`, what
/// Node prints for it, gro prints otherwise, with why gro refuses each. Node
/// refuses most of them in fewer words. The rest it reads, and where a part
/// gives something twice it takes the last, but the first of two boundaries:
/// `type_two_boundaries`, `type_extended_boundary`, `type_two_types`,
/// `type_two_forms`, `type_form_and_params`, `text_before`, `after_the_end`,
/// `names`, `filenames`, `dispositions`, `types`, `extended_name`, `encoded`
/// (which it decodes), and `nul`.
const REFUSED: &[(&str, &str)] = &[
    ("type_no_boundary", "its Content-Type gives no boundary"),
    ("type_empty_boundary", "its Content-Type gives no boundary"),
    (
        "type_empty_quoted_boundary",
        "its Content-Type gives no boundary",
    ),
    ("type_other_boundary", "the boundary isn't in it"),
    (
        "type_latin_boundary",
        "its Content-Type gives a boundary that isn't ASCII",
    ),
    ("type_two_boundaries", TWO_BOUNDARIES),
    ("type_extended_boundary", TWO_BOUNDARIES),
    ("type_two_types", TWO_TYPES),
    ("type_two_forms", TWO_TYPES),
    ("type_form_and_params", TWO_TYPES),
    ("type_mixed", NEITHER),
    ("type_json", NEITHER),
    ("type_no_type", NEITHER),
    ("type_none", "it has no Content-Type"),
    ("null", "the boundary isn't in it"),
    ("null_no_type", "it has no Content-Type"),
    ("empty", "the boundary isn't in it"),
    (
        "text_before",
        "the boundary isn't on a line of its own, with CRLF line ends",
    ),
    (
        "line_feeds",
        "the boundary isn't on a line of its own, with CRLF line ends",
    ),
    ("after_the_end", "the boundary comes again after its end"),
    ("no_end", "it ends before its last boundary"),
    (
        "boundary_and_more",
        "the boundary isn't on a line of its own, with CRLF line ends",
    ),
    (
        "blank_after_boundary",
        "the boundary isn't on a line of its own, with CRLF line ends",
    ),
    ("names", "a part's Content-Disposition gives its name twice"),
    (
        "filenames",
        "a part's Content-Disposition gives its filename twice",
    ),
    ("dispositions", "a part has two Content-Disposition headers"),
    ("types", "a part has two Content-Type headers"),
    (
        "extended_name",
        "a part's Content-Disposition can't be read",
    ),
    (
        "continued_name",
        "a part's Content-Disposition can't be read",
    ),
    ("folded", "a part has a line that isn't a header"),
    (
        "encoded",
        "a part's Content-Transfer-Encoding isn't supported",
    ),
    ("nameless", "a part has no name"),
    ("no_disposition", "a part has no Content-Disposition header"),
    ("attachment", "a part's Content-Disposition can't be read"),
    ("not_a_header", "a part has a line that isn't a header"),
    ("nul", "a part's header has a character it can't have"),
];

/// `formData()` reads what Node reads, as Node reads it, on a request and a
/// response alike, but for the bodies [`REFUSED`] has, and leaves the body used
/// or not, and its files made once, as Node does.
#[test]
fn reading_a_form_is_nodes_but_where_it_says() {
    let lines: Vec<(String, String)> = REFUSED
        .iter()
        .flat_map(|(name, why)| {
            ["response", "request"].map(|kind| {
                let message = "threw TypeError TypeError undefined: Failed to read the body as";
                (
                    format!("{name}_{kind}"),
                    format!("{message} form data: {why}"),
                )
            })
        })
        .collect();
    let differs: Vec<(&str, &str)> = lines
        .iter()
        .map(|(name, line)| (name.as_str(), line.as_str()))
        .collect();
    assert_is_nodes_but("form_data_read", &differs);
}
