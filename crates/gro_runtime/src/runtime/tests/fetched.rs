//! The `Response` of what the host fetched (`host/fetched.rs`), over a source
//! of the tests' own, on started runtimes: each way to read its body, what a
//! stream of it asks its source for, and what a program can and can't reach.

use std::time::Duration;

use super::*;
use crate::host::body::testing::{DROPPED_SOURCES, PULLED, bodies, counts};
use crate::host::fetched::NATIVE_MEMBERS;
use crate::host::later::testing::{
    drain, drain_within, event_loop, pending, prepare, recorded, results, run,
};
use crate::web_script::WebScriptSources;

/// The JS these tests define: `answer`, a response with what's given over
/// the defaults, ended by a signal when it's given one; `of`, one with a body;
/// `note`, which records how a promise settled; and `readers`, each way to
/// read a response's body to its end, as text.
const FETCHES: &str = r"
globalThis.answer = (given = {}, signal) => fetched(JSON.stringify({
	status: 200, reason: 'OK', headers: [], body: null, url: 'https://a.test/x', redirected: false,
	...given,
}), signal);
globalThis.of = (body, signal) => answer({ body }, signal);
globalThis.shown = (error) => error instanceof Error ? `${error.name}: ${error.message}` : [error];
globalThis.note = (label, promise) => promise.then(
	(value) => { results[label] = value === undefined ? 'undefined' : value; },
	(error) => { results[label] = shown(error); },
);
globalThis.decode = (bytes) => new TextDecoder().decode(bytes);
globalThis.gather = async (stream) => {
	let text = '';
	for await (const chunk of stream) text += typeof chunk === 'string' ? chunk : decode(chunk);
	return text;
};
globalThis.readers = {
	text: (r) => r.text(),
	bytes: async (r) => decode(await r.bytes()),
	array_buffer: async (r) => decode(await r.arrayBuffer()),
	blob: async (r) => (await r.blob()).text(),
	text_after_body: (r) => (r.body, r.text()),
	text_stream: (r) => gather(r.textStream()),
	for_await: (r) => gather(r.body),
	reader: async (r) => {
		const reader = r.body.getReader();
		let text = '';
		for (;;) {
			const { done, value } = await reader.read();
			if (done) return text;
			text += decode(value);
		}
	},
	byob: async (r) => {
		const reader = r.body.getReader({ mode: 'byob' });
		let text = '';
		for (;;) {
			const { done, value } = await reader.read(new Uint8Array(3));
			if (done) return text + (value.byteLength === 0 ? '' : 'a last view with bytes');
			text += decode(value);
		}
	},
	pipe_to: async (r) => {
		let text = '';
		await r.body.pipeTo(new WritableStream({ write: (chunk) => { text += decode(chunk); } }));
		return text;
	},
	pipe_through: (r) => gather(r.body.pipeThrough(new TransformStream())),
	rewrapped: (r) => new Response(r.body, r).text(),
	request: (r) =>
		new Request('https://b.test/', { method: 'POST', body: r.body, duplex: 'half' }).text(),
	request_of_a_request: (r) =>
		new Request(
			new Request('https://b.test/', { method: 'POST', body: r.body, duplex: 'half' }),
		).text(),
	clone: (r) => r.clone().text(),
	cloned: (r) => (r.clone(), r.text()),
	clone_of_a_clone: (r) => r.clone().clone().bytes().then(decode),
};
";

/// Runs `test` on a run's started runtime, from source, over an event loop of
/// its own, with [`NATIVE_MEMBERS`] and [`FETCHES`]. The runtime is torn
/// down as a spent one is, with every source dropped.
fn on_fetches<R: Send + 'static>(
    name: &str,
    test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime) -> R + Send + 'static,
) -> R {
    on_fetches_from(Start::Source, name, test)
}

/// [`on_fetches`], started as `start` says.
fn on_fetches_from<R: Send + 'static>(
    start: Start,
    name: &str,
    test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime) -> R + Send + 'static,
) -> R {
    let snapshot = (start == Start::Snapshot).then(child_snapshot);
    on_loader(&format!("fetched_{name}_{start:?}"), move |loader| {
        let event_loop = event_loop();
        let (runtime, result) = {
            let _entered = event_loop.enter();
            let mut runtime = start_runtime(
                snapshot,
                Some(crate::test_support::web_scripts()),
                ConsoleOptions::default(),
                HostState::default(),
                loader,
            )
            .unwrap();
            prepare(&mut runtime, NATIVE_MEMBERS);
            run(&mut runtime, FETCHES);
            let result = test(&mut runtime, &event_loop);
            (runtime, result)
        };
        drop(SpentRuntime::new(runtime, event_loop));
        result
    })
}

/// What `source`, a function's body, returned, as JSON.
fn returned(runtime: &mut JsRuntime, source: &str) -> Value {
    script_json(
        runtime,
        format!("JSON.stringify((() => {{ {source} }})() ?? null)"),
    )
}

/// Changes where `runtime` finds the scripts it loads, returning what was
/// there.
fn swap_scripts(runtime: &mut JsRuntime, scripts: WebScriptSources) -> WebScriptSources {
    let isolate = runtime.v8_isolate();
    let state = isolate
        .remove_slot::<Rc<crate::runtime_state::RuntimeState>>()
        .unwrap();
    let mut state =
        Rc::try_unwrap(state).unwrap_or_else(|_| panic!("a call still holds the state"));
    let had = std::mem::replace(&mut state.web_scripts, scripts);
    isolate.set_slot(Rc::new(state));
    had
}

/// No script at all.
const NO_SCRIPTS: WebScriptSources = WebScriptSources {
    table: &[],
    files: None,
    cache: &[],
};

/// Every way to read a body gives all of it, whatever its chunks, or its
/// source's failure, and the source is dropped by the end.
#[test]
fn every_reader_gives_the_whole_body_or_its_failure() {
    on_fetches("readers", |runtime, event_loop| {
        for (steps, expected) in [
            ("", ""),
            ("+ab", "ab"),
            ("+ab ~cde +f ~ghijkl +m", "abcdefghijklm"),
            ("!cut", "TypeError: cut"),
            ("+ab ~cd !cut", "TypeError: cut"),
        ] {
            let before = DROPPED_SOURCES.get();
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "for (const [name, read] of Object.entries(readers)) \
                     note(name, read(of('{steps}')));"
                ),
            );
            let got = got.as_object().unwrap();
            assert_eq!(got.len(), 17, "{steps}: {got:?}");
            for (name, read) in got {
                assert_eq!(read, expected, "{steps} {name}");
            }
            assert_eq!(DROPPED_SOURCES.get() - before, 17, "{steps}");
        }
    });
}

/// `json()` parses the whole, and `blob()` and `formData()` go by the type in
/// the headers.
#[test]
fn json_blob_and_form_data_read_the_whole() {
    on_fetches("json_blob_and_form_data", |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            r#"note('json', of('+{"a": ~[1, +2]}').json());
note('no_json', of('').json().catch((error) => error.name));
note('failed', of('+{ !cut').json());
note('blob', answer({ headers: [['Content-Type', 'Text/HTML']], body: '+ab +cd' }).blob()
	.then((blob) => [blob.type, blob.size]));
const headers = [['Content-Type', 'application/x-www-form-urlencoded']];
note('form', answer({ headers, body: '+a=b+%C3 ~%A9&c' }).formData().then((form) => [...form]));
note('failed_form', answer({ headers, body: '+a=b !cut' }).formData());
headers[0][1] = 'multipart/form-data; boundary=B';
note('no_form', answer({ headers, body: '+a=b' }).formData());"#,
        );
        assert_eq!(
            got,
            json!({
                "json": {"a": [1, 2]},
                "no_json": "SyntaxError",
                "failed": "TypeError: cut",
                "blob": ["text/html", 4],
                "form": [["a", "b \u{e9}"], ["c", ""]],
                "no_form": "TypeError: Failed to read the body as form data: the boundary isn't in it",
                "failed_form": "TypeError: cut",
            })
        );
    });
}

/// A read of the whole makes no stream: with no streams' script to load, each
/// works still, and `.body` doesn't. What it gives is in a buffer of its own.
#[test]
fn a_whole_read_makes_no_stream() {
    on_fetches("no_stream", |runtime, event_loop| {
        run(runtime, "of(null); new Blob([]);");
        swap_scripts(runtime, NO_SCRIPTS);
        let got = recorded(
            runtime,
            event_loop,
            "for (const name of ['text', 'bytes', 'array_buffer', 'blob']) {
	note(name, readers[name](of('+ab ~cd')));
}
note('own', of('+ab ~cd').bytes().then((bytes) => bytes.buffer.byteLength));
note('body', (async () => { of('+ab').body; })());",
        );
        assert_eq!(
            got,
            json!({
                "text": "abcd",
                "bytes": "abcd",
                "array_buffer": "abcd",
                "blob": "abcd",
                "own": 4,
                "body": "Error: the binary holds no script ext:deno_web/06_streams.js",
            })
        );
    });
}

