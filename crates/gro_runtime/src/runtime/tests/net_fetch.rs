//! `net.fetch` on started runtimes, against servers of the tests' own on
//! loopback: the cases both runtimes run, and what only this one does.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::host::later::testing::{
    drain, drain_within, event_loop, pending, prepare, recorded, results, run,
};
use crate::host::net::client::testing::site::Site;
use crate::host::net::client::testing::tls_server::{Certificate, Serving, accept};
use crate::host::net::client::testing::{cases, define, install};
use crate::host::net::client::{Reached, child_net};
use crate::host::net::connect::{Connector, TIME_LIMITS, TimeLimits};
use crate::host::net::dial::Dialer;
use crate::host::net::hosts::Hosts;
use crate::host::net::http1::waiting::WaitLimits;
use crate::host::net::loopback::ProgramLoopback;
use crate::host::net::testing::{block_on, full_listener, trusting_ours};
use crate::{NetGrant, SpawnGrant};

/// The JS these tests define beside the shared cases: `note`, which records how a
/// promise settled.
const NET: &str = r"
globalThis.shown = (error) => error instanceof Error
	? `${error.name}: ${error.message}${error.cause === undefined ? '' : ` < ${error.cause?.message ?? error.cause}`}`
	: [error];
globalThis.note = (label, promise) => promise.then(
	(value) => { results[label] = value === undefined ? 'undefined' : value; },
	(error) => { results[label] = shown(error); },
);
globalThis.text = (response) => response.text();
";

/// What a run in no box reaches.
fn unconfined() -> Reached {
    in_process(Hosts::unconfined())
}

/// What a run of `hosts` would, were it in no box.
fn in_process(hosts: Hosts) -> Reached {
    Reached {
        dialer: Arc::new(Dialer::InProcess(Connector::new(
            hosts.clone(),
            trusting_ours(),
            TIME_LIMITS,
        ))),
        hosts,
    }
}

/// The authority of a run granted `hosts` and nothing else.
fn granting(hosts: Hosts) -> Authority {
    Authority::confined(Grants {
        net: Some(NetGrant {
            hosts: Box::new(hosts),
        }),
        ..Grants::default()
    })
}

/// Runs `test` on a run's runtime, started as `start` says, with a global `net`
/// that reaches what `reached` gives and [`NET`], over an event loop of its own.
fn on_net_from<R: Send + 'static>(
    start: Start,
    name: &str,
    reached: fn() -> Reached,
    test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime) -> R + Send + 'static,
) -> R {
    let snapshot = (start == Start::Snapshot).then(child_snapshot);
    on_loader(&format!("net_{name}_{start:?}"), move |loader| {
        let event_loop = event_loop();
        let (runtime, result) = {
            let _entered = event_loop.enter();
            let Reached { hosts, dialer } = reached();
            let mut runtime = start_runtime(
                snapshot,
                Some(crate::test_support::web_scripts()),
                ConsoleOptions::default(),
                HostState {
                    authority: granting(hosts),
                    ..HostState::default()
                },
                loader,
            )
            .unwrap();
            install(&mut runtime, dialer).unwrap();
            prepare(&mut runtime, &[]);
            run(&mut runtime, NET);
            let result = test(&mut runtime, &event_loop);
            (runtime, result)
        };
        drop(SpentRuntime::new(runtime, event_loop));
        result
    })
}

fn on_net<R: Send + 'static>(
    name: &str,
    test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime) -> R + Send + 'static,
) -> R {
    on_net_from(Start::Source, name, unconfined, test)
}

/// Defines `origin`s as the globals `a` and `b`.
fn sites(runtime: &mut JsRuntime) -> [Site; 2] {
    let sites = [Site::start().unwrap(), Site::start().unwrap()];
    let [a, b] = &sites;
    run(
        runtime,
        &format!(
            "globalThis.a = 'http://{}'; globalThis.b = 'http://{}';",
            a.host, b.host
        ),
    );
    sites
}

/// How many fetches' tasks run.
fn under_way(runtime: &mut JsRuntime) -> usize {
    read_run(runtime, |run| run.net.under_way())
}

/// Each case both runtimes run gives what the Node module gives, but where
/// `net_fetch_differences.json` says, and leaves nothing behind.
#[test]
fn each_case_is_as_the_node_module_has_it() {
    for is_tls in [false, true] {
        each_case_is_as_expected(is_tls);
    }
}

fn each_case_is_as_expected(is_tls: bool) {
    let (got, left) = on_net("cases", move |runtime, event_loop| {
        run(
            runtime,
            &format!("globalThis.cases = {}", cases::SOURCE.trim_end()),
        );
        let mut got = serde_json::Map::new();
        let mut left = Vec::new();
        for case in cases::expected().keys() {
            let sites = cases::Sites::start(is_tls).unwrap();
            let value = recorded(
                runtime,
                event_loop,
                &format!("note('got', cases.{case}({{ net, {} }}))", sites.members()),
            );
            let value = sites.named(&value["got"].to_string());
            got.insert(case.clone(), serde_json::from_str(&value).unwrap());
            left.push(under_way(runtime));
        }
        assert_eq!(
            script_json(runtime, "JSON.stringify(Object.keys(cases).length)"),
            got.len()
        );
        (got, left)
    });
    if let Some(path) = std::env::var_os("GRO_TEST_NET_FETCH_GOT") {
        std::fs::write(path, serde_json::to_string_pretty(&got).unwrap()).unwrap();
    }
    assert!(left.iter().all(|left| *left == 0), "{left:?}");
    for (case, expected) in cases::expected() {
        assert_eq!(got[&case], expected, "{case}, by TLS: {is_tls}");
    }
}

/// What a `net` gives on a runtime started as `start` says, for the snapshot's
/// child.
pub(super) fn net_fetches(start: Start) -> Value {
    on_net_from(start, "fetches", unconfined, |runtime, event_loop| {
        let _sites = sites(runtime);
        recorded(
            runtime,
            event_loop,
            "const body = new ReadableStream({ start(c) { c.enqueue(new Uint8Array([97])); c.close(); } });
note('text', net.fetch(`${a}/ok`).then(text));
note('stream', net.fetch(`${a}/ok`, { method: 'POST', body, duplex: 'half' }).then(text));
note('narrowed', net.narrow({ hosts: ['b.test'] }).fetch(a).catch((error) => error.name));",
        )
    })
}

#[test]
fn a_fetch_is_the_same_from_the_snapshot() {
    for start in STARTS {
        assert_eq!(
            probed("net_fetches", start),
            json!({ "text": "ok", "stream": "ok", "narrowed": "NetError" }),
            "{start:?}"
        );
    }
}

