/**
 * The handles behind `net.ts` and `spawn.ts`: the network, for the one, and for the other the
 * loopback a child listens on, each a `Net` over this Node's own `fetch`.
 *
 * @module
 */

import * as node_buffer from 'node:buffer';

import { dispose_abort_listener, listen_for_abort } from './abort_listener.ts';
import { create_record, freeze_methods, read_own } from './records.ts';
import type { Net, NetNarrowOptions } from '../net.ts';
import { NetError } from '../net_error.ts';

const { URL: URLClass } = globalThis;
const { any: abort_signal_any } = AbortSignal;
const { Buffer: NodeBuffer } = node_buffer;
const { versions } = globalThis.process;
const { isArray } = Array;
const { defineProperty, freeze, setPrototypeOf } = Object;

interface FetchGlobals {
	fetch: typeof globalThis.fetch;
	Request: typeof globalThis.Request;
	Headers: typeof globalThis.Headers;
}

let fetch_globals: FetchGlobals | null = null;

/**
 * The global `fetch` and its classes, held from the first call and all taken at once, since a `fetch`
 * takes only its own `Request`, and a library can replace all three. Node loads its `fetch` when a
 * class is first read, which is slow, so loading `spawn.ts` reads none.
 */
export const take_fetch_globals = (): FetchGlobals =>
	(fetch_globals ??= freeze(
		create_record({
			fetch: globalThis.fetch,
			Request: globalThis.Request,
			Headers: globalThis.Headers
		})
	));

/** The key only this module holds, so a handle's `constructor` can't make another handle. */
const HANDLE_KEY = Symbol('net handle');

const check_handle_key = (key: symbol): void => {
	if (key !== HANDLE_KEY) throw new TypeError('net handles come from `net`, not a constructor');
};

/**
 * Hostnames allowing any port, and `hostname:port` entries allowing one, either after a `*.` for
 * every name under it, and `*` allowing every host. Null on the root handle, which allows every host.
 */
type Allowed = Readonly<Record<string, true | undefined>>;

/** What a handle reaches. */
interface NetHosts {
	readonly allowed: Allowed | null;
	/** Whether it's a child's `net`, of the loopback its program listens on. */
	readonly is_loopback: boolean;
}

/** The hostnames that are loopback on every machine. */
const LOOPBACK: Allowed = freeze(
	create_record<Record<string, true>>({ localhost: true, '127.0.0.1': true, '[::1]': true })
);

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

/**
 * Whether `allowed` holds `hostname` on `port`, or on every port for an empty one. `hostname` can be
 * a `*.` and a name, held where every name under that is, or `*`, held only by a `*`. An address is
 * held only as itself, since `parse_host` refuses a `*.` before one. It goes through the entries and
 * never the hostname's dots, since a server chooses a redirect's hostname, and `URL` limits neither
 * its length nor its dots.
 */
const allows = (allowed: Allowed, hostname: string, port: string): boolean => {
	const has = (name: string): boolean =>
		allowed[name] === true || (port !== '' && allowed[`${name}:${port}`] === true);
	if (allowed['*'] === true || has(hostname)) return true;
	for (const key in allowed) {
		if (!key.startsWith('*.')) continue;
		const colon = key.indexOf(':');
		if (colon !== -1 && key.slice(colon + 1) !== port) continue;
		const suffix = colon === -1 ? key.slice(1) : key.slice(1, colon);
		// longer, so a name has something before the dot
		if (hostname.length > suffix.length && hostname.endsWith(suffix)) return true;
	}
	return false;
};

/** The value isn't in the message, since what isn't a host can be a URL, credentials and all. */
const refuse_host = (): never => {
	throw new TypeError('a host is `hostname` or `hostname:port`');
};

/**
 * A hostname, as it's compared: one trailing dot dropped, the name `example.com.` and
 * `example.com` both spell, so a grant can't be missed or dodged by a dot. A name that ends in two is
 * another, and keeps both.
 */
const to_hostname = (url: URL): string => {
	const { hostname } = url;
	return hostname.endsWith('.') && !hostname.endsWith('..') ? hostname.slice(0, -1) : hostname;
};

/** An IPv4 address as `URL` spells one. No name it gives is spelled so. */
const IPV4_MATCHER = /^\d+\.\d+\.\d+\.\d+$/;

/**
 * The normalized hostname, after its `*.` when it has one, and port of a host given to `narrow`.
 * `URL` is the parser, so a grant spells a name as a request's URL does (case, IDNA, IP forms);
 * it's refused first for anything `URL` would silently drop or read as more than a host.
 * Only a literal `*` alone is every host, and only a literal `*.` before a name is every name under
 * it. Any other `*` is looked for in the parsed hostname, which shows one spelled `%2a`. By then the
 * value is known to be only a host and port, so that message can repeat it.
 */