/// A streaming compile reads the whole of a fetched module.
#[test]
fn a_fetched_module_compiles() {
    on_fetches("wasm", |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            r"const headers = [['content-type', 'application/wasm']];
const module = (steps) => answer({ headers, body: steps });
note('compiled', WebAssembly.compileStreaming(module('+\0asm ~\x01\0\0\0'))
	.then((module) => module instanceof WebAssembly.Module));
note('made', WebAssembly.instantiateStreaming(module('+\0a +sm\x01\0\0\0'))
	.then((made) => Object.keys(made)));
note('cut', WebAssembly.compileStreaming(module('+\0asm !cut')));
note('status', WebAssembly.compileStreaming(answer({ status: 404, headers, body: '+x' })));",
        );
        assert_eq!(
            got,
            json!({
                "compiled": true,
                "made": ["module", "instance"],
                "cut": "TypeError: cut",
                "status": "TypeError: WebAssembly response has status code 404",
            })
        );
    });
}

/// A stream pulls its source once for each chunk a reader asks for, and never
/// ahead: not as it's made, piped to nothing, or teed.
#[test]
fn a_stream_asks_for_a_chunk_only_when_one_is_read() {
    on_fetches("lazy", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.r = of('+ab ~cd'); globalThis.b = r.body; globalThis.c = of('+ab').clone();",
        );
        assert!(drain(runtime, event_loop), "the event loop hung");
        assert_eq!(counts(), (0, 0));
        assert_eq!(
            returned(
                runtime,
                "return [r.body === b, r.bodyUsed, b.locked, c.bodyUsed];"
            ),
            json!([true, false, false, false])
        );
        run(runtime, "globalThis.reader = b.getReader();");
        for (expected, after) in [
            (json!([false, "ab"]), (1, 0)),
            (json!([false, "cd"]), (2, 0)),
            (json!([true, "none"]), (3, 1)),
            (json!([true, "none"]), (3, 1)),
        ] {
            let got = recorded(
                runtime,
                event_loop,
                "note('r', reader.read().then(({ done, value }) => \
                 [done, value === undefined ? 'none' : decode(value)]));",
            );
            assert_eq!((got, counts()), (json!({"r": expected}), after));
        }
        assert_eq!(
            returned(runtime, "return [r.bodyUsed, b.locked];"),
            json!([true, true])
        );
    });
}

/// A BYOB read takes what fits its view and leaves the rest for the next,
/// pulling again only for what it still needs, and ends with a view of
/// nothing. An end inside a wide element is an error.
#[test]
fn a_byob_reader_fills_its_own_views() {
    on_fetches("byob", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.reader = of('+abcde ~f').body.getReader({ mode: 'byob' });
globalThis.next = (view, options) => note('r', reader.read(view, options).then(
	({ done, value }) => [done, value.constructor.name, decode(value)],
));",
        );
        for (read, expected, pulled) in [
            (
                "next(new Uint8Array(2))",
                json!([false, "Uint8Array", "ab"]),
                1,
            ),
            (
                "next(new DataView(new ArrayBuffer(2)))",
                json!([false, "DataView", "cd"]),
                1,
            ),
            (
                "next(new Uint8Array(4), { min: 2 })",
                json!([false, "Uint8Array", "ef"]),
                2,
            ),
            (
                "next(new Uint8Array(4))",
                json!([true, "Uint8Array", ""]),
                3,
            ),
        ] {
            let got = recorded(runtime, event_loop, read);
            assert_eq!(
                (got, PULLED.get()),
                (json!({"r": expected}), pulled),
                "{read}"
            );
        }
        let got = recorded(
            runtime,
            event_loop,
            "note('odd', of('+abc').body.getReader({ mode: 'byob' }).read(new Uint16Array(4), { min: 2 }));",
        );
        assert_eq!(
            got,
            json!({"odd": "TypeError: Insufficient bytes to fill elements in the given buffer"})
        );
        assert_eq!(DROPPED_SOURCES.get(), 2);
    });
}

/// Cancelling a stream part-way drops the source, at once when it's idle and
/// with its task when a read is pending, whose promise ends as the streams
/// have it, and later reads find the end.
#[test]
fn cancelling_a_stream_lets_go_of_the_source() {
    on_fetches("cancel", |runtime, event_loop| {
        run(runtime, "of('+ab').body.cancel('why');");
        assert_eq!(counts(), (0, 1));
        run(
            runtime,
            "globalThis.r = of('+ab ~cd'); globalThis.reader = r.body.getReader();",
        );
        let got = recorded(
            runtime,
            event_loop,
            "note('r', reader.read().then(({ value }) => decode(value)));",
        );
        assert_eq!((got, counts()), (json!({"r": "ab"}), (1, 1)));
        run(runtime, "void reader.cancel('why');");
        assert_eq!(counts(), (1, 2));
        let got = recorded(
            runtime,
            event_loop,
            "note('r', reader.read().then(({ done }) => done)); note('text', r.text());",
        );
        assert_eq!(
            got,
            json!({
                "r": true,
                "text": "TypeError: Body is unusable: Body has already been read or cancelled",
            })
        );
        for mode in ["undefined", "{ mode: 'byob' }"] {
            let before = DROPPED_SOURCES.get();
            run(
                runtime,
                &format!(
                    "results = {{}};
globalThis.reader = of('never').body.getReader({mode});
note('pending', reader.read(new Uint8Array(2)).then(({{ done }}) => done));"
                ),
            );
            runtime.v8_isolate().perform_microtask_checkpoint();
            event_loop.block_on(tokio::task::yield_now());
            assert_eq!(pending(runtime), 1);
            run(
                runtime,
                "note('cancel', reader.cancel('why')); note('closed', reader.closed);",
            );
            assert_eq!(pending(runtime), 0);
            assert!(drain(runtime, event_loop), "the event loop hung");
            event_loop.block_on(tokio::task::yield_now());
            assert_eq!(
                results(runtime),
                json!({"pending": true, "cancel": "undefined", "closed": "undefined"}),
                "{mode}"
            );
            assert_eq!(DROPPED_SOURCES.get() - before, 1, "{mode}");
        }
        // a loop left early cancels too
        let before = DROPPED_SOURCES.get();
        let got = recorded(
            runtime,
            event_loop,
            "note('left', (async () => { for await (const chunk of of('+ab ~cd').body) return decode(chunk); })());",
        );
        assert_eq!(got, json!({"left": "ab"}));
        assert_eq!(DROPPED_SOURCES.get() - before, 1);
    });
}

/// A read left pending by its reader's release holds no run open. The chunk it
/// asked for goes to the next reader, pulled once, whose read holds the run again.
#[test]
fn a_reader_released_mid_read_loses_no_chunk() {
    on_fetches("released", |runtime, event_loop| {
        for reads_at_once in [true, false] {
            let before = PULLED.get();
            let take = "globalThis.second = b.getReader();
note('second', second.read().then(({ value }) => decode(value)));";
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "globalThis.b = of('~ab +cd').body;
globalThis.first = b.getReader();
note('first', first.read().catch((error) => error.name));
first.releaseLock();
{}",
                    if reads_at_once { take } else { "" }
                ),
            );
            assert_eq!(got["first"], "TypeError");
            if !reads_at_once {
                assert_eq!(results(runtime), json!({"first": "TypeError"}));
                let got = recorded(runtime, event_loop, take);
                assert_eq!(got, json!({"second": "ab"}));
            }
            assert_eq!(PULLED.get() - before, 1, "{reads_at_once}");
            let got = recorded(
                runtime,
                event_loop,
                "note('rest', second.read().then(({ value }) => decode(value)));",
            );
            assert_eq!(got, json!({"rest": "cd"}));
        }
    });
}

/// The JS of the tests of `closed`: `modes`, each kind of reader, `take`, which
/// reads with either, and `held`, whose readers a test keeps.
const CLOSED: &str = r"
globalThis.modes = { default: undefined, byob: { mode: 'byob' } };
globalThis.take = async (reader) => {
	const { done, value } = await reader.read(new Uint8Array(8));
	return done ? 'end' : decode(value);
};
globalThis.held = {};
";

/// How long a run that something holds is given to end, and doesn't.
const HOLDS: Duration = Duration::from_millis(100);