/// An abort ends a fetch where it is, with the reason itself: as it connects, as
/// it sends more than the server takes, before the head, and as its body is
/// read. The run then ends, so nothing waits any more, and the server sees the
/// connection close.
#[test]
fn an_abort_leaves_nothing_behind() {
    let (_listener, _held, full) = block_on(full_listener());
    on_net("aborts", move |runtime, event_loop| {
        let _sites = sites(runtime);
        for (stage, fetch, left) in [
            (
                "connecting",
                format!("net.fetch('http://127.0.0.1:{full}/', {{ signal }})"),
                0,
            ),
            (
                "sending",
                "net.fetch(`${a}/early_unread`, { method: 'POST', body: new Uint8Array(1 << 26), signal })
                    .then((response) => response.text())"
                    .to_owned(),
                0,
            ),
            (
                "waiting",
                "net.fetch(`${a}/stall`, { signal })".to_owned(),
                1,
            ),
            (
                "reading",
                "net.fetch(`${a}/half`, { signal }).then((response) => response.text())".to_owned(),
                2,
            ),
            (
                "streaming",
                "net.fetch(`${a}/half`, { signal }).then(async (response) => {
                    for await (const chunk of response.body);
                })"
                .to_owned(),
                3,
            ),
        ] {
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "{{
    const controller = new AbortController();
    const {{ signal }} = controller;
    globalThis.reason = new Error('why');
    setTimeout(() => controller.abort(reason), 60);
    note('is_reason', {fetch}.then(() => 'answered', (error) => error === reason));
}}"
                ),
            );
            assert_eq!(got, json!({ "is_reason": true }), "{stage}");
            assert_eq!(under_way(runtime), 0, "{stage}");
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "note('left', (async () => {{
    for (;;) if (Number(await (await net.fetch(`${{a}}/left`)).text()) === {left}) return true;
}})())"
                ),
            );
            assert_eq!(got, json!({ "left": true }), "{stage}");
        }
    });
}

/// A request's stream is asked for a chunk only as the connection takes the last,
/// it's cancelled once nothing more of it is wanted, with the reason of an abort,
/// and what it isn't is refused.
#[test]
fn a_stream_is_read_as_it_s_sent() {
    on_net("uploads", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "globalThis.stream = (seen, chunk) => new ReadableStream({
    pull(controller) { seen.pulls++; controller.enqueue(chunk); },
    cancel(reason) { seen.cancelled = [reason === undefined ? 'nothing' : reason]; },
}, { highWaterMark: 0 });
globalThis.post = (url, seen, chunk, signal) =>
    net.fetch(url, { method: 'POST', body: stream(seen, chunk), duplex: 'half', signal });",
        );
        let got = recorded(
            runtime,
            event_loop,
            "const seen = { aborted: { pulls: 0 }, unconnected: { pulls: 0 }, wrong: { pulls: 0 }, left: { pulls: 0 } };
const controller = new AbortController();
note('aborted', post(`${a}/half`, seen.aborted, new Uint8Array(1 << 20), controller.signal));
setTimeout(() => controller.abort('why'), 200);
note('unconnected', post('http://127.0.0.1:2/', seen.unconnected, new Uint8Array(1)));
note('wrong', post(`${a}/ok`, seen.wrong, 'text'));
note('seen', new Promise((resolve) => setTimeout(() => resolve(seen), 400)));",
        );
        assert_eq!(got["aborted"], json!(["why"]));
        assert_eq!(
            got["unconnected"],
            "TypeError: fetch failed < failed to connect to 127.0.0.1:2: Connection refused (os error 111)"
        );
        assert_eq!(
            got["wrong"],
            "TypeError: fetch failed < Received non-Uint8Array chunk"
        );
        assert_eq!(got["seen"]["aborted"]["cancelled"], json!(["why"]));
        assert!(got["seen"]["aborted"]["pulls"].as_u64().unwrap() > 1);
        assert_eq!(
            got["seen"]["unconnected"],
            json!({ "pulls": 0, "cancelled": ["nothing"] })
        );
        assert_eq!(got["seen"]["wrong"]["pulls"], 1);
        // a server that takes none holds the stream back, past what the
        // kernel's buffers have room for
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = recorded(
            runtime,
            event_loop,
            &format!(
                "const held = {{ pulls: 0 }};
const stop = new AbortController();
note('held', post('http://127.0.0.1:{port}/', held, new Uint8Array(1 << 20), stop.signal));
setTimeout(() => stop.abort('enough'), 300);
note('pulls', new Promise((resolve) => setTimeout(() => resolve(held.pulls), 350)));"
            ),
        );
        assert_eq!(got["held"], json!(["enough"]));
        assert!(got["pulls"].as_u64().unwrap() < 64, "{got}");
    });
}

/// An async iterable sent as a request's body is ended by its iterator's
/// `return` once nothing more of it is wanted, an abort's reason handed to it: one
/// between chunks, one whose `next` never settles, and one never asked for a
/// chunk. A chunk that isn't one ends it too.
#[test]
fn an_iterable_is_ended_as_its_upload_is() {
    on_net("iterable_uploads", |runtime, event_loop| {
        let _sites = sites(runtime);
        let got = recorded(
            runtime,
            event_loop,
            "const logs = { sending: [], stuck: [], unconnected: [], wrong: [] };
const post = (name, url, next, signal) => note(name, net.fetch(url, { method: 'POST', duplex: 'half', signal, body: {
    [Symbol.asyncIterator]() {
        const log = logs[name];
        log.push('open');
        return {
            next() { if (log.at(-1) !== 'next') log.push('next'); return next(); },
            return(reason) { log.push(['return', reason === undefined ? 'nothing' : String(reason)]); return {}; },
        };
    },
} }));
const controller = new AbortController();
const chunk = new Uint8Array(1 << 20);
post('sending', `${a}/half`, async () => ({ value: chunk }), controller.signal);
post('stuck', `${a}/half`, () => new Promise(() => {}), controller.signal);
post('unconnected', 'http://127.0.0.1:2/', async () => ({ value: 'a' }));
post('wrong', `${a}/ok`, async () => ({ value: 1 }));
setTimeout(() => controller.abort('why'), 200);
note('logs', new Promise((resolve) => setTimeout(() => resolve(logs), 500)));",
        );
        assert_eq!(got["sending"], json!(["why"]));
        assert_eq!(got["stuck"], json!(["why"]));
        assert_eq!(
            got["wrong"],
            "TypeError: fetch failed < Received non-Uint8Array chunk"
        );
        assert_eq!(
            got["logs"],
            json!({
                "sending": ["open", "next", ["return", "why"]],
                "stuck": ["open", "next", ["return", "why"]],
                "unconnected": ["open", ["return", "nothing"]],
                "wrong": ["open", "next", ["return", "TypeError: Received non-Uint8Array chunk"]],
            })
        );
        assert_eq!(under_way(runtime), 0);
    });
}

/// The rest of a request answered before its end is sent while its response is
/// held, read or not, holds the run open until it is, and ends with an abort,
/// whose reason nobody has to hear.
#[test]
fn the_rest_of_an_answered_request_is_sent() {
    on_net("rest", |runtime, event_loop| {
        let _sites = sites(runtime);
        let start = "globalThis.seen = [];
globalThis.slow = (seen, signal) => net.fetch(`${a}/early`, { method: 'POST', duplex: 'half', signal, body: new ReadableStream({
    async pull(controller) {
        await new Promise((resolve) => setTimeout(resolve, 10));
        if (seen.push(1) === 20) controller.close();
        else controller.enqueue(new Uint8Array([97]));
    },
    cancel(reason) { seen.push(reason); },
}) });";
        run(runtime, start);
        let got = recorded(
            runtime,
            event_loop,
            "note('status', slow(seen).then((response) => [(globalThis.held = response).status, seen.length < 20]));",
        );
        assert_eq!(got, json!({ "status": [200, true] }));
        assert_eq!(
            script_json(runtime, "JSON.stringify(seen)"),
            json!(vec![1; 20])
        );
        assert_eq!(under_way(runtime), 0);
        let got = recorded(
            runtime,
            event_loop,
            "const stop = new AbortController();
const cut = [];
note('cut', slow(cut, stop.signal).then(async (response) => {
    stop.abort('why');
    const read = await response.text().catch((error) => error);
    return [read, cut.at(-1), cut.length < 20];
}));",
        );
        assert_eq!(got, json!({ "cut": ["why", "why", true] }));
        assert_eq!(under_way(runtime), 0);
    });
}

