//! `Headers`, `Response`, and `WebAssembly`'s streaming functions beyond the
//! web-platform-tests (`tests/wpt.rs`): what gro does where Node does
//! otherwise, and what the console prints of a header.

use crate::support::node_lines_but;
use crate::{fixtures, fixtures_frame_url, run, run_under_a_data_cap};

/// Runs `<name>.js` and holds what it prints to what Node printed for it,
/// `<name>.txt`, but for the lines `differs` names.
pub fn assert_is_nodes_but(name: &str, differs: &[(&str, &str)]) {
    let run = run(&format!("{name}.js"));
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let mut expected = node_lines_but(&format!("{name}.txt"), differs).join("\n");
    expected.push('\n');
    assert_eq!(run.stdout, expected);
}

/// The lines of `web_fetch_classes.txt`, what Node prints for
/// `web_fetch_classes.js`, that gro prints otherwise, by design, with gro's:
///
/// - an error names the call that failed and what's wrong, in webidl's words
///   where webidl makes it, and prints no header's value, nor a name that
///   isn't one but for its first bad character and that one's place, since
///   either can hold a credential; Node prints both
/// - `redirect`'s error prints none of a URL that isn't one, by a cause either,
///   where Node prints it whole
/// - a record's keys are the own ones enumerable as each is read, as the
///   spec has it: not a function's `length`, a hidden symbol, or a key
///   that reading an earlier one deleted
/// - a body's text loses one byte order mark, as the spec's decode drops one
/// - a body can't be a `SharedArrayBuffer` or a view on one, which another
///   thread could change while it's copied
/// - a body whose stream is locked, and unread, says so
/// - a body or a stream that can't be read again was read or cancelled, and
///   the error says so; Node's says it was read
const DIFFERS: &[(&str, &str)] = &[
    (
        "empty_name",
        "threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: it is empty",
    ),
    ("from_a_function", r#"[["a","1"]]"#),
    ("from_a_record_that_hides", r#"returned [["a","1"]]"#),
    ("from_a_record_that_changes", r#"[["a","1"],["c","3"]]"#),
    (
        "bad_name_among_getters",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is " ""#,
    ),
    (
        "text_two_boms",
        "[[65279,97],[65279,97],[239,187,191,239,187,191,97]]",
    ),
    ("rewrapped_read_again", REJECTED_AS_READ),
    ("partly_read_text", REJECTED_AS_READ),
    ("partly_read_clone", THREW_AS_READ),
    (
        "error_immutable",
        "threw TypeError TypeError undefined: Failed to execute 'append' on 'Headers': Headers are immutable",
    ),
    (
        "redirect_immutable",
        "threw TypeError TypeError undefined: Failed to execute 'set' on 'Headers': Headers are immutable",
    ),
    (
        "redirect_clone_immutable",
        "threw TypeError TypeError undefined: Failed to execute 'delete' on 'Headers': Headers are immutable",
    ),
    ("headers_null", NOT_HEADERS),
    ("headers_number", NOT_HEADERS),
    ("headers_string", NOT_HEADERS),
    (
        "headers_pair_of_one",
        "threw TypeError TypeError undefined: Failed to construct 'Headers': Argument 1, index 0: expected name/value pair to be length 2, found 1",
    ),
    (
        "headers_pair_of_three",
        "threw TypeError TypeError undefined: Failed to construct 'Headers': Argument 1, index 0: expected name/value pair to be length 2, found 3",
    ),
    (
        "headers_pair_not_iterable",
        "threw TypeError TypeError undefined: Failed to construct 'Headers': Argument 1, index 0 can not be converted to sequence.",
    ),
    (
        "headers_not_callable",
        "threw TypeError TypeError undefined: Failed to construct 'Headers': Argument 1 can not be converted to sequence.",
    ),
    (
        "headers_iterator_not_an_object",
        "threw TypeError TypeError undefined: Failed to construct 'Headers': Argument 1 can not be converted to sequence.",
    ),
    (
        "headers_result_not_an_object",
        "threw TypeError TypeError undefined: Failed to construct 'Headers': Argument 1 can not be converted to sequence.",
    ),
    (
        "headers_symbol_key",
        "threw TypeError TypeError undefined: Cannot convert a Symbol value to a string",
    ),
    (
        "headers_symbol_value",
        "threw TypeError TypeError undefined: Cannot convert a Symbol value to a string",
    ),
    (
        "bad_name",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is " ""#,
    ),
    (
        "bad_names_of_a_record",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is " ""#,
    ),
    (
        "bad_name_then_good",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is " ""#,
    ),
    (
        "bad_name_then_bad_value",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is " ""#,
    ),
    (
        "bad_name_and_wide_value",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is " ""#,
    ),
    (
        "bad_value",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid value for header "a""#,
    ),
    (
        "wide_name",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 1 is "\u{100}""#,
    ),
    (
        "name_control",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is "\u{a}""#,
    ),
    (
        "name_del",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 3 is "\u{7f}""#,
    ),
    (
        "name_quote",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 1 is "\"""#,
    ),
    (
        "name_backslash",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is "\\""#,
    ),
    (
        "name_latin",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 4 is "\u{e9}""#,
    ),
    (
        "name_astral",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is "\u{1f600}""#,
    ),
    (
        "name_lone",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 2 is "\u{d800}""#,
    ),
    (
        "name_credential",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid header name: character 14 is ":""#,
    ),
    (
        "wide_value",
        r#"threw TypeError TypeError undefined: Failed to construct 'Headers': Invalid value for header "a""#,
    ),
    (
        "get_no_args",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'get' on 'Headers': 1 argument required, but only 0 present",
    ),
    (
        "get_bad_name",
        "threw TypeError TypeError undefined: Failed to execute 'get' on 'Headers': Invalid header name: it is empty",
    ),
    (
        "has_bad_name",
        r#"threw TypeError TypeError undefined: Failed to execute 'has' on 'Headers': Invalid header name: character 2 is ":""#,
    ),
    (
        "delete_bad_name",
        r#"threw TypeError TypeError undefined: Failed to execute 'delete' on 'Headers': Invalid header name: character 2 is ":""#,
    ),
    (
        "append_one_arg",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'append' on 'Headers': 2 arguments required, but only 1 present",
    ),
    (
        "append_bad_name",
        r#"threw TypeError TypeError undefined: Failed to execute 'append' on 'Headers': Invalid header name: character 2 is ":""#,
    ),
    (
        "append_bad_value",
        r#"threw TypeError TypeError undefined: Failed to execute 'append' on 'Headers': Invalid value for header "a""#,
    ),
    (
        "set_no_args",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'set' on 'Headers': 2 arguments required, but only 0 present",
    ),
    (
        "set_bad_value",
        r#"threw TypeError TypeError undefined: Failed to execute 'set' on 'Headers': Invalid value for header "a""#,
    ),
    (
        "for_each_no_args",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'forEach' on 'Headers': 1 argument required, but only 0 present",
    ),
    (
        "for_each_not_callable",
        "threw TypeError TypeError undefined: Failed to execute 'forEach' on 'Headers': Argument 1 is not a function",
    ),
    (
        "headers_receiver",
        r#"threw TypeError TypeError ERR_INVALID_THIS: Value of "this" must be of type Headers"#,
    ),
    (
        "iterator_receiver",
        r#"threw TypeError TypeError ERR_INVALID_THIS: Value of "this" must be of type HeadersIterator"#,
    ),
    (
        "response_status_low",
        "threw RangeError RangeError undefined: Failed to construct 'Response': the status must be from 200 to 599, not 199",
    ),
    (
        "response_status_high",
        "threw RangeError RangeError undefined: Failed to construct 'Response': the status must be from 200 to 599, not 600",
    ),
    (
        "response_status_101",
        "threw RangeError RangeError undefined: Failed to construct 'Response': the status must be from 200 to 599, not 101",
    ),
    (
        "response_status_nan",
        "threw RangeError RangeError undefined: Failed to construct 'Response': the status must be from 200 to 599, not 0",
    ),
    (
        "response_status_text",
        r#"threw TypeError TypeError undefined: Failed to construct 'Response': Invalid status text: character 1 is "\u{a}""#,
    ),
    (
        "response_wide_status_text",
        r#"threw TypeError TypeError undefined: Failed to construct 'Response': Invalid status text: character 2 is "\u{100}""#,
    ),
    (
        "response_null_body_status",
        "threw TypeError TypeError undefined: Failed to construct 'Response': a response with status 204 can't have a body",
    ),
    (
        "response_init_number",
        "threw TypeError TypeError undefined: Failed to construct 'Response': Argument 2 can not be converted to a dictionary",
    ),
    (
        "response_init_headers",
        "threw TypeError TypeError undefined: Failed to construct 'Response': 'headers' of 'ResponseInit' (Argument 2) can not be converted to sequence or record",
    ),
    (
        "response_init_header",
        r#"threw TypeError TypeError undefined: Failed to construct 'Response': Invalid header name: character 2 is " ""#,
    ),
    (
        "response_symbol",
        "threw TypeError TypeError undefined: Cannot convert a Symbol value to a string",
    ),
    (
        "response_shared",
        "threw TypeError TypeError undefined: Failed to construct 'Response': Argument 1 is a SharedArrayBuffer, which is not allowed",
    ),
    (
        "response_shared_view",
        "threw TypeError TypeError undefined: Failed to construct 'Response': Argument 1 is a view on a SharedArrayBuffer, which is not allowed",
    ),
    (
        "response_locked_stream",
        "threw TypeError TypeError undefined: Failed to construct 'Response': the stream is locked",
    ),
    (
        "response_cancelled_stream",
        "threw TypeError TypeError undefined: Failed to construct 'Response': the stream has already been read or cancelled",
    ),
    (
        "json_no_args",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'json' on 'Response': 1 argument required, but only 0 present",
    ),
    (
        "json_undefined",
        "threw TypeError TypeError undefined: Failed to execute 'json' on 'Response': the data can't be written as JSON",
    ),
    (
        "json_status",
        "threw TypeError TypeError undefined: Failed to execute 'json' on 'Response': a response with status 204 can't have a body",
    ),
    (
        "json_bad_status",
        "threw RangeError RangeError undefined: Failed to execute 'json' on 'Response': the status must be from 200 to 599, not 99",
    ),
    (
        "json_status_text",
        r#"threw TypeError TypeError undefined: Failed to execute 'json' on 'Response': Invalid status text: character 2 is "\u{0}""#,
    ),
    (
        "json_header",
        r#"threw TypeError TypeError undefined: Failed to execute 'json' on 'Response': Invalid header name: character 2 is " ""#,
    ),
    (
        "redirect_relative",
        "threw TypeError TypeError undefined: Failed to execute 'redirect' on 'Response': Argument 1 is not an absolute URL",
    ),
    (
        "redirect_not_a_url",
        "threw TypeError TypeError undefined: Failed to execute 'redirect' on 'Response': Argument 1 is not a valid URL",
    ),
    ("redirect_cause_of_/", "true"),
    ("redirect_cause_of_h", "true"),
    ("redirect_cause_of_s", "true"),
    (
        "redirect_status",
        "threw RangeError RangeError undefined: Failed to execute 'redirect' on 'Response': the status must be 301, 302, 303, 307, or 308, not 200",
    ),
    (
        "redirect_no_args",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to execute 'redirect' on 'Response': 1 argument required, but only 0 present",
    ),
    ("used_text", REJECTED_AS_READ),
    ("used_clone", THREW_AS_READ),
    ("used_text_stream", THREW_AS_READ),
    ("cancelled_text", REJECTED_AS_READ),
    (
        "locked_text",
        "rejected TypeError TypeError undefined: Body is unusable: Body is locked",
    ),
    (
        "locked_clone",
        "threw TypeError TypeError undefined: Body is unusable: Body is locked",
    ),
    (
        "response_receiver_getter",
        r#"threw TypeError TypeError ERR_INVALID_THIS: Value of "this" must be of type Response"#,
    ),
    (
        "response_receiver_read",
        r#"rejected TypeError TypeError ERR_INVALID_THIS: Value of "this" must be of type Response"#,
    ),
    (
        "response_receiver_clone",
        r#"threw TypeError TypeError ERR_INVALID_THIS: Value of "this" must be of type Response"#,
    ),
];

/// The refusal of a `Headers`' init that is no object.
const NOT_HEADERS: &str = "threw TypeError TypeError undefined: Failed to construct 'Headers': \
                           Argument 1 can not be converted to sequence or record";

/// A read's rejection for a body that was read or cancelled before it.
const REJECTED_AS_READ: &str = "rejected TypeError TypeError undefined: Body is unusable: Body \
                                has already been read or cancelled";

/// What a member that returns no promise throws for the same body.
const THREW_AS_READ: &str = "threw TypeError TypeError undefined: Body is unusable: Body has \
                             already been read or cancelled";

/// `Headers` and `Response` as Node's, but for [`DIFFERS`]: every code a
/// name and a value can hold, the order and combining of a list, what a body
/// copies and when, each clone's bytes its own, a source and its stream
/// sharing one state, the order reads settle in, and every refusal's class,
/// name, and code.
#[test]
fn the_fetch_classes_are_nodes_but_where_it_says() {
    assert_is_nodes_but("web_fetch_classes", DIFFERS);
}

/// The lines of `wasm_streaming.txt`, what Node prints for
/// `wasm_streaming.js`, that gro prints otherwise, by design, with gro's:
///
/// - `application/wasm` matches in any case, and with blanks around it, as the
///   spec has it
/// - V8's error for bytes that are no module is the one the function gro calls
///   with them gives, `WebAssembly.compile` or `instantiate`
/// - a body that can't be read is refused in the words its other reads use
/// - what isn't a response is refused without printing what it was
const WASM_DIFFERS: &[(&str, &str)] = &[
    ("compileStreaming_type_case", "module []"),
    ("compileStreaming_type_blob_space", "module []"),
    ("compileStreaming_no_args", NOT_A_RESPONSE),
    ("compileStreaming_number", NOT_A_RESPONSE),
    ("compileStreaming_bytes", NOT_A_RESPONSE),
    ("compileStreaming_response_like", NOT_A_RESPONSE),
    (
        "compileStreaming_null_body",
        "rejected CompileError CompileError: WebAssembly.compile(): BufferSource argument is empty",
    ),
    (
        "compileStreaming_not_wasm",
        "rejected CompileError CompileError: WebAssembly.compile(): expected magic word 00 61 73 6d, found 68 65 6c 6c @+0",
    ),
    (
        "compileStreaming_truncated",
        r#"rejected CompileError CompileError: WebAssembly.compile(): section (code 10, "Code") extends past end of the module (length 6, remaining bytes 5) @+26"#,
    ),
    (
        "compileStreaming_used",
        "rejected TypeError TypeError: Body is unusable: Body has already been read or cancelled",
    ),
    (
        "compileStreaming_locked",
        "rejected TypeError TypeError: Body is unusable: Body is locked",
    ),
    (
        "compileStreaming_bad_chunk",
        "rejected TypeError TypeError: Received non-Uint8Array chunk",
    ),
    (
        "instantiateStreaming_type_case",
        "module,instance true true undefined",
    ),
    (
        "instantiateStreaming_type_blob_space",
        "module,instance true true undefined",
    ),
    ("instantiateStreaming_no_args", NOT_A_RESPONSE),
    ("instantiateStreaming_number", NOT_A_RESPONSE),
    ("instantiateStreaming_bytes", NOT_A_RESPONSE),
    ("instantiateStreaming_response_like", NOT_A_RESPONSE),
    (
        "instantiateStreaming_null_body",
        "rejected CompileError CompileError: WebAssembly.instantiate(): BufferSource argument is empty",
    ),
    (
        "instantiateStreaming_not_wasm",
        "rejected CompileError CompileError: WebAssembly.instantiate(): expected magic word 00 61 73 6d, found 68 65 6c 6c @+0",
    ),
    (
        "instantiateStreaming_truncated",
        r#"rejected CompileError CompileError: WebAssembly.instantiate(): section (code 10, "Code") extends past end of the module (length 6, remaining bytes 5) @+26"#,
    ),
    (
        "instantiateStreaming_used",
        "rejected TypeError TypeError: Body is unusable: Body has already been read or cancelled",
    ),
    (
        "instantiateStreaming_locked",
        "rejected TypeError TypeError: Body is unusable: Body is locked",
    ),
    (
        "instantiateStreaming_bad_chunk",
        "rejected TypeError TypeError: Received non-Uint8Array chunk",
    ),
];

/// The refusal of a streaming function's source that is no response.
const NOT_A_RESPONSE: &str = "rejected TypeError TypeError: The \"source\" argument must be an \
                              instance of Response or a Promise resolving to Response";

/// `WebAssembly.compileStreaming` and `instantiateStreaming` as Node's, but
/// for [`WASM_DIFFERS`]: their shape, each kind of body, what they refuse
/// and in what order, the options and imports read when Node reads them and
/// each member as V8 reads it, the module's bytes out of reach of a
/// program's `Object.prototype.then`, and an error of the realm's own.
#[test]
fn wasm_streaming_is_nodes_but_where_it_says() {
    assert_is_nodes_but("wasm_streaming", WASM_DIFFERS);
}

/// A streaming compile whose source never settles holds no run open: V8
/// starts no compile for it, so a run nothing else keeps going ends, and one
/// that awaits it at the top level ends as for any promise nothing settles.
#[test]
fn a_streaming_compile_whose_source_never_settles_ends_the_run() {
    let end = run("wasm_never.js");
    assert_eq!((end.code, end.stdout.as_str()), (0, "end\n"));
    assert_eq!(end.stderr, "");
    let awaited = run("wasm_never_await.js");
    assert_eq!((awaited.code, awaited.stdout.as_str()), (1, ""));
    assert_eq!(
        awaited.stderr,
        format!(
            "error: Top-level await promise never resolved\n    at {}/wasm_never_await.js:3:1\n",
            fixtures_frame_url()
        )
    );
}

/// No read of a response's body, or of a request's that's another's stream,
/// lets a program's `Object.prototype.then` supply its bytes, as it does
/// those of the program's own read of a stream, whose `read()` settles with
/// an object a promise reads `then` of.
#[test]
fn a_body_s_read_takes_no_bytes_from_a_program_s_then() {
    let run = run("fetch_then.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let real = r#"["\"real\"","real","\"real\"","\"real\"","\"real\""]"#;
    assert_eq!(
        run.stdout,
        format!(
            r#"{{"own":["\"swap\"",1],"reads":{{"stream":{real},"stream_clone":{real},"iterable":{real},"iterable_clone":{real},"memory":{real},"memory_stream":{real},"request_of_a_stream":{real}}},"swaps":0}}{}"#,
            "\n"
        )
    );
}

/// The lines of `fetch_shared_body.txt`, what Node prints for
/// `fetch_shared_body.js`, that gro prints otherwise, with gro's: a blob's
/// bytes are one chunk, where Node gives one for each of its parts.
const SHARED_DIFFERS: &[(&str, &str)] = &[(
    "blob_partly_read",
    r#"[3,[true,false],[true,false],"TypeError"]"#,
)];

/// A response made of another's `body` shares it, as in Node but for
/// [`SHARED_DIFFERS`]: a read, a cancel, or a lock by either is both's, and a
/// clone leaves the other's stream locked by the clone's tee.
#[test]
fn two_responses_of_one_body_share_its_state() {
    assert_is_nodes_but("fetch_shared_body", SHARED_DIFFERS);
}

/// The lines of `fetch_text_stream.txt`, what Node prints for
/// `fetch_text_stream.js`, that gro prints otherwise, by design, with gro's:
/// a chunk that isn't bytes is refused in webidl's words, and a body that
/// can't be read again was read or cancelled.
const TEXT_STREAM_DIFFERS: &[(&str, &str)] = &[
    (
        "read_after",
        r#""TypeError: Body is unusable: Body has already been read or cancelled""#,
    ),
    (
        "not_bytes",
        r#"["TypeError: Failed to execute 'textStream' on 'Response': chunk is not an ArrayBuffer, SharedArrayBuffer, or a view on one"]"#,
    ),
];

/// `textStream` as Node's, but for [`TEXT_STREAM_DIFFERS`]: a character split
/// over chunks comes whole, one byte order mark is dropped, bytes cut short
/// decode as U+FFFD, the response is used, and locked until its source is
/// done with, and the source's failure and the reader's cancel each reach the
/// other end, but for what the source's own cancel does, which the reader
/// neither waits for nor hears of.
#[test]
fn a_text_stream_is_nodes_but_where_it_says() {
    assert_is_nodes_but("fetch_text_stream", TEXT_STREAM_DIFFERS);
}

/// A body whose blob's parts add up past what memory can hold is refused with
/// a `RangeError` by each read of it, as the blob's own read is, and the run
/// goes on: a blob of one 64 MiB part 32,768 times over, 2 TiB by reference.
/// The run is under a data cap, so a build that did allocate it stops there.
#[test]
fn a_body_past_what_memory_holds_is_a_range_error() {
    let run = run_under_a_data_cap("fetch_blob_too_large.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let refused = "RangeError: Array buffer allocation failed";
    assert_eq!(
        run.stdout,
        format!(
            "text={refused}\nbytes={refused}\nblob={refused}\njson={refused}\n\
             arrayBuffer={refused}\nbody={refused}\ncompileStreaming={refused}\nafter=abc\n"
        )
    );
}

/// A response that's kept holds none of its body once its stream has been
/// read or cancelled, by it or by a second response of that stream, and a
/// request none once another is made of it, nor either the iterator its body was
/// read from: under a 1 GiB data cap, each way
/// takes 1.5 GiB of bodies whose requests and responses all stay.
#[test]
fn a_kept_response_lets_go_of_a_body_its_stream_gave() {
    let run = run_under_a_data_cap("fetch_body_released.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "read\ncancelled\ndrained\ndrained_with_a_clone\nread_by_another\ntaken_by_a_request\n\
         iterated\niterated_and_cancelled\n"
    );
}

/// A program's patches of the intrinsics, in place while a body is read,
/// neither get the bytes nor change them: an index setter on
/// `Array.prototype`, a setter on `Object.prototype` of each name a read keeps
/// a chunk under, `Array.prototype[Symbol.iterator]`, and
/// `Promise.prototype.then`. No name a body or its read keeps something under
/// is set through `Object.prototype` at all. A small body's buffer is one
/// others share, so what they got would be another response's bytes too. The
/// setter does get what `Blob`'s own code puts in an array, a copy of the
/// bytes alone.
#[test]
fn a_patch_during_a_read_neither_gets_the_bytes_nor_changes_them() {
    let run = run("fetch_patched_reads.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "stream=streamed 0\niterable=iterated 0\niterable_bytes=it 0\nblob=forblob 0\nblob_stream=forblob 0\ncompile=[object WebAssembly.Module] 0\n\
         instantiate=module,instance 0\ncompile_stream=[object WebAssembly.Module] 0\n\
         kept_by_a_whole_read=forblob []\nkept_by_an_iterable_s_read=a []\nkept_by_a_text_read=forblob []\n\
         kept_for_a_blob=7 []\nblob_index=0\nfrom_blob=ab 0\n"
    );
}

/// The fetch classes call none of the members a program replaced before
/// their script loaded, at its first use of one: the realm's intrinsics',
/// the URL classes', which their bodies and redirects are made with, a
/// blob's `type`, and the streams' and decoders', which `textStream` could
/// be made of. An array of pairs is still read by the iterator the program
/// gave arrays, as any iterable is by its own. A blob's type is the one its
/// response's headers name, whatever an index accessor on `Array.prototype`
/// answers while it's made, and headers iterated under one are iterated
/// whole once the header it kept out changes.
#[test]
fn a_patch_before_the_first_use_reaches_no_fetch_class() {
    let run = run("fetch_patched.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        concat!(
            r#"{"called":[],"iterated":["Array.Symbol(Symbol.iterator)","ArrayIterator.next","#,
            r#""Array.Symbol(Symbol.iterator)","ArrayIterator.next","ArrayIterator.next","#,
            r#""ArrayIterator.next","ArrayIterator.next"],"#,
            r#""a":"1, 3","from_pairs":"4","location":"https://x.test/a%20b","#,
            r#""type":"a/b","types":["x/y;c=\"d\\\"\";e=f","c/d;f=g;charset=e"],"made_again":"a,3;b,2","texts":["a=b+c","a","a","[1]"],"text_stream":"a"}"#,
            "\n"
        )
    );
}

/// `Headers` iterate as a plain sort of what they hold, whatever their
/// length and the order they were given in, after each of a run of random
/// changes, and part way through one.
#[test]
fn headers_iterate_in_order_after_any_change() {
    let run = run("fetch_headers_order.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "true []\n");
}

/// A body that only inherits from a blob or a `URLSearchParams` is a string, as
/// `WebIDL` has it for what isn't one, where Node reads the blob it inherits
/// from. So is a writable or a transform stream, as in Node. What only inherits
/// from a stream, a blob given a stream's prototype among it, is refused with a
/// `TypeError`, where Node reads the stream. A `Response` and a `Request` do the
/// same. A real one is itself however it was made, and so is a proxy of a blob
/// or of a `URLSearchParams`.
#[test]
fn a_body_that_only_inherits_is_a_string_or_refused() {
    let refused = |class: &str| {
        format!(
            "TypeError: Failed to construct '{class}': a body that only inherits from a \
             ReadableStream isn't one: it would be sent as text"
        )
    };
    let run = run("fetch_lookalike.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    // each in its own class's name
    let printed: String = run
        .stdout
        .split_inclusive('\n')
        .map(|line| {
            let class = if line.starts_with("request_") {
                "Request"
            } else {
                "Response"
            };
            line.replace(&refused(class), "refused")
        })
        .collect();
    assert_eq!(
        printed,
        "blob_first=x/y b\n\
         bare=text/plain;charset=UTF-8 [object Object]\n\
         stream_child=refused\n\
         open_stream_child=refused\n\
         stream_grandchild=refused\n\
         stream_prototype_set=refused\n\
         blob_child=text/plain;charset=UTF-8 [object Blob]\n\
         file_child=text/plain;charset=UTF-8 [object File]\n\
         params_child=text/plain;charset=UTF-8 p=1\n\
         blob_as_a_stream=refused\n\
         writable_stream=text/plain;charset=UTF-8 [object WritableStream]\n\
         transform_stream=text/plain;charset=UTF-8 [object TransformStream]\n\
         stream_reader=text/plain;charset=UTF-8 [object ReadableStreamDefaultReader]\n\
         byob_request=text/plain;charset=UTF-8 [object ReadableStreamBYOBRequest]\n\
         stream=null a\n\
         stream_subclass=null a\n\
         stream_branch=null a\n\
         stream_from=null c\n\
         stream_of_a_response=null r\n\
         stream_of_a_transform=null a\n\
         blob=x/y b\n\
         blob_subclass=x/y b\n\
         blob_slice=s/t b\n\
         blob_clone=x/y b\n\
         file=x/z f\n\
         params=application/x-www-form-urlencoded;charset=UTF-8 p=1\n\
         params_subclass=application/x-www-form-urlencoded;charset=UTF-8 p=1\n\
         params_of_a_url=application/x-www-form-urlencoded;charset=UTF-8 u=1\n\
         blob_proxy=x/y b\n\
         params_proxy=application/x-www-form-urlencoded;charset=UTF-8 p=1\n\
         request_stream_child=refused\n\
         request_open_stream_child=refused\n\
         request_stream_grandchild=refused\n\
         request_stream_prototype_set=refused\n\
         request_blob_as_a_stream=refused\n\
         request_bytes_as_a_stream=null b\n\
         request_blob_child=null [object Blob]\n\
         request_params_child=null p=1\n\
         request_transform_stream=null [object TransformStream]\n\
         request_stream=null a\n\
         request_stream_subclass=null a\n\
         request_blob=null b\n\
         request_params=null p=1\n"
    );
}

/// The console prints the fields of a `Request` and a `Response` and never
/// the body, and hides the query and the fragment of either's URL, those of a
/// `location` header and of no other, and each header the word rule names
/// behind `<redacted>`, however it's printed: alone, nested, in a request or a
/// response, as a subclass's, behind a proxy, and as `console.table`'s rows. A
/// program that calls the hook the console calls is handed the same, and `get`
/// returns the value.
#[test]
fn the_console_hides_a_credential_header() {
    let run = run("fetch_console.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let expected = std::fs::read_to_string(fixtures().join("fetch_console.txt")).unwrap();
    assert_eq!(run.stdout, expected);
    assert_eq!(
        run.stderr,
        "Assertion failed: Headers { accept: \"a\", authorization: <redacted> }\n"
    );
    for hidden in ["LEAKED", "BODY"] {
        assert!(!run.stdout.contains(hidden), "{hidden}: {}", run.stdout);
    }
}

/// The console prints a `URL` with its password behind `<redacted>`, in its
/// `href` and alone, and a `URLSearchParams` with each value whose name can mean
/// a credential the same, however it's printed: alone, nested, on an error, as
/// a subclass's, behind a proxy, and as `console.table`'s rows. An empty password
/// is left as it is, and only what's printed changes: the program reads every
/// value, and one printed by Node's own hook is hidden too.
#[test]
fn the_console_hides_a_credential_in_a_url() {
    let run = run("url_console.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let expected = std::fs::read_to_string(fixtures().join("url_console.txt")).unwrap();
    assert_eq!(run.stdout, expected);
    for printed in [&run.stdout, &run.stderr] {
        assert!(printed.contains("<redacted>"), "{printed}");
        assert!(!printed.contains("LEAKED"), "{printed}");
    }
}

/// The lines of `url_invalid.txt`, what Node prints for `url_invalid.js`, that
/// gro prints otherwise, by design: an error has no `code`, nor an `input` or a
/// `base` holding what it was given, which can hold a credential.
const INVALID_DIFFERS: &[(&str, &str)] = &[
    ("new", INVALID_URL),
    ("new_relative", INVALID_URL),
    ("new_with_base", INVALID_URL),
    ("new_with_bad_base", INVALID_URL),
    ("set_href", INVALID_URL),
];
const INVALID_URL: &str = r#"TypeError ["message","stack"] Invalid URL"#;

/// The error for a URL that isn't one says so and holds none of it, nor of its
/// base, in its message, its `stack`, or a property, however the URL is given.
#[test]
fn an_invalid_url_s_error_prints_none_of_it() {
    assert_is_nodes_but("url_invalid", INVALID_DIFFERS);
}

/// A URL's `searchParams` holds the query its `search` or `href` was set to,
/// however many parameters that has, and stays the one object.
#[test]
fn a_long_query_reaches_a_url_s_search_params() {
    let run = run("url_search_long.js");
    assert_eq!((run.code, run.stderr.as_str()), (0, ""));
    assert_eq!(
        run.stdout,
        "true 200000 s0 s199999\ntrue 200000 h0 h199999\ntrue 2 x y\nx\nb\nc\n0\n"
    );
}

/// The report of a `new URL` nothing catches prints none of the text it was
/// given.
#[test]
fn an_uncaught_invalid_url_is_not_printed() {
    let run = run("url_invalid_uncaught.js");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    let first = run.stderr.lines().next();
    assert_eq!(
        first,
        Some("error: Uncaught (in promise) TypeError: Invalid URL")
    );
    assert!(!run.stderr.contains("LEAKED"), "{}", run.stderr);
}

/// The report of an error nothing catches prints nothing of the `URL` and the
/// `URLSearchParams` it carries.
#[test]
fn an_uncaught_error_s_urls_are_not_printed() {
    let run = run("url_uncaught.js");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: failed\n    at {}/url_uncaught.js:2:21\n\
             Caused by: [object URL]\n",
            fixtures_frame_url()
        )
    );
}

/// No member of a prototype, and no accessor on `Object.prototype` or
/// `Array.prototype`, that a program replaced runs while the script that hides
/// what a `URL` and a `URLSearchParams` hold loads and prints them, so none sees
/// a hidden value.
#[test]
fn nothing_of_the_program_s_runs_while_a_url_is_printed() {
    let run = run("url_print_patched.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        "{\"printed\":\"URLSearchParams { a => 1, token => ? }\",\"by_params\":0,\"called\":[],\
         \"href\":\"https://user:<redacted>@x.test/?a=b\",\"count\":5}\n"
    );
}

/// The report of an error nothing catches prints no header of the
/// `Headers` it carries: neither its fields nor what its cause holds.
#[test]
fn an_uncaught_error_s_headers_are_not_printed() {
    let run = run("fetch_uncaught.js");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: failed\n    at {}/fetch_uncaught.js:4:21\n\
             Caused by: #<Headers>\n",
            fixtures_frame_url()
        )
    );
}