/// A reader's `closed` settles as the body ends or fails with no read pending,
/// once, whether it's read before a read, after one, or after the end, and by
/// a clone's reader as by the response's.
#[test]
fn closed_settles_with_no_read_pending() {
    on_fetches("closed", |runtime, event_loop| {
        run(runtime, CLOSED);
        for (steps, reads, expected) in [
            ("", 0, "undefined"),
            ("!cut", 0, "TypeError: cut"),
            ("+ab", 1, "undefined"),
            ("+ab !cut", 1, "TypeError: cut"),
            ("~ab ~cd", 2, "undefined"),
            ("~ab ~cd !cut", 2, "TypeError: cut"),
        ] {
            for first in ["closed", "read", "end"] {
                let got = recorded(
                    runtime,
                    event_loop,
                    &format!(
                        "for (const [name, mode] of Object.entries(modes)) {{
	for (const [whose, body] of [['own', of('{steps}').body], ['clone', of('{steps}').clone().body]]) {{
		const label = `${{whose}} ${{name}}`;
		const reader = body.getReader(mode);
		note(label, (async () => {{
			if ('{first}' === 'closed') void reader.closed.catch(() => {{}});
			for (let i = 0; i < {reads}; i++) await take(reader);
			if ('{first}' === 'end') await take(reader).catch(() => {{}});
			await reader.closed;
			return reader.closed;
		}})());
	}}
}}"
                    ),
                );
                assert_eq!(
                    got,
                    json!({
                        "own default": expected, "own byob": expected,
                        "clone default": expected, "clone byob": expected,
                    }),
                    "{steps} {first}"
                );
            }
        }
        // the program's own error, by a signal
        let got = recorded(
            runtime,
            event_loop,
            "const controller = new AbortController();
const reader = of('+ab never', controller.signal).body.getReader();
note('closed', reader.closed);
take(reader).then(() => controller.abort('why'));",
        );
        assert_eq!(got, json!({"closed": ["why"]}));
    });
}

/// A read of `closed` pulls one chunk ahead, whichever comes first, and a read
/// takes that chunk: none is pulled twice, lost, or given out of order. Once a
/// chunk is held, nothing more is pulled and the run is free to end. A reader
/// whose `closed` nobody read, or that was only printed, pulls none.
#[test]
fn a_read_of_closed_pulls_one_chunk_ahead() {
    on_fetches("closed_ahead", |runtime, event_loop| {
        run(runtime, CLOSED);
        for mode in ["default", "byob"] {
            let before = PULLED.get();
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "held.reader = of('~ab ~cd +ef +gh').body.getReader(modes.{mode});
held.reader[Symbol.for('Deno.privateCustomInspect')](() => {{}}, {{}});"
                ),
            );
            assert_eq!((got, PULLED.get() - before), (json!({}), 0), "{mode}");
            let got = recorded(runtime, event_loop, "note('closed', held.reader.closed);");
            assert_eq!((got, PULLED.get() - before), (json!({}), 1), "{mode}");
            let got = recorded(runtime, event_loop, "note('one', take(held.reader));");
            assert_eq!(
                (got, PULLED.get() - before),
                (json!({"one": "ab"}), 2),
                "{mode}"
            );
            // the first takes what's held, and the next what's pulled as it does
            let got = recorded(
                runtime,
                event_loop,
                "note('two', Promise.all([take(held.reader), take(held.reader)]));",
            );
            assert_eq!(
                (got, PULLED.get() - before),
                (json!({"two": ["cd", "ef"]}), 4),
                "{mode}"
            );
            let got = recorded(
                runtime,
                event_loop,
                "note('rest', Promise.all([take(held.reader), take(held.reader)])); note('closed', held.reader.closed);",
            );
            assert_eq!(
                (got, PULLED.get() - before),
                (json!({"rest": ["gh", "end"], "closed": "undefined"}), 5),
                "{mode}"
            );
            // reads made while the chunk is on its way
            let before = PULLED.get();
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "held.reader = of('~ab ~cd ~ef').body.getReader(modes.{mode});
note('closed', held.reader.closed);
setTimeout(() => note('all', Promise.all([1, 2, 3, 4].map(() => take(held.reader)))), 5);"
                ),
            );
            assert_eq!(
                (got, PULLED.get() - before),
                (
                    json!({"closed": "undefined", "all": ["ab", "cd", "ef", "end"]}),
                    4
                ),
                "{mode}"
            );
        }
    });
}

/// A body whose `closed` alone was read is unused, and each way to read it gives
/// all of it, its failure, or its abort's reason, though its stream has begun:
/// with the chunk pulled ahead on its way, or held, or with the end met already.
#[test]
fn a_body_whose_closed_was_read_is_still_whole() {
    on_fetches("closed_whole", |runtime, event_loop| {
        run(runtime, CLOSED);
        run(
            runtime,
            "globalThis.closed_read = async (r, mode, waits) => {
	const reader = r.body.getReader(mode);
	reader.closed.catch(() => {});
	if (waits) await new Promise((go) => setTimeout(go, 5));
	reader.releaseLock();
	if (r.bodyUsed) throw new Error('used');
	return r;
};",
        );
        for (steps, abort, expected) in [
            ("", "", json!("")),
            ("+ab", "", json!("ab")),
            ("+ab ~cd", "", json!("abcd")),
            ("~ab +cd", "", json!("abcd")),
            ("!cut", "", json!("TypeError: cut")),
            ("+ab !cut", "", json!("TypeError: cut")),
            ("+ab ~cd", "c.abort('why');", json!(["why"])),
            ("never", "c.abort('why');", json!(["why"])),
        ] {
            for waits in [false, true] {
                let got = recorded(
                    runtime,
                    event_loop,
                    &format!(
                        "for (const [name, read] of Object.entries(readers)) {{
	for (const [kind, mode] of Object.entries(modes)) {{
		const c = new AbortController();
		note(`${{name}} ${{kind}}`, closed_read(of('{steps}', c.signal), mode, {waits}).then((r) => {{
			{abort}
			return read(r);
		}}));
	}}
}}"
                    ),
                );
                let got = got.as_object().unwrap();
                assert_eq!(got.len(), 34, "{steps}: {got:?}");
                for (name, read) in got {
                    assert_eq!(read, &expected, "{steps} {abort} {name} {waits}");
                }
            }
        }
        // what's made of the whole, by the type in the headers
        for waits in [false, true] {
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    r"globalThis.typed = (type, body) => answer({{ headers: [['Content-Type', type]], body }});
globalThis.whole = async (r, how) => how(await closed_read(r, undefined, {waits}));
note('json', whole(of('+[1, ~2]'), (r) => r.json()));
note('form', whole(typed('application/x-www-form-urlencoded', '+a=b ~&c'), (r) => r.formData())
	.then((form) => [...form]));
note('blob', whole(typed('text/html', '+ab ~cd'), (r) => r.blob()).then((blob) => [blob.type, blob.size]));
note('compiled', whole(typed('application/wasm', '+\0asm ~\x01\0\0\0'), WebAssembly.compileStreaming)
	.then((module) => module instanceof WebAssembly.Module));"
                ),
            );
            assert_eq!(
                got,
                json!({
                    "json": [1, 2],
                    "form": [["a", "b"], ["c", ""]],
                    "blob": ["text/html", 4],
                    "compiled": true,
                }),
                "{waits}"
            );
        }
    });
}

/// The chunk pulled ahead holds the run open until it comes, its reader is
/// released, or the body is cancelled. Released, it's still pulled, for the next
/// reader, whose read holds the run again and which pulls none ahead unless its
/// own `closed` is read.
#[test]
fn a_watched_closed_holds_the_run_until_its_reader_is_released() {
    on_fetches("closed_holds", |runtime, event_loop| {
        run(runtime, CLOSED);
        for mode in ["default", "byob"] {
            // whether a read is pending beside the watch or none is
            for read in ["", "note('read', take(held.reader));"] {
                for (end, closed) in [
                    (
                        "held.reader.releaseLock();",
                        json!(
                            "TypeError: Reader was released and can no longer be used to monitor \
                             the stream's closedness."
                        ),
                    ),
                    ("void held.reader.cancel();", json!("undefined")),
                ] {
                    run(
                        runtime,
                        &format!(
                            "results = {{}};
held.reader = of('+ab never').body.getReader(modes.{mode});
note('closed', held.reader.closed);
note('first', take(held.reader).then((text) => {{ {read} return text; }}));"
                        ),
                    );
                    assert!(!drain_within(runtime, event_loop, HOLDS), "{mode} {read}");
                    assert_eq!(results(runtime), json!({"first": "ab"}), "{mode} {read}");
                    run(runtime, end);
                    assert!(drain(runtime, event_loop), "{mode} {read} {end}");
                    assert_eq!(results(runtime)["closed"], closed, "{mode} {read} {end}");
                }
            }
            for next in ["default", "byob"] {
                let before = PULLED.get();
                run(
                    runtime,
                    &format!(
                        "results = {{}};
held.body = of('~ab +cd +ef').body;
held.reader = held.body.getReader(modes.{mode});
void held.reader.closed.catch(() => {{}});
note('first', take(held.reader).catch((error) => error.name));
setTimeout(() => {{
	held.reader.releaseLock();
	held.reader = held.body.getReader(modes.{next});
	note('second', take(held.reader));
}}, 5);"
                    ),
                );
                assert!(drain(runtime, event_loop), "the event loop hung");
                assert_eq!(
                    results(runtime),
                    json!({"first": "TypeError", "second": "ab"}),
                    "{mode} {next}"
                );
                assert_eq!(PULLED.get() - before, 1, "{mode} {next}");
            }
        }
    });
}