/// The rest of a request is sent whole though its response is let go of and
/// collections come, and stops once the response's body is cancelled.
#[test]
fn a_collected_response_cuts_no_request() {
    on_net("let_go", |runtime, event_loop| {
        let _sites = sites(runtime);
        for (then, sent) in [("status", 20), ("body.cancel()", 0)] {
            run(
                runtime,
                &format!(
                    "results = {{}};
globalThis.seen = {{ pulls: 0 }};
note('answered', net.fetch(`${{a}}/early`, {{ method: 'POST', duplex: 'half', body: new ReadableStream({{
    async pull(controller) {{
        await new Promise((resolve) => setTimeout(resolve, 20));
        if (++seen.pulls === 20) controller.close();
        else controller.enqueue(new Uint8Array([97]));
    }},
    cancel() {{ seen.cancelled = true; }},
}}, {{ highWaterMark: 0 }}) }}).then((response) => {{ response.{then}; }}));"
                ),
            );
            let from = std::time::Instant::now();
            while !drain_within(runtime, event_loop, Duration::from_millis(10)) {
                assert!(from.elapsed() < Duration::from_secs(20), "{then}");
                runtime.v8_isolate().low_memory_notification();
            }
            let seen = script_json(runtime, "JSON.stringify(seen)");
            if sent == 0 {
                assert_eq!(seen["cancelled"], true, "{seen}");
            } else {
                assert_eq!(seen, json!({ "pulls": sent }));
            }
            assert_eq!(under_way(runtime), 0);
        }
    });
}

/// A reader's `closed` settles with no read pending when the server ends the
/// body, where Node never has it settle, and when what came doesn't decode. A
/// body with more to come than the chunk held leaves it pending, and the run
/// free to end.
#[test]
fn closed_settles_as_the_server_ends_the_body() {
    on_net("closed", |runtime, event_loop| {
        let _sites = sites(runtime);
        let got = recorded(
            runtime,
            event_loop,
            "const watch = async (path, reads) => {
	const reader = (await net.fetch(a + path)).body.getReader();
	const read = [];
	for (let i = 0; i < reads; i++) read.push(new TextDecoder().decode((await reader.read()).value));
	await reader.closed;
	return read;
};
// a gzip member, and one cut before its end
const cut = '%1f%8b%08%00%00%00%00%00%00%03%cb%48%cd%c9%c9%57';
note('ended', watch('/ok', 1));
note('decoded', watch(`/coded/gzip/0?${cut}%c8%40%22%cb%f3%8b%72%52%00%26%e6%5a%81%17%00%00%00`, 1));
note('cut', watch(`/coded/gzip/0?${cut}`, 1).catch((error) => error.name));
note('more', watch('/ok', 0));",
        );
        assert_eq!(
            got,
            json!({
                "ended": ["ok"],
                "decoded": ["hello hello hello world"],
                "cut": "TypeError",
            })
        );
    });
}

/// A response held for the rest of its request is let go of however that ends:
/// sent, cut by the response's body or by an abort, or failed by either side.
#[test]
fn a_held_response_is_let_go_of() {
    on_net("held", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "globalThis.refs = {};
for (const [ending, path, then] of [
    ['sent', '/early', () => {}],
    ['cancelled', '/early', ({ response }) => response.body.cancel()],
    ['aborted', '/early', ({ controller }) => controller.abort('why')],
    ['failed', '/early', ({ stream }) => stream.error(new Error('why'))],
    ['reset', '/half_reset', () => {}],
]) {
    const controller = new AbortController();
    let stream;
    let pulls = 0;
    const body = new ReadableStream({
        start(controller) { stream = controller; },
        async pull(controller) {
            await new Promise((resolve) => setTimeout(resolve, 20));
            if (++pulls === 20) controller.close();
            else controller.enqueue(new Uint8Array(1 << 12));
        },
    }, { highWaterMark: 0 });
    note(ending, net.fetch(a + path, { method: 'POST', duplex: 'half', body, signal: controller.signal })
        .then((response) => {
            refs[ending] = new WeakRef(response);
            then({ response, controller, stream });
        }));
}",
        );
        let from = std::time::Instant::now();
        let held = "JSON.stringify(Object.keys(refs).filter((name) => refs[name].deref()))";
        while !drain_within(runtime, event_loop, Duration::from_millis(10))
            || script_json(runtime, held) != json!([])
        {
            assert!(
                from.elapsed() < Duration::from_secs(20),
                "{} {}",
                script_json(runtime, held),
                under_way(runtime)
            );
            // a `deref` holds its target to the end of the job, which no job here is
            runtime.v8_isolate().perform_microtask_checkpoint();
            runtime.v8_isolate().low_memory_notification();
        }
        assert_eq!(under_way(runtime), 0);
        let answered = results(runtime);
        assert_eq!(answered.as_object().unwrap().len(), 5, "{answered}");
        for (ending, result) in answered.as_object().unwrap() {
            assert_eq!(result, "undefined", "{ending}");
        }
    });
}

/// Where the request's stream fails once the answer is there, the response's
/// body fails for it, read as it does or long after.
#[test]
fn a_stream_that_fails_after_the_answer_is_the_response_s_cause() {
    on_net("fails_after", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "globalThis.mine = new RangeError('mine');
globalThis.failing = async (wait) => {
    let fail;
    const body = new ReadableStream({
        start(controller) {
            controller.enqueue(new Uint8Array(1));
            fail = () => controller.error(mine);
        },
    });
    const response = await net.fetch(`${a}/early`, { method: 'POST', body, duplex: 'half' });
    const text = wait ? undefined : response.text();
    fail();
    if (wait) await new Promise((resolve) => setTimeout(resolve, 100));
    const error = await (text ?? response.text()).catch((error) => error);
    return [shown(error), error.cause === mine, Object.keys(error)];
};",
        );
        let got = recorded(
            runtime,
            event_loop,
            "note('reading', failing(false)); note('later', failing(true));
// each fails at a moment of its own about the answer's coming, and says the same
note('about_then', Promise.all(Array.from({ length: 100 }, async (_, at) => {
    const body = new ReadableStream({
        start(controller) {
            controller.enqueue(new Uint8Array(1));
            setTimeout(() => controller.error(mine), at / 10);
        },
    });
    try {
        await (await net.fetch(`${a}/early`, { method: 'POST', body, duplex: 'half' })).text();
        return 'read';
    } catch (error) {
        return error.cause === mine;
    }
})).then((all) => [...new Set(all)]));
const answered = Promise.withResolvers();
note('not_bytes', net.fetch(`${a}/early`, { method: 'POST', duplex: 'half', body: new ReadableStream({
    async pull(controller) {
        await answered.promise;
        controller.enqueue('text');
    },
}, { highWaterMark: 0 }) }).then((response) => {
    answered.resolve();
    return response.text();
}));",
        );
        let failed = json!(["TypeError: the request's body failed < mine", true, []]);
        assert_eq!(
            got,
            json!({
                "reading": failed,
                "later": failed,
                "about_then": [true],
                "not_bytes": "TypeError: the request's body failed < Received non-Uint8Array chunk",
            })
        );
        assert_eq!(under_way(runtime), 0);
    });
}

