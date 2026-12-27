/**
 * The net host module: the network as an import rather than a global.
 *
 * There's no bare `fetch` export: the only way to the network is through a handle. The root `net`
 * reaches every host, and `net.narrow({hosts})` makes a narrower handle to hand down.
 *
 * This is the Node implementation. Here a handle is a guardrail against mistakes, not a boundary:
 * any module can call the global `fetch` or import `node:http`, and the hostname is checked, not the
 * address it resolves to. The rest is in `src/docs/host_modules.md` §net, which has how a redirect is
 * followed, §net's invariants, and §The Node implementation's gaps, which has how that differs from
 * native `fetch`.
 *
 * @module
 */

import * as node_buffer from 'node:buffer';

import { dispose_abort_listener, listen_for_abort } from './internal/abort_listener.ts';
import { create_record, freeze_methods, read_own } from './internal/records.ts';
import { NetError } from './net_error.ts';

const {
	fetch: native_fetch,
	Request: RequestClass,
	Headers: HeadersClass,
	URL: URLClass
} = globalThis;
const { any: abort_signal_any } = AbortSignal;
const { Buffer: NodeBuffer } = node_buffer;
const { versions } = globalThis.process;
const { isArray } = Array;
const { defineProperty, freeze, setPrototypeOf } = Object;

/** The key only this module holds, so a handle's `constructor` can't make another handle. */
const HANDLE_KEY = Symbol('net handle');

const check_handle_key = (key: symbol): void => {
	if (key !== HANDLE_KEY) throw new TypeError('net handles come from `net`, not a constructor');
};

/**
 * Hostnames allowing any port, and `hostname:port` entries allowing one.
 * Null on the root handle, which allows every host.
 */
type Allowed = Readonly<Record<string, true | undefined>>;

const MAX_REDIRECTS = 20;

/** The global key this Node's built-in `fetch` reads its dispatcher from, renamed in undici 8. */
const GLOBAL_DISPATCHER = Symbol.for(
	`undici.globalDispatcher.${Number(versions.undici!.split('.')[0]) >= 8 ? 2 : 1}`
);

/**
 * The dispatcher every send names, replacing any `dispatcher` an init or `Request` carried. It reads
 * undici's global one on each send, so a proxy from `setGlobalDispatcher` keeps working.
 */
const HOST_DISPATCHER = freeze(
	create_record({
		dispatch: (options: unknown, handler: unknown): boolean => {
			const dispatcher = (globalThis as any)[GLOBAL_DISPATCHER];
			if (typeof dispatcher?.dispatch !== 'function') {
				throw new TypeError(
					`undici's global dispatcher is missing at ${String(GLOBAL_DISPATCHER)}`
				);
			}
			return dispatcher.dispatch(options, handler);
		}
	})
);

/** Removed from a request that changes origin. */
const CROSS_ORIGIN_HEADERS = ['authorization', 'cookie', 'proxy-authorization'];

/** Removed from a request that loses its body. */
const BODY_HEADERS = ['content-encoding', 'content-language', 'content-location', 'content-type'];

export interface NetNarrowOptions {
	/**
	 * The hosts the new handle reaches, each `hostname` (any port) or `hostname:port`, normalized as
	 * `URL` does (case, IDNA, IP forms) with one trailing dot dropped. An empty list reaches nothing.
	 */
	hosts: ReadonlyArray<string>;
}

/** The network, reached through a handle bound to its hosts. */
export interface Net {
	/**
	 * `fetch`, bound to this handle's hosts: an own frozen closure, so it destructures and
	 * hands down as a bare function, and it's assignable to `typeof globalThis.fetch`.
	 * Redirects are followed by this handle, each `Location` checked before anything
	 * is sent to it. A caller's `redirect: 'manual'` or `'error'` passes through unchanged,
	 * so a `manual` caller sees the response and decides.
	 *
	 * When redirects are followed, a `Request` with a stream body is buffered whole, even if no
	 * redirect comes. To stream a large upload, give the stream as `init.body`, which any redirect but a 303
	 * rejects.
	 * @throws `NetError` - `not_granted`, a host outside this handle's set, or a scheme
	 * other than `http:` and `https:`, on the first request or a redirect
	 * @throws `TypeError` - anything `Request` refuses, a network failure, a `Location` that's invalid
	 * or holds credentials, more than 20 redirects, or a redirect that can't replay a stream body.
	 * For a request's URL that's invalid or holds credentials, or an invalid `referrer`, the message
	 * leaves the URL out, where native `fetch` prints it whole
	 */
	readonly fetch: (input: string | URL | Request, init?: RequestInit) => Promise<Response>;
	/**
	 * A handle limited to `hosts`, as `env.narrow` limits names. It can only shrink:
	 * a narrower one holds `hostname:port` beneath a `hostname` it's allowed, never the reverse.
	 * @throws `TypeError` - for a value that isn't a host in one of its two forms, such as one with a
	 * `*` (spelled `%2a` too), a scheme, a path, or userinfo
	 * @throws `NetError` - `not_granted`, a host this handle doesn't allow
	 */
	narrow(options: NetNarrowOptions): Net;
}