/// A BYOB read made after one whose reader was released, while the source was
/// still to answer, finds the end or what's left ahead of it, of a fetched body
/// and of an async iterable's.
#[test]
fn a_byob_read_after_a_released_one_finds_the_end() {
    on_fetches("byob_released_end", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.iterated = (texts) => new Response((async function* () {
	for (const text of texts) {
		await null;
		yield text;
	}
	await new Promise((go) => setTimeout(go, 1));
})());
globalThis.after_release = async (r, waits, mode) => {
	const { body } = r;
	// started, so the read asks for a chunk
	await new Promise((go) => setTimeout(go, 1));
	const released = body.getReader({ mode: 'byob' });
	released.read(new Uint8Array(4)).catch(() => {});
	released.releaseLock();
	if (waits) await new Promise((go) => setTimeout(go, 5));
	const reader = body.getReader({ mode });
	const got = [];
	for (;;) {
		const { done, value } = await reader.read(new Uint8Array(4));
		if (done) return [...got, value === undefined ? 'end' : value.byteLength];
		got.push(decode(value));
	}
};",
        );
        let got = recorded(
            runtime,
            event_loop,
            "for (const mode of ['byob', undefined]) {
	for (const waits of [false, true]) {
		const label = mode + ' ' + waits;
		note('empty ' + label, after_release(of(''), waits, mode));
		note('some ' + label, after_release(of('+ab ~cd'), waits, mode));
		note('iterated empty ' + label, after_release(iterated([]), waits, mode));
		note('iterated some ' + label, after_release(iterated(['ab', 'cd']), waits, mode));
	}
}",
        );
        let got = got.as_object().unwrap();
        assert_eq!(got.len(), 16, "{got:?}");
        for (label, read) in got {
            let end = if label.contains("byob") {
                json!(0)
            } else {
                json!("end")
            };
            let expected = if label.contains("some") {
                json!(["ab", "cd", end])
            } else {
                json!([end])
            };
            assert_eq!(read, &expected, "{label}");
        }
    });
}

/// A read whose reader was released, or whose clone was cancelled, holds the run
/// no longer, though no `closed` was read. The next reader's holds it again.
#[test]
fn a_released_read_holds_no_run() {
    on_fetches("released_holds", |runtime, event_loop| {
        run(runtime, CLOSED);
        for mode in ["default", "byob"] {
            for next in ["default", "byob"] {
                run(
                    runtime,
                    &format!(
                        "held.body = of('never').body;
held.reader = held.body.getReader(modes.{mode});
void take(held.reader).catch(() => {{}});"
                    ),
                );
                assert!(!drain_within(runtime, event_loop, HOLDS), "{mode} {next}");
                run(runtime, "held.reader.releaseLock();");
                assert!(drain(runtime, event_loop), "{mode} {next}");
                run(
                    runtime,
                    &format!(
                        "held.reader = held.body.getReader(modes.{next}); void take(held.reader);"
                    ),
                );
                assert!(!drain_within(runtime, event_loop, HOLDS), "{mode} {next}");
                run(runtime, "void held.reader.cancel();");
                assert!(drain(runtime, event_loop), "{mode} {next}");
                // a pull made since a release is let go of by the next
                run(
                    runtime,
                    &format!(
                        "held.body = of('~ab never').body;
// started, so the read asks for a chunk
setTimeout(() => {{
	held.reader = held.body.getReader(modes.{mode});
	void take(held.reader).catch(() => {{}});
	held.reader.releaseLock();
}}, 1);"
                    ),
                );
                assert!(drain(runtime, event_loop), "{mode} {next}");
                run(
                    runtime,
                    &format!(
                        "results = {{}};
held.reader = held.body.getReader(modes.{next});
note('ab', take(held.reader));
void take(held.reader).catch(() => {{}});"
                    ),
                );
                assert!(!drain_within(runtime, event_loop, HOLDS), "{mode} {next}");
                assert_eq!(results(runtime), json!({"ab": "ab"}), "{mode} {next}");
                run(runtime, "held.reader.releaseLock();");
                assert!(drain(runtime, event_loop), "{mode} {next}");
                run(runtime, "void held.body.cancel();");
            }
            for reads in ["r", "c"] {
                for end in ["releaseLock()", "cancel()"] {
                    run(
                        runtime,
                        &format!(
                            "held.r = of('never');
held.c = held.r.clone();
held.reader = held.{reads}.body.getReader(modes.{mode});
void take(held.reader).catch(() => {{}});"
                        ),
                    );
                    assert!(!drain_within(runtime, event_loop, HOLDS), "{reads} {end}");
                    run(
                        runtime,
                        &format!("void held.reader.{end}?.catch(() => {{}});"),
                    );
                    assert!(drain(runtime, event_loop), "{mode} {reads} {end}");
                }
            }
        }
    });
}

/// A clone's reader is watched as its response's is: the run is held while
/// either waits, and let go of once each that did is released or cancelled.
#[test]
fn a_clone_s_watched_closed_holds_the_run_as_its_response_s_does() {
    on_fetches("closed_clone", |runtime, event_loop| {
        run(runtime, CLOSED);
        for mode in ["default", "byob"] {
            for end in ["releaseLock()", "cancel()"] {
                run(
                    runtime,
                    &format!(
                        "results = {{}};
held.r = of('+ab never');
held.c = held.r.clone().clone();
held.r = held.r.body.getReader(modes.{mode});
held.c = held.c.body.getReader(modes.{mode});
for (const name of ['r', 'c']) {{
	void held[name].closed.catch(() => {{}});
	note(name, take(held[name]));
}}"
                    ),
                );
                assert!(!drain_within(runtime, event_loop, HOLDS), "{mode} {end}");
                assert_eq!(results(runtime), json!({"r": "ab", "c": "ab"}), "{mode}");
                run(runtime, &format!("void held.r.{end};"));
                assert!(!drain_within(runtime, event_loop, HOLDS), "{mode} {end}");
                run(runtime, &format!("void held.c.{end};"));
                assert!(drain(runtime, event_loop), "{mode} {end}");
            }
            // one waits alone, the other never read
            for waits in ["r", "c"] {
                for end in ["releaseLock()", "cancel()"] {
                    run(
                        runtime,
                        &format!(
                            "held.r = of('+ab never');
held.c = held.r.clone();
held.reader = held.{waits}.body.getReader(modes.{mode});
void held.reader.closed.catch(() => {{}});
void take(held.reader);"
                        ),
                    );
                    assert!(!drain_within(runtime, event_loop, HOLDS), "{waits} {end}");
                    run(runtime, &format!("void held.reader.{end};"));
                    assert!(drain(runtime, event_loop), "{mode} {waits} {end}");
                }
            }
            // a read of the one holds what the other's release let go of
            run(
                runtime,
                &format!(
                    "results = {{}};
held.r = of('never');
held.body = held.r.clone().body;
held.c = held.body.getReader(modes.{mode});
held.r = held.r.body.getReader(modes.{mode});
void held.c.closed.catch(() => {{}});"
                ),
            );
            assert!(!drain_within(runtime, event_loop, HOLDS), "{mode}");
            run(runtime, "held.c.releaseLock();");
            assert!(drain(runtime, event_loop), "{mode}");
            run(runtime, "note('read', take(held.r));");
            assert!(!drain_within(runtime, event_loop, HOLDS), "{mode}");
            run(runtime, "void held.r.cancel(); void held.body.cancel();");
            assert!(drain(runtime, event_loop), "{mode}");
        }
    });
}