/// What a body was blamed on is let go of with its source, though the program
/// keeps the response.
#[test]
fn a_cancelled_response_lets_go_of_what_failed_its_request() {
    on_net("blamed", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "globalThis.failed = undefined;
{
let fail;
const body = new ReadableStream({
    start(controller) {
        controller.enqueue(new Uint8Array(1));
        fail = () => {
            const error = new Error('mine');
            failed = new WeakRef(error);
            controller.error(error);
        };
    },
});
note('got', net.fetch(`${a}/early`, { method: 'POST', body, duplex: 'half' }).then(async (response) => {
    globalThis.kept = response;
    fail();
    fail = undefined;
    await new Promise((resolve) => setTimeout(resolve, 100));
    await response.body.cancel();
}));
}",
        );
        assert!(drain_within(runtime, event_loop, Duration::from_secs(20)));
        runtime.v8_isolate().perform_microtask_checkpoint();
        runtime.v8_isolate().low_memory_notification();
        assert_eq!(results(runtime)["got"], "undefined");
        assert_eq!(
            script_json(runtime, "JSON.stringify(failed.deref() === undefined)"),
            json!(true)
        );
    });
}

/// A response nobody reads is let go of though its request's stream failed with
/// an error made where the response is in scope, whose stack holds both.
#[test]
fn an_error_made_beside_the_response_leaks_neither() {
    on_net("beside", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "globalThis.refs = [];
note('done', (async () => {
    const response = await net.fetch(`${a}/early`, { method: 'POST', duplex: 'half', body: new ReadableStream({
        async pull(controller) {
            if (response_is_here) {
                const error = new Error(`failed after ${response.status}`);
                refs.push(new WeakRef(response), new WeakRef(error));
                throw error;
            }
            await new Promise((resolve) => setTimeout(resolve, 20));
            controller.enqueue(new Uint8Array(1));
        },
    }, { highWaterMark: 0 }) });
    response_is_here = true;
})());
globalThis.response_is_here = false;",
        );
        let from = std::time::Instant::now();
        let left = "refs.filter((ref) => ref.deref()).length + (2 - refs.length)";
        while !drain_within(runtime, event_loop, Duration::from_millis(10))
            || script_json(runtime, format!("JSON.stringify({left})")) != json!(0)
        {
            assert!(from.elapsed() < Duration::from_secs(20), "it's held");
            runtime.v8_isolate().perform_microtask_checkpoint();
            runtime.v8_isolate().low_memory_notification();
        }
        assert_eq!(results(runtime)["done"], "undefined");
    });
}

/// A stream a fetch is given in a `Request` is no program's once it's taken, so a
/// refused fetch cancels it.
#[test]
fn a_refused_request_s_stream_is_cancelled() {
    on_net("refused_taken", |runtime, event_loop| {
        let _sites = sites(runtime);
        let got = recorded(
            runtime,
            event_loop,
            "for (const [name, url, headers] of [
    ['host', 'data:,x', {}],
    ['port', 'http://127.0.0.1:25/', {}],
    ['header', `${a}/ok`, { upgrade: '1' }],
]) {
    note(name, new Promise((cancel) => {
        const body = new ReadableStream({ cancel }, { highWaterMark: 0 });
        net.fetch(new Request(url, { method: 'POST', body, duplex: 'half', headers })).catch(() => {});
        setTimeout(() => cancel('never'), 2000);
    }));
}",
        );
        assert_eq!(
            got,
            json!({ "host": "undefined", "port": "undefined", "header": "undefined" })
        );
    });
}

/// A header the connection decides fails the fetch with nothing sent and
/// nothing read of a stream, which is the program's again.
#[test]
fn a_header_the_connection_decides_fails_the_fetch() {
    on_net("managed", |runtime, event_loop| {
        let _sites = sites(runtime);
        let got = recorded(
            runtime,
            event_loop,
            "const pulled = [];
const go = (name, value, init) => {
    const body = init === undefined ? undefined : new ReadableStream({
        pull(controller) {
            pulled.push(name);
            controller.enqueue(new TextEncoder().encode('kept'));
            controller.close();
        },
    }, { highWaterMark: 0 });
    const fetched = net.fetch(`${a}/ok`, { method: 'POST', body, headers: { [name]: value }, ...init });
    note(`${name} ${value}`, fetched.catch(async (error) => [
        shown(error),
        body && [body.locked, pulled.length, await new Response(body).text()],
    ]));
};
go('Upgrade', 'secret', { duplex: 'half' });
go('transfer-encoding', 'secret');
go('keep-alive', 'secret');
go('EXPECT', 'secret');
go('content-length', 'secret', { duplex: 'half' });
const counted = (length) => {
    const headers = { 'content-length': length };
    note(`text ${length}`, net.fetch(`${a}/ok`, { method: 'POST', body: 'abc', headers }));
};
counted('2');
// Node sends the head of this one and waits
counted('0');
note('aborted', net.fetch(a, { headers: { upgrade: '1' }, signal: AbortSignal.abort('why') }));
note('blocked', net.fetch('http://127.0.0.1:25/', { headers: { upgrade: '1' } }));",
        );
        let managed = |name| {
            format!(
                "TypeError: fetch failed < the '{name}' header can't be set: net.fetch manages the connection"
            )
        };
        let length =
            "TypeError: fetch failed < the 'content-length' header doesn't match the body's length";
        assert_eq!(
            got,
            json!({
                "Upgrade secret": [managed("upgrade"), [false, 0, "kept"]],
                "transfer-encoding secret": [managed("transfer-encoding"), null],
                "keep-alive secret": [managed("keep-alive"), null],
                "EXPECT secret": [managed("expect"), null],
                "content-length secret": [length, [false, 1, "kept"]],
                "text 2": length,
                "text 0": length,
                "aborted": ["why"],
                "blocked": "TypeError: fetch failed < the port is one net.fetch never reaches",
            })
        );
        let seen = recorded(
            runtime,
            event_loop,
            "note('seen', net.fetch(`${a}/seen`).then(text));",
        );
        assert_eq!(seen["seen"], "[]");
    });
}

