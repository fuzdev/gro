//! `Request` beyond the web-platform-tests (`tests/wpt.rs`): what gro does
//! where Node does otherwise.

use crate::fetch_classes::assert_is_nodes_but;
use crate::run;

/// The lines of `fetch_request.txt`, what Node prints for
/// `fetch_request.js`, that gro prints otherwise, by design, with gro's:
///
/// - none of the fields that tell a browser how to fetch exist, nor does
///   `formData()`, and one set in an `init` is ignored once its type is
///   checked, so `no-cors` allows any method and `keepalive` a stream
/// - the values that ask for a check gro doesn't make are refused: a non-empty
///   `integrity`, a `mode` of `same-origin`, and a `cache` of
///   `only-if-cached`, in any mode
/// - an error names what failed and what's wrong, in webidl's words where
///   webidl makes it, and prints none of a URL, a header's value, a value
///   that's none of its enumeration's, or a method or a header's name that
///   isn't one but for its first bad character and that one's place, since each
///   can hold a credential; Node prints all five
/// - an `init`'s members are read in `WebIDL`'s order, with none of Node's
///   own among them
/// - a method the spec doesn't normalize keeps its case, `query` too, which
///   Node puts in upper case
/// - a body can't be a `SharedArrayBuffer` or a view on one, which another
///   thread could change while it's copied
/// - a body that's locked, and unread, says so, and one that can't be read
///   again was read or cancelled
/// - a request's signal is a dependent one, as the DOM spec has it: its
///   source's own listeners run before its own, and in the order the requests
///   were made, a listener added while the source's run among them
/// - an object that inherits from a signal isn't one: its abort would never
///   reach the request
const DIFFERS: &[(&str, &str)] = &[
    ("has_cache", "false"),
    ("has_credentials", "false"),
    ("has_destination", "false"),
    ("has_duplex", "false"),
    ("has_integrity", "false"),
    ("has_isHistoryNavigation", "false"),
    ("has_isReloadNavigation", "false"),
    ("has_keepalive", "false"),
    ("has_mode", "false"),
    ("has_referrer", "false"),
    ("has_referrerPolicy", "false"),
    ("has_formData", "false"),
    ("url_refused_empty", NOT_ABSOLUTE),
    ("url_refused_relative", NOT_ABSOLUTE),
    (
        "url_refused_bad_host",
        "threw TypeError TypeError undefined: Failed to construct 'Request': Argument 1 is not a valid URL",
    ),
    ("url_refused_user", HAS_CREDENTIALS),
    ("url_refused_password", HAS_CREDENTIALS),
    ("url_refused_both", HAS_CREDENTIALS),
    ("url_refused_other_scheme", HAS_CREDENTIALS),
    ("url_refused_undefined", NOT_ABSOLUTE),
    ("url_refused_null", NOT_ABSOLUTE),
    ("url_refused_child", NOT_ABSOLUTE),
    ("url_refused_proxy", NOT_ABSOLUTE),
    (
        "no_arguments",
        "threw TypeError TypeError ERR_MISSING_ARGS: Failed to construct 'Request': 1 argument required, but only 0 present",
    ),
    (
        "methods",
        r#"["GET","HEAD","POST","PUT","DELETE","OPTIONS","Patched","PATCH","query","!#$%&'*+-.^_`|~9","connected"]"#,
    ),
    (
        "method_empty",
        "threw TypeError TypeError undefined: Failed to construct 'Request': Invalid method: it is empty",
    ),
    (
        "method_space",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid method: character 2 is " ""#,
    ),
    (
        "method_newline",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid method: character 4 is "\u{a}""#,
    ),
    (
        "method_colon",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid method: character 14 is ":""#,
    ),
    (
        "method_wide",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'method' of 'RequestInit' (Argument 2) is not a valid ByteString",
    ),
    (
        "method_latin",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid method: character 1 is "\u{e9}""#,
    ),
    (
        "method_connect",
        "threw TypeError TypeError undefined: Failed to construct 'Request': the method CONNECT isn't allowed",
    ),
    (
        "method_trace",
        "threw TypeError TypeError undefined: Failed to construct 'Request': the method TRACE isn't allowed",
    ),
    (
        "method_track",
        "threw TypeError TypeError undefined: Failed to construct 'Request': the method TRACK isn't allowed",
    ),
    ("method_symbol", IS_A_SYMBOL),
    (
        "members_read",
        r#"["body","cache","credentials","duplex","headers","integrity","keepalive","method","mode","priority","redirect","referrer","referrerPolicy","signal","window"]"#,
    ),
    ("conversions", NOT_ABSOLUTE),
    ("init_number", NOT_A_DICTIONARY),
    ("init_string", NOT_A_DICTIONARY),
    (
        "cache_only-if-cached",
        "threw TypeError TypeError undefined: Failed to construct 'Request': cache 'only-if-cached' isn't supported: the request would go to the network",
    ),
    (
        "cache_Default",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'cache' of 'RequestInit' (Argument 2) is not a valid RequestCache",
    ),
    (
        "credentials_",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'credentials' of 'RequestInit' (Argument 2) is not a valid RequestCredentials",
    ),
    (
        "duplex_full",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'duplex' of 'RequestInit' (Argument 2) is not a valid RequestDuplex",
    ),
    (
        "mode_navigate",
        "threw TypeError TypeError undefined: Failed to construct 'Request': mode 'navigate' isn't allowed",
    ),
    ("mode_same-origin", SAME_ORIGIN),
    (
        "mode_websocket",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'mode' of 'RequestInit' (Argument 2) is not a valid RequestMode",
    ),
    (
        "priority_urgent",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'priority' of 'RequestInit' (Argument 2) is not a valid RequestPriority",
    ),
    (
        "redirect_FOLLOW",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'redirect' of 'RequestInit' (Argument 2) is not a valid RequestRedirect",
    ),
    (
        "referrerPolicy_never",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'referrerPolicy' of 'RequestInit' (Argument 2) is not a valid ReferrerPolicy",
    ),
    ("referrer_/SECRET", BAD_REFERRER),
    ("referrer_http://[SECRET", BAD_REFERRER),
    (
        "integrity_sha256-abc",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'integrity' isn't supported: the response would go unchecked",
    ),
    (
        "window_1",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'window' can only be null",
    ),
    (
        "redirect_null",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'redirect' of 'RequestInit' (Argument 2) is not a valid RequestRedirect",
    ),
    ("mode_symbol", IS_A_SYMBOL),
    ("cached_same_origin", SAME_ORIGIN),
    ("no_cors_put", r#"returned "PUT""#),
    ("first_url", NOT_ABSOLUTE),
    (
        "first_window",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'window' can only be null",
    ),
    (
        "first_mode",
        "threw TypeError TypeError undefined: Failed to construct 'Request': mode 'navigate' isn't allowed",
    ),
    (
        "first_method",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid method: character 2 is " ""#,
    ),
    (
        "first_header",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid header name: character 2 is " ""#,
    ),
    ("first_get_body", BODY_WITH_GET),
    (
        "first_duplex",
        "threw TypeError TypeError undefined: Failed to construct 'Request': a body that is a stream needs 'duplex' to be 'half'",
    ),
    ("body_with_GET", BODY_WITH_GET),
    (
        "body_with_HEAD",
        "threw TypeError TypeError undefined: Failed to construct 'Request': a request with method HEAD can't have a body",
    ),
    ("body_with_get", BODY_WITH_GET),
    ("body_with_undefined", BODY_WITH_GET),
    ("body_symbol", IS_A_SYMBOL),
    (
        "body_shared",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'body' of 'RequestInit' (Argument 2) is a SharedArrayBuffer, which is not allowed",
    ),
    (
        "body_shared_view",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'body' of 'RequestInit' (Argument 2) is a view on a SharedArrayBuffer, which is not allowed",
    ),
    (
        "body_locked_stream",
        "threw TypeError TypeError undefined: Failed to construct 'Request': the stream is locked",
    ),
    (
        "body_cancelled_stream",
        "threw TypeError TypeError undefined: Failed to construct 'Request': the stream has already been read or cancelled",
    ),
    ("stream_kept_alive", "returned {}"),
    ("used_text", REJECTED_AS_READ),
    ("used_clone", THREW_AS_READ),
    ("used_text_stream", THREW_AS_READ),
    (
        "held_text",
        "rejected TypeError TypeError undefined: Body is unusable: Body is locked",
    ),
    (
        "held_clone",
        "threw TypeError TypeError undefined: Body is unusable: Body is locked",
    ),
    (
        "text_stream_of_text",
        "rejected TypeError TypeError ERR_INVALID_ARG_TYPE: Failed to execute 'textStream' on 'Request': chunk is not an ArrayBuffer, SharedArrayBuffer, or a view on one",
    ),
    (
        "headers_bad_name",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid header name: character 14 is ":""#,
    ),
    (
        "headers_bad_value",
        r#"threw TypeError TypeError undefined: Failed to construct 'Request': Invalid value for header "a""#,
    ),
    (
        "headers_null",
        "threw TypeError TypeError undefined: Failed to construct 'Request': 'headers' of 'RequestInit' (Argument 2) can not be converted to sequence or record",
    ),
    ("taken_again", THREW_AS_READ),
    ("taken_read", REJECTED_AS_READ),
    (
        "through_byob",
        "threw TypeError TypeError undefined: Cannot use a BYOB reader with a non-byte stream",
    ),
    ("signal_order", r#"["source","one","two","of_one"]"#),
    ("signal_listened_late", r#"["source true","request"]"#),
    ("signal_number", NOT_A_SIGNAL),
    ("signal_string", NOT_A_SIGNAL),
    ("signal_object", NOT_A_SIGNAL),
    ("signal_controller", NOT_A_SIGNAL),
    ("signal_fake", NOT_A_SIGNAL),
    ("signal_child", NOT_A_SIGNAL),
    ("receiver_method", THREW_ON_RECEIVER),
    ("receiver_url", THREW_ON_RECEIVER),
    ("receiver_headers", THREW_ON_RECEIVER),
    ("receiver_redirect", THREW_ON_RECEIVER),
    ("receiver_signal", THREW_ON_RECEIVER),
    ("receiver_body", THREW_ON_RECEIVER),
    ("receiver_bodyUsed", THREW_ON_RECEIVER),
    ("receiver_clone", THREW_ON_RECEIVER),
    ("receiver_text", REJECTED_ON_RECEIVER),
    ("receiver_json", REJECTED_ON_RECEIVER),
    ("receiver_bytes", REJECTED_ON_RECEIVER),
    ("receiver_arrayBuffer", REJECTED_ON_RECEIVER),
    ("receiver_blob", REJECTED_ON_RECEIVER),
    ("receiver_textStream", THREW_ON_RECEIVER),
];

const NOT_ABSOLUTE: &str = "threw TypeError TypeError undefined: Failed to construct 'Request': Argument 1 is not an absolute URL";
const HAS_CREDENTIALS: &str = "threw TypeError TypeError undefined: Failed to construct 'Request': the URL has a username or a password, which isn't allowed";
const BODY_WITH_GET: &str = "threw TypeError TypeError undefined: Failed to construct 'Request': a request with method GET can't have a body";
const SAME_ORIGIN: &str = "threw TypeError TypeError undefined: Failed to construct 'Request': mode 'same-origin' isn't supported: the request's origin would go unchecked";
const BAD_REFERRER: &str = "threw TypeError TypeError undefined: Failed to construct 'Request': 'referrer' is not an absolute URL";
const NOT_A_SIGNAL: &str = "threw TypeError TypeError undefined: Failed to construct 'Request': 'signal' of 'RequestInit' (Argument 2) is not of type AbortSignal";
const IS_A_SYMBOL: &str =
    "threw TypeError TypeError undefined: Cannot convert a Symbol value to a string";
const NOT_A_DICTIONARY: &str = "threw TypeError TypeError undefined: Failed to construct 'Request': Argument 2 can not be converted to a dictionary";
const THREW_AS_READ: &str = "threw TypeError TypeError undefined: Body is unusable: Body has already been read or cancelled";
const REJECTED_AS_READ: &str = "rejected TypeError TypeError undefined: Body is unusable: Body has already been read or cancelled";
const THREW_ON_RECEIVER: &str =
    "threw TypeError TypeError ERR_INVALID_THIS: Value of \"this\" must be of type Request";
const REJECTED_ON_RECEIVER: &str =
    "rejected TypeError TypeError ERR_INVALID_THIS: Value of \"this\" must be of type Request";

/// `Request` as Node's, but for [`DIFFERS`].
#[test]
fn a_request_is_nodes_but_where_it_says() {
    assert_is_nodes_but("fetch_request", DIFFERS);
}

/// `Request` calls none of the members a program replaced before its script
/// loaded, at its first use: the realm's intrinsics', the URL classes', a
/// blob's, an `AbortSignal`'s, and the streams', which reading another
/// request's stream could be made of. The body and the abort's reason each
/// arrive whole.
#[test]
fn a_patch_before_the_first_use_reaches_no_request() {
    let run = run("fetch_request_patched.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        concat!(
            r#"{"called":[],"method":"POST","same_signal":false,"a":"1","#,
            r#""type":"application/x-www-form-urlencoded;charset=UTF-8","#,
            r#""texts":["a=b+c","a","a=b+c","a","a","a"],"text_stream":"a","#,
            r#""reasons":["why","why","why","why","why"]}"#,
            "\n"
        )
    );
}

/// The lines of `fetch_iterable.txt`, what Node prints for
/// `fetch_iterable.js`, that gro prints otherwise, by design, with gro's:
///
/// - a method that isn't one makes no iterable: the body is a string
/// - nothing of an iterable runs until its body is read or cancelled, where
///   Node opens it at once and asks for a chunk ahead of each read
/// - a request made of another takes its unread iterable, and reads none of it
/// - a chunk is a `Uint8Array` or a string alone, and the stream is of
///   `Uint8Array`s, the program's own chunk copied, which a BYOB reader reads
/// - an iterable cancelled unread is opened to be ended, and a cancel fails as
///   the iterator's `return` does
/// - one its own code cancels as it's opened is ended too, and never asked for
///   a chunk
/// - a refusal is in gro's words
const ITERABLE_DIFFERS: &[(&str, &str)] = &[
    (
        "response_no_method",
        r#"["text/plain;charset=UTF-8","[object Object]"]"#,
    ),
    (
        "response_body",
        r#"[true,true,true,[["Uint8Array",97],["Uint8Array",98]]]"#,
    ),
    (
        "request_no_method",
        r#"["text/plain;charset=UTF-8","[object Object]"]"#,
    ),
    (
        "request_body",
        r#"[true,true,true,[["Uint8Array",97],["Uint8Array",98]]]"#,
    ),
    (
        "request_without_duplex",
        "threw TypeError: Failed to construct 'Request': a body that is a stream needs 'duplex' to be 'half'",
    ),
    (
        "request_with_get",
        "threw TypeError: Failed to construct 'Request': a request with method GET can't have a body",
    ),
    (
        "response_with_204",
        "threw TypeError: Failed to construct 'Response': a response with status 204 can't have a body",
    ),
    ("method_reads", r#"["a","a",2]"#),
    ("runs_when_made", "[]"),
    ("runs_when_body", "[]"),
    ("runs_when_locked", "[]"),
    ("runs_when_cloned", "[]"),
    ("runs_when_rewrapped", "[]"),
    ("runs_when_request_of_a_request", "[]"),
    ("runs_when_one_read", r#"["open","next 0"]"#),
    (
        "refused_get",
        "threw TypeError: Failed to construct 'Request': a request with method GET can't have a body",
    ),
    (
        "chunk_array_buffer",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_data_view",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_uint16",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_string_object",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_array",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_number",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_null",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_undefined",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    (
        "chunk_object",
        r#"["TypeError: Received non-Uint8Array chunk",4,"return"]"#,
    ),
    ("chunk_is_the_program_s", "[1,97,false]"),
    ("chunk_of_a_byob_reader", "[[97,98],[99],[100]]"),
    (
        "no_iterator",
        "rejected TypeError: Result of the Symbol.asyncIterator method is not an object",
    ),
    (
        "no_result",
        "rejected TypeError: Iterator result is not an object",
    ),
    ("open_throws", "rejected RangeError: mine"),
    ("cancelled_unread", r#"["open","return why"]"#),
    (
        "cancelled_by_its_method",
        r#"[{"done":true},["return why"]]"#,
    ),
    (
        "cancelled_by_its_next_getter",
        r#"[{"done":true},["return why"]]"#,
    ),
    (
        "cancelled_by_its_next",
        r#"[{"done":true},["next","return why"]]"#,
    ),
    (
        "cancelled_by_its_done",
        r#"[{"done":true},["next","return why"]]"#,
    ),
    (
        "cancelled_by_its_value",
        r#"[{"done":true},["next","return why"]]"#,
    ),
    ("cancelled_return_rejects", "rejected RangeError: mine"),
    (
        "cancelled_return_gives_nothing",
        "rejected TypeError: Iterator result is not an object",
    ),
    (
        "bad_chunk_return_rejects",
        "rejected TypeError: Received non-Uint8Array chunk",
    ),
];

/// An async iterable is a stream as the body of a request or a response, as
/// in Node but for [`ITERABLE_DIFFERS`]: what's one is told by its method
/// alone, before any `toString`, and what `WebIDL` names, a stream, a blob,
/// bytes, or a `URLSearchParams`, is itself whatever it iterates as. A
/// failure is the program's own error, and an early end calls `return`.
#[test]
fn an_async_iterable_body_is_nodes_but_where_it_says() {
    assert_is_nodes_but("fetch_iterable", ITERABLE_DIFFERS);
}