/// A clone's read of a chunk its response's stream already holds waits on
/// nothing, so it takes up no hold on the pull that a released reader left.
#[test]
fn a_clone_s_read_of_a_held_chunk_holds_no_run() {
    on_fetches("clone_held_chunk", |runtime, event_loop| {
        run(runtime, CLOSED);
        for mode in ["default", "byob"] {
            run(
                runtime,
                &format!(
                    "results = {{}};
held.r = of('+ab never');
held.reader = held.r.clone().body.getReader();
note('ahead', take(held.reader).then((text) => {{
	void take(held.reader).catch(() => {{}});
	setTimeout(() => {{
		held.reader.releaseLock();
		held.c = held.r.clone().body.getReader(modes.{mode});
		note('behind', take(held.c));
	}}, 5);
	return text;
}}));"
                ),
            );
            assert!(drain(runtime, event_loop), "{mode}");
            assert_eq!(
                results(runtime),
                json!({"ahead": "ab", "behind": "ab"}),
                "{mode}"
            );
            run(runtime, "void take(held.c);");
            assert!(!drain_within(runtime, event_loop, HOLDS), "{mode}");
            run(runtime, "void held.c.cancel(); void held.r.body.cancel();");
            // the first clone's side still reads nothing, and holds nothing
            assert!(drain(runtime, event_loop), "{mode}");
        }
    });
}

/// A clone and its response each get the whole body however far apart they
/// read, in buffers of their own, from one pull a chunk. One cancelled leaves
/// the other reading, and both cancelled drops the source.
#[test]
fn a_clone_reads_apart_from_its_response() {
    on_fetches("tee", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.r = of('+ab ~cd +ef');
globalThis.c = r.clone();
globalThis.slow = r.body.getReader();
globalThis.next = async (reader) => {
	const { done, value } = await reader.read();
	if (done) return 'end';
	const text = decode(value);
	value.fill(0);
	return text;
};",
        );
        let got = recorded(
            runtime,
            event_loop,
            "note('slow', next(slow)); note('fast', c.text());",
        );
        assert_eq!(got, json!({"slow": "ab", "fast": "abcdef"}));
        assert_eq!(counts(), (4, 1));
        let got = recorded(
            runtime,
            event_loop,
            "note('slow', (async () => [await next(slow), await next(slow), await next(slow)])());",
        );
        assert_eq!(got, json!({"slow": ["cd", "ef", "end"]}));
        assert_eq!(counts(), (4, 1));
        for (cancelled, kept) in [("r", "c"), ("c", "r")] {
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "globalThis.r = of('+ab ~cd');
globalThis.c = r.clone();
void {cancelled}.body.cancel('why');
note('kept', {kept}.text());"
                ),
            );
            assert_eq!(got, json!({"kept": "abcd"}), "{cancelled}");
        }
        assert_eq!(DROPPED_SOURCES.get(), 3);
        run(
            runtime,
            "globalThis.r = of('+ab'); globalThis.c = r.clone(); void r.body.cancel(1);",
        );
        assert_eq!(DROPPED_SOURCES.get(), 3);
        run(runtime, "void c.body.cancel(2);");
        assert_eq!(DROPPED_SOURCES.get(), 4);
    });
}

/// An abort ends a body nobody has read there and then, and whatever reads it
/// later is rejected with the signal's reason, as it is: whole, by its stream,
/// or by a clone.
#[test]
fn an_abort_ends_an_unread_body_with_its_reason() {
    on_fetches("abort_unread", |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            "globalThis.all = new AbortController();
globalThis.kept = Object.entries(readers).map(([name, read]) => [name, read, of('+ab', all.signal)]);
all.abort('why');",
        );
        assert_eq!(got, json!({}));
        assert_eq!((counts(), bodies(runtime)), ((0, 17), 17));
        let got = recorded(
            runtime,
            event_loop,
            "for (const [name, read, r] of kept) note(name, read(r));",
        );
        for (name, read) in got.as_object().unwrap() {
            assert_eq!(read, &json!(["why"]), "{name}");
        }
        assert_eq!(counts(), (0, 17));
        let got = recorded(
            runtime,
            event_loop,
            "for (const [name, reason] of [['none', undefined], ['null', null]]) {
	const c = new AbortController();
	const r = of('+ab', c.signal);
	c.abort(reason);
	note(name, r.text());
	results[name + '_again'] = [r.bodyUsed, r.type];
}
const c = new AbortController();
const r = of('+ab', AbortSignal.any([new AbortController().signal, c.signal]));
c.abort('one of them');
note('any', r.text());",
        );
        assert_eq!(
            got,
            json!({
                "none": "AbortError: The signal has been aborted",
                "none_again": [true, "basic"],
                "null": [null],
                "null_again": [true, "basic"],
                "any": ["one of them"],
            })
        );
    });
}

/// An abort errors a stream with the reason, idle or waiting for a chunk, and
/// rejects a pending read of the whole. After the end, or a cancel, it
/// changes nothing.
#[test]
fn an_abort_ends_a_read_with_its_reason() {
    on_fetches("abort_reads", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.c = new AbortController();
globalThis.idle = of('+ab ~cd', c.signal).body.getReader();
globalThis.waiting = of('never', c.signal).body.getReader();
globalThis.byob = of('never', c.signal).body.getReader({ mode: 'byob' });
globalThis.whole = of('+ab never', c.signal).text();
globalThis.teed = of('+ab never', c.signal);
globalThis.twin = teed.clone().text();
globalThis.ended = of('+ab', c.signal);
globalThis.ended_text = ended.text();
globalThis.streamed = of('+ab', c.signal).body.getReader();
globalThis.cancelled = of('+ab', c.signal).body.getReader();
void cancelled.cancel('mine');
note('first', idle.read().then(({ value }) => decode(value)));
globalThis.reads = [waiting.read(), byob.read(new Uint8Array(2))];
note('ended', ended_text);
note('streamed', streamed.read().then(() => streamed.read()).then(({ done }) => done));",
        );
        // what never ends keeps the loop from draining
        for _ in 0..20 {
            runtime.v8_isolate().perform_microtask_checkpoint();
            drain_within(runtime, event_loop, Duration::from_millis(2));
        }
        assert_eq!(
            results(runtime),
            json!({"first": "ab", "ended": "ab", "streamed": true})
        );
        let got = recorded(
            runtime,
            event_loop,
            "c.abort('why');
note('idle', idle.read());
note('idle_closed', idle.closed);
note('waiting', reads[0]);
note('byob', reads[1]);
note('whole', whole);
note('twin', twin);
note('teed', teed.text());
note('streamed', streamed.closed);
note('cancelled', cancelled.closed);
note('ended', ended.bytes().catch((error) => error.name));",
        );
        let why = json!(["why"]);
        assert_eq!(
            got,
            json!({
                "idle": why, "idle_closed": why, "waiting": why, "byob": why, "whole": why,
                "twin": why, "teed": why, "streamed": "undefined", "cancelled": "undefined",
                "ended": "TypeError",
            })
        );
        event_loop.block_on(tokio::task::yield_now());
        assert_eq!(DROPPED_SOURCES.get(), 8);
    });
}

/// A signal that has aborted by the time the response is made ends its body,
/// and so does one a program aborts as the promise of the response resolves,
/// by a `then` of its own.
#[test]
fn an_abort_before_a_program_has_the_response_ends_its_body() {
    on_fetches("abort_early", |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            "note('before', of('+ab', AbortSignal.abort('why')).text());
note('stream', of('+ab', AbortSignal.abort('why')).body.getReader().read());
const c = new AbortController();
const prototype = Object.getPrototypeOf(of(null));
Object.defineProperty(prototype, 'then', {
	configurable: true,
	get() { c.abort('as it resolves'); },
});
note('during', new Promise((resolve) => resolve(of('+ab', c.signal))).then((r) => {
	delete prototype.then;
	return r.text();
}));",
        );
        assert_eq!(
            got,
            json!({"before": ["why"], "stream": ["why"], "during": ["as it resolves"]})
        );
        assert_eq!(counts(), (0, 3));
    });
}

/// A signal that lives on keeps no body nobody reads, while a read holds what
/// its signal needs to end it, by a stream, a clone, or whole, with the
/// response and the signal itself let go of.
#[test]
fn a_signal_holds_no_body_and_a_read_holds_its_signal() {
    on_fetches("abort_collected", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.c = new AbortController();
(() => { for (let i = 0; i < 5; i++) of('never', c.signal); of('never', c.signal).body; })();",
        );
        assert_eq!(bodies(runtime), 6);
        for _ in 0..3 {
            runtime.v8_isolate().low_memory_notification();
            assert!(drain(runtime, event_loop), "the event loop hung");
        }
        assert_eq!((bodies(runtime), counts()), (0, (0, 6)));
        for (at, read) in ["text", "bytes", "for_await", "byob", "clone"]
            .into_iter()
            .enumerate()
        {
            run(
                runtime,
                &format!(
                    "results = {{}}; (() => {{ \
                     note('r', readers.{read}(of('never', AbortSignal.any([c.signal])))); }})();"
                ),
            );
            runtime.v8_isolate().perform_microtask_checkpoint();
            event_loop.block_on(tokio::task::yield_now());
            for _ in 0..3 {
                runtime.v8_isolate().low_memory_notification();
            }
            assert_eq!(pending(runtime), 1, "{read}");
            let got = recorded(
                runtime,
                event_loop,
                "c.abort('why'); globalThis.c = new AbortController();",
            );
            assert_eq!(got, json!({"r": ["why"]}), "{read}");
            event_loop.block_on(tokio::task::yield_now());
            assert_eq!(DROPPED_SOURCES.get(), 7 + at, "{read}");
        }
    });
}