/// Every byte of a request whose program sets nothing: what the server needs, and
/// nothing of the runtime, the machine, or the user, as a `user-agent` would be.
#[test]
fn a_request_says_nothing_of_who_sends_it() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        [(); 2].map(|()| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut sent = Vec::new();
            while !sent.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                sent.push(byte[0]);
            }
            if sent.starts_with(b"POST") {
                let mut body = [0; 4];
                stream.read_exact(&mut body).unwrap();
                sent.extend(body);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
            String::from_utf8(sent).unwrap()
        })
    });
    let got = on_net("bare", move |runtime, event_loop| {
        recorded(
            runtime,
            event_loop,
            &format!(
                "const url = 'http://127.0.0.1:{port}/path?query#fragment';
note('got', net.fetch(url).then(() => net.fetch(url, {{ method: 'POST', body: 'text' }})).then(text));"
            ),
        )
    });
    // first, since the server waits for both with no limit
    assert_eq!(got, json!({ "got": "" }));
    let get = format!(
        "GET /path?query HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\naccept: */*\r\naccept-encoding: gzip, deflate, br\r\nConnection: close\r\n\r\n"
    );
    let post = format!(
        "POST /path?query HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
         Content-Type: text/plain;charset=UTF-8\r\naccept: */*\r\naccept-encoding: gzip, deflate, br\r\n\
         Content-Length: 4\r\nConnection: close\r\n\r\ntext"
    );
    assert_eq!(server.join().unwrap(), [get, post]);
}

/// A cause has the system's name for its error as Node's does, an own property
/// that's listed, and one that's no error of the system's has none.
#[test]
fn only_a_system_error_s_cause_has_a_code() {
    let reached = || {
        let hosts = Hosts::granted(["*", "127.0.0.1", "localhost"]).unwrap();
        let limits = TimeLimits {
            connect: Duration::from_secs(2),
            ..TIME_LIMITS
        };
        let connector = Connector::listed(
            hosts.clone(),
            trusting_ours(),
            limits,
            vec![],
            Duration::ZERO,
        );
        Reached {
            dialer: Arc::new(Dialer::InProcess(connector)),
            hosts,
        }
    };
    let (_listener, _held, full) = block_on(full_listener());
    let resetting = TcpListener::bind("127.0.0.1:0").unwrap();
    let resets = resetting.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = resetting.accept().unwrap();
        // what's unread makes the close a reset
        stream.read_exact(&mut [0; 5]).unwrap();
    });
    on_net_from(
        Start::Source,
        "codes",
        reached,
        move |runtime, event_loop| {
            let _sites = sites(runtime);
            let expired = Site::start_tls(Serving {
                certificate: Certificate::Expired,
                ..Serving::default()
            })
            .unwrap()
            .origin
            .replace("127.0.0.1", "localhost");
            let got = recorded(
            runtime,
            event_loop,
            &format!(
                "const go = (name, url, read) => note(name, net.fetch(url).then(read).catch((error) =>
    [error.cause?.message, error.cause && Object.entries(error.cause)]));
go('refused', 'http://127.0.0.1:2/');
go('looked_up', 'http://slow.test/');
go('connected', 'http://127.0.0.1:{full}/');
go('blocked', 'http://127.0.0.1:25/');
go('tls', '{expired}');
go('tls_reset', 'https://127.0.0.1:{resets}/');
go('dropped', `${{a}}/drop`);
go('short', `${{a}}/short`, text);"
            ),
        );
            assert_eq!(
                got,
                json!({
                    "refused": [
                        "failed to connect to 127.0.0.1:2: Connection refused (os error 111)",
                        [["code", "ECONNREFUSED"]],
                    ],
                    "looked_up": ["looking up slow.test took too long", [["code", "ETIMEDOUT"]]],
                    "connected": [
                        format!("connecting to 127.0.0.1:{full} took too long"),
                        [["code", "ETIMEDOUT"]],
                    ],
                    "blocked": ["the port is one net.fetch never reaches", []],
                    "tls": ["localhost's certificate has expired", []],
                    "tls_reset": [
                        format!("failed to connect to 127.0.0.1:{resets}: Connection reset by peer (os error 104)"),
                        [["code", "ECONNRESET"]],
                    ],
                    "dropped": ["the connection closed with no response", []],
                    "short": [null, null],
                })
            );
        },
    );
}

/// A server that says nothing for too long fails the fetch, or the read of its
/// body, with a time limit's code. Its connection closes, a stream it was being
/// sent is cancelled, and the run has nothing left to wait for, whether or not the
/// body is read.
#[test]
fn a_server_that_says_nothing_is_given_up_on() {
    let limits = WaitLimits {
        // which the answers are within, however loaded the machine is
        headers: Duration::from_secs(1),
        body: Duration::from_millis(100),
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (end_case, case_ended) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut start = [0; 6];
            stream.read_exact(&mut start).unwrap();
            if start != *b"POST /" && start != *b"GET /h" {
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nab")
                    .unwrap();
            }
            // it takes no more of a request than the connection has room for
            case_ended.recv().unwrap();
            // until the client closes
            while !matches!(stream.read(&mut [0; 4096]), Ok(0) | Err(_)) {}
        }
    });
    let got = on_net("waits", move |runtime, event_loop| {
        read_run(runtime, |run| {
            run.net.wait_by(limits);
        });
        let mut got = serde_json::Map::new();
        for (name, asked) in [
            ("headers", "net.fetch(url + 'h')"),
            ("body", "net.fetch(url + 'b').then(text)"),
            // answered at once, and its body left unread
            (
                "unread",
                "net.fetch(url, sent('PUT')).then((response) => { globalThis.held = response; })",
            ),
            ("sending", "net.fetch(url, sent('POST'))"),
        ] {
            let value = recorded(
                runtime,
                event_loop,
                &format!(
                    "globalThis.url = 'http://127.0.0.1:{port}/';
globalThis.cancelled = 0;
globalThis.sent = (method) => ({{ method, duplex: 'half', body: new ReadableStream({{
    pull(controller) {{ controller.enqueue(new Uint8Array(1 << 16)); }},
    cancel() {{ cancelled++; }},
}}) }});
note('got', {asked}.catch((error) =>
    [error.name, error.message, error.cause.message, Object.entries(error.cause)]));"
                ),
            );
            assert_eq!(under_way(runtime), 0, "{name}");
            end_case.send(()).unwrap();
            let cancelled = script_json(runtime, "JSON.stringify(cancelled)");
            got.insert(name.to_owned(), json!([value["got"], cancelled]));
        }
        got
    });
    let headers = "the server sent no response headers for 1 seconds";
    let body = "the server sent none of the body for 0.1 seconds";
    let code = [["code", "ETIMEDOUT"]];
    assert_eq!(
        Value::from(got),
        json!({
            "headers": [["TypeError", "fetch failed", headers, code], 0],
            "body": [["TypeError", body, body, code], 0],
            "sending": [["TypeError", "fetch failed", headers, code], 1],
            "unread": ["undefined", 1],
        })
    );
    server.join().unwrap();
}

/// A body with no declared length that's reset is never read as whole, though the
/// reset is met by the rest of the request, sent as the body is read.
#[test]
fn a_reset_body_is_never_whole() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            stream.read_exact(&mut [0; 20]).unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\n\r\nabc").unwrap();
            std::thread::sleep(Duration::from_millis(5));
            // what's unread makes the close a reset
        }
    });
    on_net("resets", move |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            &format!(
                "for (let i = 0; i < 40; i++) note(i, net.fetch('http://127.0.0.1:{port}/', {{
    method: 'POST', body: new Uint8Array(1 << 23),
}}).then(text));"
            ),
        );
        for (_, got) in got.as_object().unwrap() {
            assert!(got.as_str().unwrap().starts_with("TypeError: "), "{got}");
        }
    });
}

/// No code of a program's that it has put where a fetch could meet it runs in
/// one, changes what's checked or sent, or is handed what a fetch holds.
#[test]
fn a_changed_realm_changes_no_fetch() {
    on_net("changed", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "globalThis.ran = [];
globalThis.only = net.narrow({ hosts: [a.slice(7)] });
globalThis.kept = [];
{
    const trap = (target, name) => Object.defineProperty(target, name, {
        configurable: true,
        get() { ran.push(`get ${String(name)}`); return `${b}/taken`; },
        set() { ran.push(`set ${String(name)}`); },
    });
    const { then } = Promise.prototype;
    const values = Array.prototype[Symbol.iterator];
    const names = ['then', 'cause', 'signal', 'done', 'hosts', 'next', 'waker'];
    for (const Class of [Request, Response, Headers, URL, AbortSignal]) {
        for (const name of Reflect.ownKeys(Class.prototype)) trap(Class.prototype, name);
    }
    // each read by the program's own code below, so kept until a fetch is called
    globalThis.fetch_changed = (url, init) => {
        for (let i = 0; i < names.length; i++) trap(Object.prototype, names[i]);
        trap(Promise.prototype, 'then');
        trap(Promise.prototype, 'constructor');
        trap(Array.prototype, Symbol.iterator);
        const promise = only.fetch(url, init);
        for (let i = 0; i < names.length; i++) delete Object.prototype[names[i]];
        Object.defineProperty(Promise.prototype, 'then', { value: then, configurable: true, writable: true });
        Object.defineProperty(Promise.prototype, 'constructor', { value: Promise, configurable: true, writable: true });
        Object.defineProperty(Array.prototype, Symbol.iterator, { value: values, configurable: true, writable: true });
        kept.push(...ran.splice(0));
        return then.call(promise, () => 'answered', (error) => error.message);
    };
}",
        );
        let got = recorded(
            runtime,
            event_loop,
            "note('held', fetch_changed(`${a}/ok`));
note('body', fetch_changed(`${a}/ok`, { __proto__: null, method: 'POST', body: 'x' }));
note('not_held', fetch_changed(`${b}/ok`));",
        );
        assert_eq!(got["held"], "answered");
        assert_eq!(got["body"], "answered");
        assert!(
            got["not_held"]
                .as_str()
                .unwrap()
                .starts_with("not_granted: 127.0.0.1:")
        );
        assert_eq!(script_json(runtime, "JSON.stringify(kept)"), json!([]));
    });
}

/// A `fetch` works past its handle, and what a handle holds goes once neither is
/// left.
#[test]
fn a_fetch_outlives_its_handle() {
    on_net("outlives", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "for (let i = 0; i < 100; i++) net.narrow({ hosts: ['a.test'] });
globalThis.kept = net.narrow({ hosts: [a.slice(7)] }).fetch;",
        );
        let held = |runtime: &mut JsRuntime| read_run(runtime, |run| run.net.handles());
        assert_eq!(held(runtime), 101);
        // a handle of a script that's run is let go of a turn later
        assert!(drain(runtime, event_loop));
        runtime.v8_isolate().low_memory_notification();
        assert_eq!(held(runtime), 1);
        let got = recorded(
            runtime,
            event_loop,
            "note('held', kept(`${a}/ok`).then(text)); note('not', kept(b).catch((error) => error.name));",
        );
        assert_eq!(got, json!({ "held": "ok", "not": "NetError" }));
    });
}

/// The rest of what a fetch fails with, its cause no key of its own, and that an
/// address is listed as refused only where the program named it.
#[test]
fn each_failure_says_why() {
    let reached = || {
        let names = vec![
            ("private.test", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]),
            ("none.test", vec![]),
        ];
        let hosts = Hosts::granted(["*", "127.0.0.1"]).unwrap();
        let connector = Connector::listed(
            hosts.clone(),
            trusting_ours(),
            TIME_LIMITS,
            names,
            Duration::ZERO,
        );
        Reached {
            dialer: Arc::new(Dialer::InProcess(connector)),
            hosts,
        }
    };
    on_net_from(Start::Source, "says", reached, |runtime, event_loop| {
        let _sites = sites(runtime);
        let got = recorded(
            runtime,
            event_loop,
            "for (const url of ['https://none.test/secret', 'http://private.test/secret', 'http://none.test/',
    'http://127.0.0.1:25/', 'http://10.0.0.5/', `${a}/drop`, `${a}/to/302?http%3A%2F%2Fprivate.test%2F`,
    `${a}/to/302?https%3A%2F%2Fnone.test%2F`]) {
    note(url.replace(a, 'a'), net.fetch(url));
}
note('error', net.fetch(`${a}/to/302?x`, { redirect: 'error' }));
note('short', net.fetch(`${a}/short`).then(text));
note('cut', net.fetch(`${a}/coded/gzip?%1f%8b`).then(text));
note('closed', net.fetch(`${a}/coded/gzip/1?%1f%8b%08`).then(text));
note('not br', net.fetch(`${a}/coded/br?hello%20hello%20hello%20world`).then(text));
note('many', net.fetch(`${a}/coded/br,br,br?%06`));
note('own', net.fetch('https://none.test/').catch((error) => Object.keys(error).length));",
        );
        assert_eq!(
            got,
            json!({
                "https://none.test/secret": "TypeError: fetch failed < none.test has no address",
                "http://private.test/secret": "NetError: not_granted: private.test:80 < private.test resolved to 127.0.0.1, a loopback address",
                "http://none.test/": "TypeError: fetch failed < none.test has no address",
                "http://127.0.0.1:25/": "TypeError: fetch failed < the port is one net.fetch never reaches",
                "http://10.0.0.5/": "NetError: not_granted: 10.0.0.5:80 < 10.0.0.5 is a private address",
                "a/drop": "TypeError: fetch failed < the connection closed with no response",
                "a/to/302?http%3A%2F%2Fprivate.test%2F": "NetError: not_granted: private.test:80 < a redirect leads to private.test, which resolved to 127.0.0.1, a loopback address",
                "a/to/302?https%3A%2F%2Fnone.test%2F": "TypeError: fetch failed < none.test has no address",
                "error": "TypeError: fetch failed < unexpected redirect",
                "own": 0,
                "cut": "TypeError: the response's body can't be decoded: it ended before its gzip did",
                "closed": "TypeError: the response's body can't be read: the connection closed before the body's end",
                "not br": "TypeError: the response's body can't be decoded: it isn't valid brotli",
                "many": "TypeError: fetch failed < the response's content-encoding lists more than 2 codings",
                "short": "TypeError: the response's body can't be read: the connection closed before the body's end",
            })
        );
        let refused = read_run(runtime, |run| run.refusals.take());
        assert_eq!(refused.messages(), ["not_granted: 10.0.0.5:80"]);
    });
}

/// `narrow` reads its hosts as they are, with no code of a program's run.
#[test]
fn narrow_takes_only_plain_hosts() {
    on_net("plain", |runtime, _| {
        let got = script_json(
            runtime,
            "globalThis.ran = 0;
const trap = { get() { ran++; return 'b.test'; } };
const thrown = [
    new Proxy({ hosts: ['b.test'] }, trap),
    { get hosts() { ran++; return ['b.test']; } },
    { __proto__: { hosts: ['b.test'] } },
    { hosts: new Proxy(['b.test'], trap) },
    { hosts: Object.defineProperty([], 0, trap) },
    { hosts: [,] },
    { hosts: [new String('b.test')] },
].map((options) => {
    try {
        net.narrow(options);
        return 'made';
    } catch (error) {
        return `${error.name}: ${error.message}`;
    }
});
let own;
try {
    net.narrow.call({ __proto__: net }, { hosts: [] });
} catch (error) {
    own = error.name;
}
JSON.stringify([thrown, ran, own])",
        );
        let options = "TypeError: net.narrow takes `{hosts: [...]}`";
        let host = "TypeError: a host must be a string";
        assert_eq!(
            got,
            json!([
                [options, options, options, options, host, host, host],
                0,
                "TypeError"
            ])
        );
    });
}

/// A runtime torn down with fetches at every stage drops them all.
#[test]
fn a_run_that_ends_drops_its_fetches() {
    on_net("torn_down", |runtime, event_loop| {
        let _sites = sites(runtime);
        run(
            runtime,
            "const body = () => new ReadableStream({ pull() {} });
for (const path of ['/stall', '/half', '/early', '/ok']) {
    note(path, net.fetch(a + path, { signal: new AbortController().signal }));
    note(`${path} stream`, net.fetch(a + path, { method: 'POST', body: body(), duplex: 'half' }));
}",
        );
        assert!(!drain_within(
            runtime,
            event_loop,
            Duration::from_millis(200)
        ));
        assert!(under_way(runtime) > 0 && pending(runtime) > 0);
        assert!(results(runtime)["/half"].is_object());
    });
}

/// A response nobody holds any more closes its connection when it's collected,
/// its body unread or part read.
#[test]
fn a_collected_response_closes_its_connection() {
    on_net("collected", |runtime, event_loop| {
        let _sites = sites(runtime);
        let left = |runtime: &mut JsRuntime| {
            let got = recorded(
                runtime,
                event_loop,
                "note('left', net.fetch(`${a}/left`).then(text));",
            );
            got["left"].as_str().unwrap().parse::<usize>().unwrap()
        };
        recorded(
            runtime,
            event_loop,
            "globalThis.held = [];
note('unread', net.fetch(`${a}/half`).then((response) => held.push(response)));
note('part', net.fetch(`${a}/half`).then((response) => {
    held.push(response);
    return response.body.getReader().read();
}).then(() => 1));",
        );
        runtime.v8_isolate().low_memory_notification();
        assert_eq!(left(runtime), 0);
        run(runtime, "delete globalThis.held;");
        let from = std::time::Instant::now();
        while left(runtime) < 2 {
            assert!(
                from.elapsed() < Duration::from_secs(60),
                "one is still open"
            );
            runtime.v8_isolate().low_memory_notification();
        }
    });
}

/// Starts a run of `authority`, in a box or none, and given no dialer, for `test`.
fn on_run_of<R: Send + 'static>(
    name: &str,
    authority: Authority,
    in_no_box: bool,
    test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime) -> R + Send + 'static,
) -> R {
    on_loader(&format!("net_{name}"), move |loader| {
        let event_loop = event_loop();
        let (runtime, result) = {
            let _entered = event_loop.enter();
            let host = HostState {
                authority,
                data: HostData {
                    in_no_box,
                    ..HostData::default()
                },
                exit_step: Some(crate::test_support::never_exits),
            };
            let web_scripts = Some(crate::test_support::web_scripts());
            let console = ConsoleOptions::default();
            let mut runtime = start_runtime(None, web_scripts, console, host, loader).unwrap();
            prepare(&mut runtime, &[]);
            run(&mut runtime, NET);
            let result = test(&mut runtime, &event_loop);
            (runtime, result)
        };
        drop(SpentRuntime::new(runtime, event_loop));
        result
    })
}

/// What making the root of `runtime`'s run throws.
fn root_refusal(runtime: &mut JsRuntime) -> Option<String> {
    let state = state_of(runtime.v8_isolate()).unwrap();
    let run = state.run.as_ref().unwrap();
    deno_core::scope!(scope, runtime);
    v8::tc_scope!(let tc, scope);
    let made = native::unheld_namespace(run, tc, "@fuzdev/gro/net.ts");
    let thrown = tc.exception().map(|thrown| thrown.to_rust_string_lossy(tc));
    assert_eq!(made.is_none(), thrown.is_some());
    thrown
}

/// What the root reaches is its run's grant, with nothing else said of it: a run in no
/// box needs its grant alone, and one granted everything reaches every host.
#[test]
fn a_run_s_root_reaches_what_the_run_is_granted() {
    let ask = |runtime: &mut JsRuntime, event_loop: &tokio::runtime::Runtime| {
        define(runtime).unwrap();
        recorded(
            runtime,
            event_loop,
            "note('a', net.fetch(`${a}/ok`).then(text));
note('b', net.fetch(`${b}/ok`).then(text));",
        )
    };
    let made = [Site::start().unwrap(), Site::start().unwrap()];
    let [a, b] = made.each_ref().map(|site| site.host.clone());
    let origins = format!("globalThis.a = 'http://{a}'; globalThis.b = 'http://{b}';");
    let only_a = granting(Hosts::granted([&*a]).unwrap());
    for (authority, b_gives) in [
        (
            only_a,
            format!("NetError: not_granted: {b} < {b} isn't in this net's hosts"),
        ),
        (Authority::Unconfined, "ok".to_owned()),
    ] {
        let origins = origins.clone();
        let got = on_run_of("granted", authority, true, move |runtime, event_loop| {
            run(runtime, &origins);
            ask(runtime, event_loop)
        });
        assert_eq!(got, json!({ "a": "ok", "b": b_gives }));
    }
}

/// A run granted no host makes no root, whatever else it's granted or given, and one
/// in a box makes none that would connect in the run's own process.
#[test]
fn no_root_is_made_without_its_grant_or_a_way_to_connect() {
    let ungranted = "Error: not_granted: net of @fuzdev/gro/net.ts needs the grant 'net', which \
                     this runtime doesn't hold";
    let mut others = crate::test_support::run_authority();
    if let Authority::Confined { project, .. } = &mut others {
        project.net = None;
    }
    let refused = on_run_of("ungranted", others, true, |runtime, _| {
        let nowhere = Arc::new(Dialer::NoSockets);
        read_run(runtime, |run| run.net.dial_by(nowhere));
        root_refusal(runtime)
    });
    assert_eq!(refused.as_deref(), Some(ungranted));
    for authority in [granting(Hosts::unconfined()), Authority::Unconfined] {
        let refused = on_run_of("boxed", authority, false, |runtime, _| {
            root_refusal(runtime)
        });
        assert_eq!(
            refused.as_deref(),
            Some(
                "Error: net can't connect: the gro process that reaches the network for the run \
                 wasn't started, which is a bug of Gro's"
            )
        );
    }
}

/// In no box, what a child's `net` reaches of the machine's loopback is what the run is
/// granted there, though the run never made its root.
#[test]
fn a_child_s_net_is_held_to_the_run_s_grant() {
    let made = [Site::start().unwrap(), Site::start().unwrap()];
    let [a, b] = made.each_ref().map(|site| site.host.clone());
    let authority = Authority::confined(Grants {
        net: Some(NetGrant::of([&*a]).unwrap()),
        spawn: Some(SpawnGrant {
            programs: BTreeMap::new(),
            exec_roots: BTreeMap::new(),
        }),
        ..Grants::default()
    });
    let asked = format!(
        "note('a', child.fetch('http://{a}/ok').then(text));
note('b', child.fetch('http://{b}/ok').then(text, (error) => error.message));"
    );
    let got = on_run_of(
        "child_granted",
        authority,
        true,
        move |runtime, event_loop| {
            {
                let state = state_of(runtime.v8_isolate()).unwrap();
                let run = state.run.as_ref().unwrap();
                deno_core::scope!(scope, runtime);
                let global = scope.get_current_context().global(scope);
                // what a row's own script hands over
                let error = v8::String::new(scope, "Error").unwrap();
                let error = global.get(scope, error.into()).unwrap();
                run.classes.hand_over(scope, error);
                let prototype = v8::Object::new(scope);
                let child = child_net(run, scope, prototype, ProgramLoopback::Granted).unwrap();
                let key = v8::String::new(scope, "child").unwrap();
                global.set(scope, key.into(), child.into()).unwrap();
            }
            recorded(runtime, event_loop, &asked)
        },
    );
    assert_eq!(got, json!({ "a": "ok", "b": format!("not_granted: {b}") }));
}

/// In a run that has both, a child's `net` and the root never go each other's
/// way: neither does a handle narrowed from one.
#[test]
fn a_child_s_net_and_the_root_go_their_own_ways() {
    use crate::host::error_class::{DeclaredFamily, NET_ERROR};
    use crate::host::handle::{NET as ROOT, SPAWN_NET};
    use crate::host::net::client;

    // each way alone tells itself apart: the root's makes no connection
    let nowhere = || Reached {
        hosts: Hosts::unconfined(),
        dialer: Arc::new(Dialer::NoSockets),
    };
    on_net_from(Start::Source, "both", nowhere, |runtime, event_loop| {
        let _sites = sites(runtime);
        change_run(runtime, |run| run.authority = Authority::Unconfined);
        {
            let state = state_of(runtime.v8_isolate()).unwrap();
            let state = state.run.as_ref().unwrap();
            deno_core::scope!(scope, runtime);
            let global = scope.get_current_context().global(scope);
            let name = |text| v8::String::new(scope, text).unwrap();
            let [net, child, narrowed, child_narrowed, hosts, localhost] = [
                "net",
                "child",
                "narrowed",
                "child_narrowed",
                "hosts",
                "127.0.0.1",
            ]
            .map(name);
            let root = global.get(scope, net.into()).unwrap();
            let prototype = v8::Object::new(scope);
            let made = child_net(state, scope, prototype, ProgramLoopback::Reached).unwrap();
            global.set(scope, child.into(), made.into()).unwrap();
            let options = v8::Object::new(scope);
            let listed = v8::Array::new_with_elements(scope, &[localhost.into()]);
            options.set(scope, hosts.into(), listed.into()).unwrap();
            for (kind, handle, name) in [
                (&ROOT, root, narrowed),
                (&SPAWN_NET, made.into(), child_narrowed),
            ] {
                let errors = DeclaredFamily::for_test(&NET_ERROR);
                let options = options.into();
                let narrowed = client::narrow(state, scope, kind, handle, options, errors).unwrap();
                global.set(scope, name.into(), narrowed.into()).unwrap();
            }
        }
        let got = recorded(
            runtime,
            event_loop,
            "for (const name of ['net', 'narrowed', 'child', 'child_narrowed']) {
    note(name, globalThis[name].fetch(`${a}/early`).then((response) => response.status));
}
note('child_off', child.fetch('http://a.test/'));",
        );
        let nowhere = "TypeError: fetch failed < the box refuses every internet socket here, so no \
                       program the run starts can listen";
        assert_eq!(
            got,
            json!({
                "net": nowhere,
                "narrowed": nowhere,
                "child": 200,
                "child_narrowed": 200,
                "child_off": "NetError: not_granted: a.test:80 < a.test:80 isn't on the loopback the \
                              program listens on",
            })
        );
    });
}

/// A redirect from `https:` to `http:` is a failure that says so, whichever the
/// host, and neither asks the server it leads to anything nor counts as refused.
#[test]
fn no_redirect_leaves_https() {
    on_net("downgrade", |runtime, event_loop| {
        let [_, plain] = sites(runtime);
        let from = Site::start_tls(Serving::default()).unwrap();
        let got = recorded(
            runtime,
            event_loop,
            &format!(
                "globalThis.from = '{}';
note('other', net.fetch(`${{from}}/to/302?${{encodeURIComponent(b)}}`));
note('own', net.fetch(`${{from}}/to/307?${{encodeURIComponent(from.replace('https', 'http'))}}`));
const only = net.narrow({{ hosts: [from.slice(8)] }});
note('not_held', only.fetch(`${{from}}/to/302?${{encodeURIComponent(b)}}`));",
                from.origin
            ),
        );
        let why = "TypeError: fetch failed < a redirect leads from https: to http:";
        assert_eq!(got["other"], why);
        assert_eq!(got["own"], why);
        let not_held = format!("NetError: not_granted: {}", plain.host);
        assert!(got["not_held"].as_str().unwrap().starts_with(&not_held));
        let seen = recorded(
            runtime,
            event_loop,
            "note('seen', net.fetch(`${b}/seen`).then(text));",
        );
        assert_eq!(seen["seen"], "[]");
        let refused = read_run(runtime, |run| run.refusals.take());
        assert_eq!(refused.messages(), Vec::<String>::new());
    });
}

/// A body that ends with its connection is whole only where TLS says it ended,
/// and one of a declared length needs no such word, whatever else follows it.
#[test]
fn a_body_ends_where_tls_says() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let config = Serving::default().config();
        for stream in listener.incoming() {
            let mut socket = accept(&config, stream.unwrap());
            let mut asked = [0; 5];
            socket.read_exact(&mut asked).unwrap();
            let head = match asked[4] {
                b'/' => "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc",
                _ => "HTTP/1.1 200 OK\r\n\r\nabc",
            };
            socket.write_all(head.as_bytes()).unwrap();
            socket.sock.shutdown(std::net::Shutdown::Write).unwrap();
            let _ = std::io::copy(&mut socket.sock, &mut std::io::sink());
        }
    });
    on_net("tls_ends", move |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            &format!(
                "const url = 'https://127.0.0.1:{port}/';
note('counted', net.fetch(url).then(text));
note('open', net.fetch(url, {{ method: 'HEADS' }}).then(text));"
            ),
        );
        assert_eq!(got["counted"], "abc");
        assert_eq!(
            got["open"],
            "TypeError: reading the response failed: the connection closed before the server ended it, so what came may be cut short"
        );
    });
}

/// A `Referer` cut for a request less safe than where it's from, which loopback
/// isn't: `http:` to another machine's name.
#[test]
fn a_referrer_by_https_isn_t_said_over_http() {
    let reached = || {
        let hosts = Hosts::unconfined();
        let names = vec![("a.test", vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])];
        let connector = Connector::listed(
            hosts.clone(),
            trusting_ours(),
            TIME_LIMITS,
            names,
            Duration::ZERO,
        );
        Reached {
            dialer: Arc::new(Dialer::InProcess(connector)),
            hosts,
        }
    };
    on_net_from(Start::Source, "referers", reached, |runtime, event_loop| {
        let plain = Site::start().unwrap();
        let secure = Site::start_tls(Serving::default()).unwrap();
        let by_name = |site: &Site| site.origin.replace("127.0.0.1", "a.test");
        let got = recorded(
            runtime,
            event_loop,
            &format!(
                "const go = async (name, url, referrerPolicy) => {{
    await net.fetch(`${{url}}/ok`, {{ referrer: 'https://from.test/x?q', referrerPolicy }}).then(text);
    const [{{ headers }}] = JSON.parse(await (await net.fetch(`${{url}}/seen`)).text());
    return headers.referer ?? null;
}};
note('got', (async () => {{
    const got = [];
    for (const policy of ['', 'no-referrer-when-downgrade', 'strict-origin', 'origin', 'unsafe-url']) {{
        for (const url of ['{}', '{}']) got.push(await go(policy, url, policy));
    }}
    return got;
}})());",
                by_name(&plain),
                by_name(&secure)
            ),
        );
        let (whole, origin) = ("https://from.test/x?q", "https://from.test/");
        assert_eq!(
            got["got"],
            json!([
                null, origin, // the default, strict-origin-when-cross-origin
                null, whole, null, origin, origin, origin, whole, whole
            ])
        );
    });
}
