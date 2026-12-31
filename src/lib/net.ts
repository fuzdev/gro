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

import { create_net, take_fetch_globals } from './internal/net_handles.ts';

// at load, so what a library replaces later isn't used here
take_fetch_globals();

export interface NetNarrowOptions {
	/**
	 * The hosts the new handle reaches, each `hostname` (any port) or `hostname:port`, normalized as
	 * `URL` does (case, IDNA, IP forms) with one trailing dot dropped. `*.example.com` is every name
	 * under `example.com`, at any depth, and not `example.com` itself. `*` is every host, and here that's
	 * local addresses too, since only the hostname is checked, where gro's own `net` holds it to public
	 * ones. An empty list reaches nothing.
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
	 * a narrower one holds `hostname:port` beneath a `hostname` it's allowed, a name or a longer
	 * `*.` beneath a `*.` it's allowed, and anything beneath `*`, never the reverse.
	 * @throws `TypeError` - for a value that isn't a host in one of these forms, such as one with a
	 * scheme, a path, or userinfo, or with a `*` anywhere else (spelled `%2a` too)
	 * @throws `NetError` - `not_granted`, a host this handle doesn't allow, a `*.` with any name it
	 * doesn't, or `*` where it isn't allowed every host
	 */
	narrow(options: NetNarrowOptions): Net;
}

/**
 * The net host module's root handle. Import it where authority enters (a task, a script,
 * an entry module) and hand a narrower `net.narrow({hosts})` down.
 */
export const net: Net = create_net();