/// A program's own `reason`, `any`, and event methods are no part of how a
/// body learns of an abort. Its `aborted` is: the signal's own steps read it
/// (`03_abort_signal.js`), so replacing it breaks only that program's aborts.
#[test]
fn a_patched_signal_changes_no_abort() {
    on_fetches("abort_patched", |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            "const c = new AbortController();
globalThis.ran = [];
for (const [owner, name] of [
	[AbortSignal.prototype, 'reason'], [AbortSignal, 'any'], [AbortSignal.prototype, 'addEventListener'],
	[WeakRef.prototype, 'deref'], [Set.prototype, 'add'], [Array.prototype, Symbol.iterator],
]) {
	Object.defineProperty(owner, name, {
		configurable: true,
		get() { ran.push(String(name)); return 'swapped'; },
	});
}
const r = of('+ab', c.signal);
const s = of('+ab', c.signal).body;
c.abort('why');
note('text', r.text());
note('stream', s.getReader().read());
results.ran = ran;",
        );
        assert_eq!(got, json!({"text": ["why"], "stream": ["why"], "ran": []}));
    });
}

/// A response made of another's body keeps its source, read with no pull of
/// its own, and either's read uses both, as every other kind's does; what was
/// fetched stays with the one the host made.
#[test]
fn a_response_of_its_body_shares_it() {
    on_fetches("rewrapped", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.r = answer({ status: 203, headers: [['x-a', '1']], body: '+ab', redirected: true });
globalThis.w = new Response(r.body, r);",
        );
        assert_eq!(counts(), (0, 0));
        assert_eq!(
            returned(
                runtime,
                "w.headers.set('x-a', '2');
return [r.body === w.body, w.type, w.url, w.redirected, w.status, r.headers.get('x-a')];"
            ),
            json!([true, "default", "", false, 203, "1"])
        );
        let got = recorded(
            runtime,
            event_loop,
            "note('w', w.text()); results.used = [r.bodyUsed, w.bodyUsed, r.body.locked]; note('r', r.text());",
        );
        assert_eq!(
            got,
            json!({
                "w": "ab",
                "used": [true, true, true],
                "r": "TypeError: Body is unusable: Body has already been read or cancelled",
            })
        );
        assert_eq!(counts(), (2, 1));
    });
}

/// A request whose body another was made of answers as one read whole does,
/// though the source is the other's: used, locked, and streamed as nothing.
#[test]
fn a_request_whose_body_was_taken_is_used() {
    on_fetches("taken", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.c = new AbortController();
const post = (body) => new Request('https://b.test/', { method: 'POST', body, duplex: 'half' });
globalThis.given = new Request(post(of('+ab ~cd', c.signal).body));
globalThis.taker = new Request(given);",
        );
        assert_eq!(
            returned(
                runtime,
                "return [given.bodyUsed, given.body.locked, given.body === given.body, taker.bodyUsed];"
            ),
            json!([true, true, true, false])
        );
        let got = recorded(
            runtime,
            event_loop,
            "note('given', given.text()); note('taker', taker.text());",
        );
        assert_eq!(
            got,
            json!({
                "given": "TypeError: Body is unusable: Body has already been read or cancelled",
                "taker": "abcd",
            })
        );
        assert_eq!(counts(), (3, 1));
    });
}

/// A response kept once it's read whole is no longer among what its signal
/// would abort.
#[test]
fn a_whole_read_lets_go_of_the_signal() {
    on_fetches("lets_go", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.c = new AbortController();
globalThis.kept = [of('+ab', c.signal), of('+ab', c.signal)];
globalThis.followers = () => {
	const slots = Object.getOwnPropertySymbols(c.signal);
	return c.signal[slots.find((slot) => slot.description === '[[dependentSignals]]')].size;
};",
        );
        let got = recorded(runtime, event_loop, "note('text', kept[0].text());");
        assert_eq!(got, json!({"text": "ab"}));
        for _ in 0..3 {
            runtime.v8_isolate().low_memory_notification();
            assert!(drain(runtime, event_loop), "the event loop hung");
        }
        assert_eq!(returned(runtime, "return followers();"), json!(1));
    });
}

/// A body nobody reads, nor its clone, holds no run open, nor does one read in
/// part, and each is let go of once it's collected.
#[test]
fn an_unread_body_holds_no_run_and_is_collected() {
    on_fetches("unread", |runtime, event_loop| {
        let got = recorded(
            runtime,
            event_loop,
            "(() => {
	globalThis.kept = [of('never'), of('never').clone(), of('never').body, of('never').body.getReader()];
	const partly = of('+ab never').body.getReader();
	kept.push(partly);
	note('partly', partly.read().then(({ value }) => decode(value)));
})();",
        );
        assert_eq!(got, json!({"partly": "ab"}));
        assert_eq!((bodies(runtime), counts()), (5, (1, 0)));
        run(runtime, "kept = undefined;");
        // what a tee's reader waits for is let go of a turn later
        for _ in 0..3 {
            runtime.v8_isolate().low_memory_notification();
            assert!(drain(runtime, event_loop), "the event loop hung");
        }
        assert_eq!((bodies(runtime), counts()), (0, (1, 5)));
    });
}

/// A response dropped while its body is read, whole or by its stream, is read
/// to the end all the same, and then nothing of it is left.
#[test]
fn a_response_collected_while_it_is_read_is_read_to_its_end() {
    on_fetches("collected", |runtime, event_loop| {
        for (at, read) in ["text", "for_await", "byob", "clone"]
            .into_iter()
            .enumerate()
        {
            run(
                runtime,
                &format!(
                    "results = {{}}; (() => {{ note('r', readers.{read}(of('~ab ~cd'))); }})();"
                ),
            );
            // a stream first pulls once the promise of its start has settled
            runtime.v8_isolate().perform_microtask_checkpoint();
            runtime.v8_isolate().low_memory_notification();
            assert_eq!(pending(runtime), 1, "{read}");
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(results(runtime), json!({"r": "abcd"}), "{read}");
            runtime.v8_isolate().low_memory_notification();
            assert_eq!((bodies(runtime), DROPPED_SOURCES.get()), (0, at + 1));
        }
    });
}

/// What a response answers of what was fetched: a status and headers as they
/// came, whatever the constructor takes, the URL less its fragment, and the
/// headers' refusal of a change, each kept by a clone. It's a `Response` like
/// any, whatever the global is by then.
#[test]
fn a_response_answers_what_was_fetched() {
    on_fetches("answers", |runtime, _| {
        let shown = "const show = (r) => [r.type, r.url, r.redirected, r.status, r.ok, r.statusText,
	[...r.headers], r.body];
const refused = (r) => { try { r.headers.append('a', 'b'); } catch (error) { return shown(error); } };
const given = {
	status: 999,
	reason: 'Odd \u{e9}',
	headers: [['X-B', '2'], ['Set-Cookie', 'a=1'], ['x-b', '\u{e9}'], ['set-cookie', 'b=2']],
	url: 'https://a.test/p?q=1#secret',
	redirected: true,
};";
        run(runtime, "globalThis.Response = 1;");
        let got = returned(
            runtime,
            &format!(
                "{shown} const r = answer(given);
return [show(r), show(r.clone()), show(r.clone().clone()), refused(r), refused(r.clone()), \
                 r.constructor.name, r instanceof r.constructor, r.headers === r.headers];"
            ),
        );
        // each byte is a character, and the source above is UTF-8
        let headers = json!([
            ["set-cookie", "a=1"],
            ["set-cookie", "b=2"],
            ["x-b", "2, \u{c3}\u{a9}"]
        ]);
        let expected = json!([
            "basic",
            "https://a.test/p?q=1",
            true,
            999,
            false,
            "Odd \u{c3}\u{a9}",
            headers,
            null
        ]);
        let refusal = "TypeError: Failed to execute 'append' on 'Headers': Headers are immutable";
        assert_eq!(
            got,
            json!([
                expected, expected, expected, refusal, refusal, "Response", true, true
            ])
        );
        assert_eq!(
            returned(
                runtime,
                "const r = answer(); return [r.type, r.redirected, r.ok];"
            ),
            json!(["basic", false, true])
        );
    });
}