/** The value isn't in the message, since what isn't a host can be a URL, credentials and all. */
const refuse_host = (): never => {
	throw new TypeError('a host is `hostname` or `hostname:port`');
};

/**
 * A hostname, as it's compared: one trailing dot dropped, the name `example.com.` and
 * `example.com` both spell, so a grant can't be missed or dodged by a dot.
 */
const to_hostname = (url: URL): string => {
	const { hostname } = url;
	return hostname.endsWith('.') ? hostname.slice(0, -1) : hostname;
};

/**
 * The normalized hostname and table key for a host given to `narrow`.
 * `URL` is the parser, so a grant spells a name as a request's URL does (case, IDNA, IP forms);
 * it's refused first for anything `URL` would silently drop or read as more than a host.
 * A `*` is looked for in the parsed hostname, which shows one spelled `%2a`. By then the value is
 * known to be only a host and port, so that message can repeat it.
 */
const parse_host = (value: unknown): { hostname: string; key: string } => {
	if (typeof value !== 'string') throw new TypeError('a host must be a string');
	if (!value.isWellFormed() || /[\p{Cc}\s/\\?#@]/u.test(value) || value.endsWith(':')) {
		refuse_host();
	}
	let http_url: URL;
	let https_url: URL;
	try {
		http_url = new URLClass(`http://${value}`);
		https_url = new URLClass(`https://${value}`);
	} catch {
		return refuse_host();
	}
	const hostname = to_hostname(http_url);
	if (hostname === '') refuse_host();
	if (hostname.includes('*')) throw new TypeError(`a host is exact, never a glob: ${value}`);
	// `URL` drops a scheme's default port, so `:80` shows only under `https` and `:443` only under `http`
	const port = http_url.port || https_url.port;
	return { hostname, key: port === '' ? hostname : `${hostname}:${port}` };
};

/**
 * Checks that `url` is http(s) and its host is allowed. One a redirect named says so in the
 * refusal's `cause`, since the caller never wrote it.
 * @throws `NetError` - `not_granted`
 */
const check_url = (allowed: Allowed | null, url: URL, from_redirect: boolean): void => {
	const { protocol, port } = url;
	if (protocol !== 'http:' && protocol !== 'https:') {
		throw new NetError('not_granted', protocol, {
			cause: new Error(
				from_redirect
					? `a redirect leads to ${protocol}, which isn't http or https`
					: `${protocol} isn't http or https`
			)
		});
	}
	if (allowed === null) return;
	const hostname = to_hostname(url);
	const effective_port = port === '' ? (protocol === 'https:' ? '443' : '80') : port;
	const host = `${hostname}:${effective_port}`;
	if (allowed[hostname] !== true && allowed[host] !== true) {
		throw new NetError('not_granted', host, {
			cause: new Error(
				from_redirect
					? `a redirect leads to ${host}, which isn't in this net's hosts`
					: `${host} isn't in this net's hosts`
			)
		});
	}
};

/**
 * The URL a redirect response points at, resolved against the response's own URL.
 * Null for a response that isn't a redirect to follow, as native follow returns it as-is.
 * Non-ASCII in a `Location` arrives as latin1 bytes, decoded as UTF-8 as native follow does.
 * @throws `TypeError` - for a `Location` that isn't a URL
 */
const to_redirect_url = (response: Response, url: URL): URL | null => {
	const { status } = response;
	if (status !== 301 && status !== 302 && status !== 303 && status !== 307 && status !== 308) {
		return null;
	}
	let location = response.headers.get('location');
	if (location === null) return null;
	// `[^\x21-\x7e]`: any byte outside printable ASCII means the header was raw bytes
	if (/[^\x21-\x7e]/.test(location)) {
		location = NodeBuffer.from(location, 'latin1').toString('utf8');
	}
	try {
		return new URLClass(location, url);
	} catch {
		// no `cause`, which would hold the URL, token and all
		throw new TypeError('a redirect has an invalid `Location`');
	}
};

const ignore_error = (): void => {
	// nothing reads a discarded body, so its cancel has no one to report to
};

/**
 * Marks a followed response as redirected, as native follow would, on it and any clone of it.
 * `url` needs no change: the last hop's own response is at the final URL.
 */
const mark_redirected = (response: Response): Response => {
	// its own, since a library can replace the global `Response` with one that clones only its own
	const { clone } = response;
	defineProperty(response, 'redirected', { value: true });
	defineProperty(response, 'clone', {
		value: () => mark_redirected(clone.call(response))
	});
	return response;
};

/**
 * Whether a `body` given in `init` is one a redirect can't replay, a `ReadableStream`
 * or other async iterable, the shapes `Request` treats as having no source to read again.
 */
const is_stream_body = (body: BodyInit | null | undefined): boolean =>
	typeof body === 'object' &&
	body !== null &&
	typeof (body as unknown as AsyncIterable<unknown>)[Symbol.asyncIterator] === 'function';

/**
 * The signal a caller gave, which the `Request` built from `input` and `init` follows:
 * `init`'s when it names one, else the input `Request`'s, else none.
 */
const to_caller_signal = (
	input: string | URL | Request,
	init: RequestInit | undefined
): AbortSignal | null => {
	const signal = init?.signal;
	if (signal !== undefined) return signal;
	return input instanceof RequestClass ? input.signal : null;
};

/**
 * Sends `request` with its redirect mode and dispatcher set by this module. undici's init
 * dictionary reads a key the init doesn't own through `Object.prototype`, even for a null-prototype
 * init, so this names those two and the request's own fields a polluted key would replace.
 * `body: null` keeps the `Request`'s body. A non-empty init resets a `Request`'s referrer.
 */
const send_request = (
	request: Request,
	redirect: RequestRedirect,
	signal: AbortSignal
): Promise<Response> =>
	native_fetch(
		request,
		create_record({
			redirect,
			dispatcher: HOST_DISPATCHER,
			referrer: request.referrer,
			referrerPolicy: request.referrerPolicy,
			signal,
			method: request.method,
			headers: request.headers,
			body: null,
			cache: request.cache,
			integrity: request.integrity
		})
	);

/**
 * The body bytes for a redirect's replay, or rejecting with the signal's reason,
 * since a stream a server answered before reading to its end may never finish.
 */
const read_replay = (replay: Request, signal: AbortSignal): Promise<ArrayBuffer> =>
	new Promise((resolve, reject) => {
		const on_abort = (): void => {
			// eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- a signal's reason is the caller's, any value
			reject(signal.reason);
		};
		if (signal.aborted) {
			on_abort();
			return;
		}
		const listener = listen_for_abort(signal, on_abort);
		void replay
			.arrayBuffer()
			.then(resolve, reject)
			.finally(() => dispose_abort_listener(listener));
	});

/**
 * Sends `first` and follows its redirects itself, as they're the escape a host check has to close:
 * native follow would send to a `Location` before anything could check it.
 */
const follow_redirects = async (
	allowed: Allowed | null,
	first: Request,
	first_url: URL,
	body_is_stream: boolean,
	signal: AbortSignal
): Promise<Response> => {
	let has_body = first.body !== null;
	let stream_body = has_body && body_is_stream;
	// the replay branch, read only if a hop redirects and released once a response settles
	let replay = has_body && !stream_body ? first.clone() : null;
	try {
		let send = first;
		let url = first_url;
		let method = first.method;
		const headers = new HeadersClass(first.headers);
		let body: ArrayBuffer | null = null;
		for (let hops = 0; ; hops++) {
			const response = await send_request(send, 'manual', signal);
			const next = to_redirect_url(response, url);
			if (next === null) return hops === 0 ? response : mark_redirected(response);
			await response.body?.cancel().catch(ignore_error);
			check_url(allowed, next, true);
			if (hops === MAX_REDIRECTS) {
				throw new TypeError(`too many redirects, more than ${MAX_REDIRECTS}`);
			}
			if (next.username !== '' || next.password !== '') {
				// refused here, as `Request` refuses it with the URL in its message
				throw new TypeError("a redirect's `Location` holds credentials");
			}
			if (first.mode === 'same-origin' && next.origin !== first_url.origin) {
				throw new TypeError("a `same-origin` request can't redirect to another origin");
			}
			const { status } = response;
			if (stream_body && status !== 303) {
				throw new TypeError(`a stream body can't replay on a ${status} redirect`);
			}
			if (
				(status === 303 && method !== 'GET' && method !== 'HEAD') ||
				((status === 301 || status === 302) && method === 'POST')
			) {
				method = 'GET';
				has_body = false;
				stream_body = false;
				body = null;
				for (const name of BODY_HEADERS) headers.delete(name);
			}
			if (next.origin !== url.origin) {
				for (const name of CROSS_ORIGIN_HEADERS) headers.delete(name);
			}
			// bytes, not the stream, so the hop keeps `Content-Length` and `keepalive`
			if (has_body && replay !== null) {
				body = await read_replay(replay, signal);
				replay = null;
			}
			url = next;
			send = new RequestClass(
				next.href,
				create_record<RequestInit>({
					method,
					headers,
					body,
					signal,
					credentials: first.credentials,
					mode: first.mode,
					cache: first.cache,
					referrer: first.referrer,
					referrerPolicy: first.referrerPolicy,
					integrity: first.integrity,
					keepalive: first.keepalive,
					redirect: 'manual'
				})
			);
		}
	} finally {
		void replay?.body?.cancel().catch(ignore_error);
	}
};

/**
 * The `Request` for `input` and `init`. Three of its errors hold a whole URL, credentials and query
 * token included: a refused URL's two and an invalid `referrer`'s. Those are replaced, with no
 * `cause`. Any other error is rethrown as it is.
 * @throws `TypeError` - for anything `Request` refuses
 */
const to_request = (input: string | URL | Request, init: RequestInit | undefined): Request => {
	try {
		return new RequestClass(input, init);
	} catch (error) {
		// told apart by undici's text where the error has nothing else to go by, since any other way
		// would read `input` or `init` again, or guess what `Request` takes, which a library can replace
		if (error instanceof TypeError) {
			const { message } = error;
			if ((error.cause as any)?.code === 'ERR_INVALID_URL') {
				throw new TypeError(
					message.startsWith('Referrer ')
						? "a request's referrer is an invalid URL"
						: 'a request has an invalid URL'
				);
			}
			if (
				message.startsWith('Request cannot be constructed from a URL that includes credentials')
			) {
				throw new TypeError("a request's URL holds credentials");
			}
		}
		throw error;
	}
};

/**
 * Sends one request built from the input once, so a stateful `toString` can't differ between
 * the check and the send. Every send carries a signal derived from the caller's with
 * `AbortSignal.any`, which Node aborts before dispatching the caller's event, so the abort
 * reaches the send and the response's body whatever the caller's own listeners do, where Node 24's
 * undici follows the caller's signal with a plain listener that `stopImmediatePropagation` stops.
 */
const net_fetch = async (
	allowed: Allowed | null,
	input: string | URL | Request,
	init?: RequestInit
): Promise<Response> => {
	const request = to_request(input, init);
	const url = new URLClass(request.url);
	check_url(allowed, url, false);
	const caller_signal = to_caller_signal(input, init);
	const signal = abort_signal_any(caller_signal === null ? [] : [caller_signal]);
	return request.redirect === 'follow'
		? follow_redirects(allowed, request, url, is_stream_body(init?.body), signal)
		: send_request(request, request.redirect, signal);
};

class NodeNet implements Net {
	readonly fetch: Net['fetch'];
	readonly #allowed: Allowed | null;

	constructor(key: symbol, allowed: Allowed | null) {
		check_handle_key(key);
		this.#allowed = allowed;
		this.fetch = freeze((input: string | URL | Request, init?: RequestInit) =>
			net_fetch(allowed, input, init)
		);
	}

	narrow(options: NetNarrowOptions): Net {
		const parent = this.#allowed;
		const hosts = read_own(options, 'hosts');
		if (!isArray(hosts)) throw new TypeError('net.narrow takes `{hosts: [...]}`');
		const allowed = create_record<Record<string, true>>({});
		const length = hosts.length;
		for (let i = 0; i < length; i++) {
			const { hostname, key } = parse_host(hosts[i]);
			if (parent !== null && parent[key] !== true && parent[hostname] !== true) {
				throw new NetError('not_granted', key, {
					cause: new Error(`${key} isn't in this net's hosts, and narrow only shrinks`)
				});
			}
			allowed[key] = true;
		}
		return freeze(new NodeNet(HANDLE_KEY, freeze(allowed)));
	}
}

// frozen, null-prototype, so a polluted `Object.prototype.then` can't make `await` adopt a forged value
setPrototypeOf(NodeNet.prototype, null);
freeze_methods(NodeNet.prototype);
freeze(NodeNet);

/**
 * The net host module's root handle. Import it where authority enters (a task, a script,
 * an entry module) and hand a narrower `net.narrow({hosts})` down.
 */
export const net: Net = freeze(new NodeNet(HANDLE_KEY, null));