const parse_host = (value: unknown): { hostname: string; port: string } => {
	if (typeof value !== 'string') throw new TypeError('a host must be a string');
	if (value === '*') return { hostname: '*', port: '' };
	if (!value.isWellFormed() || /[\p{Cc}\s/\\?#@]/u.test(value) || value.endsWith(':')) {
		refuse_host();
	}
	const is_under = /^\*\.[^.:]/.test(value);
	const host = is_under ? value.slice(2) : value;
	let http_url: URL;
	let https_url: URL;
	try {
		http_url = new URLClass(`http://${host}`);
		https_url = new URLClass(`https://${host}`);
	} catch {
		return refuse_host();
	}
	const hostname = to_hostname(http_url);
	if (hostname === '') refuse_host();
	// an address has nothing under it
	if (is_under && (hostname.startsWith('[') || IPV4_MATCHER.test(hostname))) refuse_host();
	if (hostname.includes('*') || (is_under && hostname.startsWith('.'))) {
		throw new TypeError(
			`a '*' in a host stands alone, for every host at a public address, or is the whole first part of a name, like '*.example.com': ${value}`
		);
	}
	// `URL` drops a scheme's default port, so `:80` shows only under `https` and `:443` only under `http`
	const port = http_url.port || https_url.port;
	return { hostname: is_under ? `*.${hostname}` : hostname, port };
};

/**
 * Checks that `url` is http(s) and its host is allowed. One a redirect named says so in the
 * refusal's `cause`, since the caller never wrote it.
 * @throws `NetError` - `not_granted`
 */
const check_url = (hosts: NetHosts, url: URL, from_redirect: boolean): void => {
	const { allowed, is_loopback } = hosts;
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
	if (!allows(allowed, hostname, effective_port)) {
		const host = `${hostname}:${effective_port}`;
		const why =
			is_loopback && LOOPBACK[hostname] !== true
				? "isn't on the loopback the program listens on"
				: "isn't in this net's hosts";
		throw new NetError('not_granted', host, {
			cause: new Error(
				from_redirect ? `a redirect leads to ${host}, which ${why}` : `${host} ${why}`
			)
		});
	}
};

/**
 * Refuses an `https:` URL to a child's `net`, once its host is checked, as the runtime does. An
 * abort comes first.
 */
const check_scheme = ({ is_loopback }: NetHosts, url: URL, signal: AbortSignal): void => {
	if (!is_loopback || url.protocol !== 'https:') return;
	signal.throwIfAborted();
	throw new TypeError('fetch failed', { cause: new Error("a program's own net is http only") });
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
	return input instanceof take_fetch_globals().Request ? input.signal : null;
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
): Promise<Response> => {
	const { fetch: native_fetch } = take_fetch_globals();
	return native_fetch(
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
};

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
	hosts: NetHosts,
	first: Request,
	first_url: URL,
	body_is_stream: boolean,
	signal: AbortSignal
): Promise<Response> => {
	const { Request: RequestClass, Headers: HeadersClass } = take_fetch_globals();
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
			check_scheme(hosts, url, signal);
			const response = await send_request(send, 'manual', signal);
			const next = to_redirect_url(response, url);
			if (next === null) return hops === 0 ? response : mark_redirected(response);
			await response.body?.cancel().catch(ignore_error);
			check_url(hosts, next, true);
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
		return new (take_fetch_globals().Request)(input, init);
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
	hosts: NetHosts,
	input: string | URL | Request,
	init?: RequestInit
): Promise<Response> => {
	const request = to_request(input, init);
	const url = new URLClass(request.url);
	check_url(hosts, url, false);
	const caller_signal = to_caller_signal(input, init);
	const signal = abort_signal_any(caller_signal === null ? [] : [caller_signal]);
	if (request.redirect === 'follow') {
		return follow_redirects(hosts, request, url, is_stream_body(init?.body), signal);
	}
	check_scheme(hosts, url, signal);
	return send_request(request, request.redirect, signal);
};

class NodeNet implements Net {
	readonly fetch: Net['fetch'];
	readonly #hosts: NetHosts;

	constructor(key: symbol, hosts: NetHosts) {
		check_handle_key(key);
		this.#hosts = hosts;
		this.fetch = freeze((input: string | URL | Request, init?: RequestInit) =>
			net_fetch(hosts, input, init)
		);
	}

	narrow(options: NetNarrowOptions): Net {
		const { allowed: parent, is_loopback } = this.#hosts;
		const hosts = read_own(options, 'hosts');
		if (!isArray(hosts)) throw new TypeError('net.narrow takes `{hosts: [...]}`');
		const allowed = create_record<Record<string, true>>({});
		const length = hosts.length;
		for (let i = 0; i < length; i++) {
			const { hostname, port } = parse_host(hosts[i]);
			const key = port === '' ? hostname : `${hostname}:${port}`;
			if (parent !== null && !allows(parent, hostname, port)) {
				throw new NetError('not_granted', key, {
					cause: new Error(`${key} isn't in this net's hosts, and narrow only shrinks`)
				});
			}
			allowed[key] = true;
		}
		return make_net(freeze(allowed), is_loopback);
	}
}

// frozen, null-prototype, so a polluted `Object.prototype.then` can't make `await` adopt a forged value
setPrototypeOf(NodeNet.prototype, null);
freeze_methods(NodeNet.prototype);
freeze(NodeNet);

const make_net = (allowed: Allowed | null, is_loopback: boolean): Net =>
	freeze(new NodeNet(HANDLE_KEY, freeze(create_record({ allowed, is_loopback }))));

/**
 * A handle on every host, the `net` module's root.
 */
export const create_net = (): Net => make_net(null, false);

/**
 * A handle on the loopback a child listens on, its `net`.
 */
export const create_child_net = (): Net => make_net(LOOPBACK, true);