/// What the console prints of a response has its URL without the query, and
/// shows that it had one, a clone's and a subclass's own among them, and so
/// has what a program that calls the printing is handed. A request's prints the
/// same, and `url` is whole.
#[test]
fn the_console_prints_no_query_of_a_response_s_url() {
    on_fetches("printed", |runtime, _| {
        let got = returned(
            runtime,
            "const hook = Symbol.for('Deno.privateCustomInspect');
const handed = (value) => {
	let url;
	value[hook]((printed) => { url = printed.url; return ''; }, {});
	return url;
};
const at = (url) => answer({ url });
const urls = ['https://a.test/p?q=s3cret', 'https://a.test/p?q=s3cret?r#s3cret', 'https://a.test/?s3cret',
	'https://a.test/p?', 'https://a.test/p', 'https://a.test/p#s3cret'];
class Mine extends Response { get url() { return 'https://b.test/?s3cret'; } }
class Odd extends Response { get url() { return null; } }
const whole = at(urls[0]);
return {
	urls: urls.map((url) => handed(at(url))),
	clone: handed(whole.clone()),
	mine: handed(new Mine()),
	odd: handed(new Odd()),
	own: handed(new Response('a')),
	prototype: Response.prototype[hook](() => 'printed', {}),
	whole: whole.url,
	request: handed(new Request(urls[0])),
};",
        );
        let hidden = "https://a.test/p?<redacted>";
        assert_eq!(
            got,
            json!({
                "urls": [hidden, hidden, "https://a.test/?<redacted>", "https://a.test/p?",
                    "https://a.test/p", "https://a.test/p"],
                "clone": hidden,
                "mine": "https://b.test/?<redacted>",
                "odd": null,
                "own": "",
                "prototype": "printed",
                "whole": "https://a.test/p?q=s3cret",
                "request": hidden,
            })
        );
    });
}

/// A status that has no body gives none, whatever the server sent, and its
/// source is dropped there and then; any other keeps its body.
#[test]
fn a_status_with_no_body_drops_what_was_sent() {
    on_fetches("no_body", |runtime, _| {
        for (at, status) in [101, 103, 204, 205, 304].into_iter().enumerate() {
            let got = returned(
                runtime,
                &format!(
                    "const r = answer({{ status: {status}, body: '+ab' }}); return [r.status, r.body];"
                ),
            );
            assert_eq!(got, json!([status, null]));
            assert_eq!(counts(), (0, at + 1), "{status}");
        }
        let got = returned(
            runtime,
            "return [200, 206, 302, 404, 500].map((status) => answer({ status, body: '+ab' }).body !== null);",
        );
        assert_eq!(got, json!([true, true, true, true, true]));
        assert_eq!(counts(), (0, 5));
    });
}

/// A load of the script that fails leaves the response unmade, its source
/// dropped, and the next one is made.
#[test]
fn a_load_that_fails_is_tried_again() {
    on_fetches("load", |runtime, event_loop| {
        let had = swap_scripts(runtime, NO_SCRIPTS);
        assert_eq!(
            returned(
                runtime,
                "try { of('+ab'); } catch (error) { return shown(error); }"
            ),
            json!("Error: the binary holds no script ext:gro/fetch_classes.js")
        );
        swap_scripts(runtime, had);
        assert_eq!((bodies(runtime), counts()), (0, (0, 1)));
        let got = recorded(runtime, event_loop, "note('r', of('+ab').text());");
        assert_eq!(got, json!({"r": "ab"}));
    });
}

/// No response of a program's own says it was fetched, by whatever it's made
/// of, given, or put over, and no getter answers for another receiver.
#[test]
fn a_program_s_response_never_says_it_was_fetched() {
    on_fetches("forged", |runtime, _| {
        let got = returned(
            runtime,
            "const r = answer({ body: '+ab', redirected: true });
const init = { type: 'basic', url: 'https://a.test/x', redirected: true, status: 200 };
class Mine extends Response {
	constructor(...args) { super(...args); }
}
const made = {
	init: new Response('x', init),
	of_it: new Response(r.body, r),
	json: Response.json({}, init),
	error: Response.error(),
	redirect: Response.redirect('https://a.test/x'),
	mine: new Mine('x', init),
	constructed: Reflect.construct(Response, ['x', init], r.constructor),
	clone: new Response('x', init).clone(),
	under_it: Object.setPrototypeOf(new Response('x', init), r),
};
const seen = {};
for (const [name, each] of Object.entries(made)) seen[name] = [each.type, each.url, each.redirected];
const get = (name, receiver) => {
	try { return Reflect.get(Response.prototype, name, receiver); } catch (error) { return error.name; }
};
for (const receiver of [Object.create(r), new Proxy(r, {}), {}]) {
	for (const name of ['type', 'url', 'redirected', 'body']) (seen.others ??= []).push(get(name, receiver));
}
seen.keys = Reflect.ownKeys(r);
return seen;",
        );
        let own = json!(["default", "", false]);
        let others = vec!["TypeError"; 12];
        assert_eq!(
            got,
            json!({
                "init": own, "of_it": own, "json": own, "redirect": own, "mine": own,
                "constructed": own, "clone": own, "under_it": own,
                "error": ["error", "", false],
                "others": others,
                "keys": [],
            })
        );
    });
}

/// Walks everything reachable from the globals by an own key, a symbol, an
/// accessor's functions, a prototype, or a place in a collection, and returns
/// the path to each thing it met that's the host's: a body's handle, one of
/// the functions the script is handed, which have no name, or a function named
/// as the way to one is. And whether it walked far enough to mean anything.
const CRAWL: &str = r"
globalThis.crawl = () => {
	const seen = new Set();
	const met = [];
	const next = [[globalThis, 'globalThis']];
	const ways = /^(load|make_fetched|open_fetched|read_next|read_rest|cancel_native|open_fetch|ask|heed|pull_upload|stop_upload|release_upload|end_fetch|give_chunk|fail_upload)$/;
	while (next.length > 0) {
		const [value, path] = next.pop();
		if ((typeof value !== 'object' && typeof value !== 'function') || value === null) continue;
		if (seen.has(value)) continue;
		seen.add(value);
		if (is_handle(value)) met.push(`a handle at ${path}`);
		// what the collections of the scripts' own hold, which inherit nothing
		const held = (item, key) => next.push([item, `${path}.item`], [key, `${path}.key`]);
		for (const reads of [
			() => Set.prototype.forEach.call(value, held),
			() => Map.prototype.forEach.call(value, held),
			() => held(WeakRef.prototype.deref.call(value)),
		]) {
			try { reads(); } catch { /* it isn't one */ }
		}
		if (typeof value === 'function' && value !== Function.prototype) {
			const is_native = Function.prototype.toString.call(value).endsWith('{ [native code] }');
			if ((is_native && value.name === '') || ways.test(value.name)) {
				met.push(`a function ${value.name} at ${path}`);
			}
		}
		next.push([Object.getPrototypeOf(value), `${path}.__proto__`]);
		for (const key of Reflect.ownKeys(value)) {
			const own = Object.getOwnPropertyDescriptor(value, key);
			const at = `${path}.${String(key)}`;
			if (own !== undefined) next.push([own.value, at], [own.get, `get ${at}`], [own.set, `set ${at}`]);
		}
	}
	return [met, seen.size > 1000];
};
";

/// Nothing reachable from the realm's globals, from a fetched response, or
/// from its stream, reader, or clone, by the slots `deno_web` keeps under
/// symbols too, is a handle, a function that reads one, or the way to make a
/// response: not before the first, after it, or while one is read.
#[test]
fn no_program_reaches_the_door_or_a_handle() {
    on_fetches("crawl", |runtime, event_loop| {
        run(runtime, CRAWL);
        // V8's own, met either way
        let nothing = json!([
            [
                "a function load at globalThis.Atomics.load",
                "a function  at globalThis.__proto__.constructor",
            ],
            true,
        ]);
        assert_eq!(returned(runtime, "return crawl();"), nothing);
        run(
            runtime,
            "globalThis.controller = new AbortController();
globalThis.held = [of('+ab', controller.signal), of('+ab', controller.signal), of('+ab'), of('never'), of('~ab'), of('+ab')];
held.push(held[1].body, held[2].clone(), held[2].body, held[3].body.getReader());
held.push(held[3].body, held[9].read(), held[4].text());
held.push(held[5].body.getReader({ mode: 'byob' }));
held.push(held[5].body, held[13].read(new Uint8Array(4)), held[9].closed, held[13].closed);",
        );
        assert_eq!(returned(runtime, "return crawl();"), nothing);
        event_loop.block_on(tokio::task::yield_now());
        assert_eq!(returned(runtime, "return crawl();"), nothing);
        run(runtime, "void held[9].cancel(); controller.abort('why');");
        assert!(drain(runtime, event_loop), "the event loop hung");
        assert_eq!(returned(runtime, "return crawl();"), nothing);
    });
}

/// The members a program can replace, each by one that looks for a handle in
/// what it's handed and counts any it finds, and a `then` and a `constructor`
/// for every object that count each look at one: `watch(names)` puts setters
/// for `names` on `Object.prototype` beside them.
const WATCH: &str = r"
globalThis.met = 0;
globalThis.looks = 0;
globalThis.kept = [];
globalThis.watch = (names) => {
	const { apply, ownKeys, getOwnPropertyDescriptor, defineProperty } = Reflect;
	const { isArray } = Array;
	const look = (value) => {
		if (is_handle(value)) met++;
		if (isArray(value)) for (let i = 0; i < value.length; i++) if (is_handle(value[i])) met++;
	};
	const put = (owner, key, own) =>
		defineProperty(owner, key, { __proto__: null, configurable: true, ...own });
	const replace = (original) => typeof original !== 'function' ? original : function (...args) {
		look(this);
		for (let i = 0; i < args.length; i++) look(args[i]);
		return apply(original, this, args);
	};
	const typed = Object.getPrototypeOf(Uint8Array.prototype);
	for (const owner of [
		Array.prototype, Map.prototype, Set.prototype, WeakMap.prototype, WeakSet.prototype,
		Function.prototype, String.prototype, typed, ArrayBuffer.prototype, Promise.prototype,
		Object, Reflect, Promise, ArrayBuffer, Object.getPrototypeOf([].values()),
	]) {
		for (const key of ownKeys(owner)) {
			const own = getOwnPropertyDescriptor(owner, key);
			if (!own.configurable || key === 'constructor' || key === 'prototype') continue;
			if (own.get !== undefined) put(owner, key, { get: replace(own.get), set: own.set });
			else put(owner, key, { value: replace(own.value), writable: true });
		}
	}
	put(Promise.prototype, 'constructor', { get() { looks++; return Promise; } });
	put(Object.prototype, 'then', {
		get() {
			if (Object.hasOwn(this, 'done')) looks++;
			look(this);
			return undefined;
		},
		set(value) { put(this, 'then', { value, writable: true, enumerable: true }); },
	});
	for (const name of names) {
		put(Object.prototype, name, {
			get: () => undefined,
			set(value) {
				look(value);
				look(this);
				kept[kept.length] = name;
				put(this, name, { value, writable: true, enumerable: true });
			},
		});
	}
};
";

/// The names what's fetched and its reads are kept under.
const KEPT: &str = "['kind', 'source', 'stream', 'used', 'shared', 'url', 'redirected', 'done', \
                    'value', 'get', 'set', 'read_next', 'handle', 'body']";

/// A response made and read whole after a program has replaced what it can,
/// before the script loads or after, is what it was, and none of the
/// program's code is handed a handle, asked for a read's `then`, or for the
/// `constructor` of a promise of the host's.
#[test]
fn a_patched_realm_changes_no_whole_read_and_sees_no_handle() {
    for is_loaded in [false, true] {
        on_fetches(
            &format!("patched_{is_loaded}"),
            move |runtime, event_loop| {
                run(runtime, WATCH);
                if is_loaded {
                    run(runtime, "of('+ab').clone();");
                }
                run(runtime, "void new Blob([]);");
                run(
                runtime,
                &format!(
                    "const init = JSON.stringify({{ status: 200, reason: 'OK', headers: [['a', '1']],
	body: '+ab ~cd', url: 'https://a.test/x', redirected: true }});
const failing = init.replace('~cd', '!cut');
const controller = new AbortController();
const then = Promise.prototype.then;
const settle = (label, promise) => Reflect.apply(then, promise, [
	(value) => {{ results[label] = typeof value === 'string' ? value : value.byteLength; }},
	(error) => {{ results[label] = String(error); }},
]);
watch({KEPT});
const made = [fetched(init), fetched(init), fetched(init), fetched(failing),
	fetched(init, controller.signal), fetched(init, controller.signal)];
const before = looks;
const reads = [made[0].text(), made[1].bytes(), made[2].arrayBuffer(), made[3].text(), made[4].text()];
globalThis.during = looks - before;
globalThis.seen_of = [made[0].type, made[0].url, made[0].redirected, made[0].headers.get('a')];
settle('text', reads[0]);
settle('bytes', reads[1]);
settle('array_buffer', reads[2]);
settle('failed', reads[3]);
settle('aborted', reads[4]);
controller.abort('why');
settle('aborted_unread', made[5].text());"
                ),
            );
                assert!(drain(runtime, event_loop), "the event loop hung");
                let got = returned(
                runtime,
                "for (const name of Reflect.ownKeys(Object.prototype)) {
	if (Reflect.getOwnPropertyDescriptor(Object.prototype, name).set !== undefined && name !== '__proto__') {
		delete Object.prototype[name];
	}
}
return { results, met, during, kept, seen_of };",
            );
                assert_eq!(
                    got,
                    json!({
                        "results": {"text": "abcd", "bytes": 4, "array_buffer": 4, "failed": "TypeError: cut",
                        "aborted": "why", "aborted_unread": "why"},
                        "met": 0,
                        "during": 0,
                        "kept": [],
                        "seen_of": ["basic", "https://a.test/x", true, "1"],
                    }),
                    "{is_loaded}"
                );
            },
        );
    }
}

/// The classes come out as `WebIDL` has them, each getter among them, when a
/// program put a function at `Object.prototype.value` before their script
/// loads.
#[test]
fn a_value_every_object_inherits_leaves_the_classes_their_getters() {
    on_fetches("inherited_value", |runtime, _| {
        assert_eq!(
            returned(
                runtime,
                "let reads = 0;
Object.defineProperty(Object.prototype, 'value', { __proto__: null, configurable: true,
	get() { reads++; return () => 'taken'; } });
const { url, headers, method } = new Request('https://a.test/x', { __proto__: null });
const during = reads;
delete Object.prototype.value;
const kinds = {};
for (const [Class, name] of [[Request, 'url'], [Response, 'ok'], [Request, 'clone'], [Response, 'json']]) {
	const own = Object.getOwnPropertyDescriptor(Class.prototype, name);
	kinds[`${Class.name}.${name}`] = [typeof own.get, typeof own.value, own.enumerable];
}
return { url, method, tag: String(headers), during, kinds,
	statics: Object.keys(Response), constructor: Object.keys(Request.prototype).includes('constructor') };"
            ),
            json!({
                "url": "https://a.test/x",
                "method": "GET",
                "tag": "[object Headers]",
                "during": 0,
                "kinds": {
                    "Request.url": ["function", "undefined", true],
                    "Response.ok": ["function", "undefined", true],
                    "Request.clone": ["undefined", "function", true],
                    "Response.json": ["undefined", "function", true],
                },
                "statics": ["error", "json", "redirect"],
                "constructor": false,
            })
        );
    });
}

/// A `then` a program puts on `Object.prototype` swaps no chunk of a fetched
/// body, streamed, cloned, or read whole, and is asked for by none of the
/// host's own records.
#[test]
fn a_then_of_a_program_s_swaps_no_chunk() {
    on_fetches("then", |runtime, event_loop| {
        run(
            runtime,
            "globalThis.swaps = 0;
Object.defineProperty(Object.prototype, 'then', {
	configurable: true,
	get() {
		if (Object.getPrototypeOf(this) !== null || !Object.hasOwn(this, 'done')) return undefined;
		swaps++;
		return (resolve) => resolve({ done: true });
	},
});",
        );
        let got = recorded(
            runtime,
            event_loop,
            "for (const name of ['text', 'bytes', 'text_after_body', 'blob', 'clone', 'cloned',
	'rewrapped', 'request_of_a_request', 'pipe_to']) note(name, readers[name](of('+ab ~cd')));",
        );
        for (name, read) in got.as_object().unwrap() {
            assert_eq!(read, "abcd", "{name}");
        }
        assert_eq!(returned(runtime, "return swaps;"), json!(0));
    });
}

/// What a response made on a runtime started as `start` says answers, and how
/// its body reads.
pub(super) fn fetched_reads(start: Start) -> Value {
    on_fetches_from(start, "probe", |runtime, event_loop| {
        recorded(
            runtime,
            event_loop,
            "const r = of('+ab ~cd');
results.type = [r.type, r.url];
note('clone', r.clone().text());
note('text', of('+ab ~cd').text());",
        )
    })
}

/// A run started from the snapshot makes a fetched response as one from
/// source does.
#[test]
fn a_response_is_made_from_either_start() {
    for start in STARTS {
        assert_eq!(
            probed("fetched_reads", start),
            json!({"type": ["basic", "https://a.test/x"], "clone": "abcd", "text": "abcd"}),
            "{start:?}"
        );
    }
}
