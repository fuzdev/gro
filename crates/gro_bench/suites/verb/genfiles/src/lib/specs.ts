import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';
import { render } from 'svelte/server';

/** A spec of an action: its method, kind, and input and output schemas. */
export interface Spec {
	method: string;
	kind: 'request_response' | 'remote_notification' | 'local_call';
	input: s.Schema<unknown>;
	output: s.Schema<unknown>;
}

const Id = meta(s.string, { description: 'an id' });

/** The specs the genfiles read, as an app's action specs are. */
export const all_specs: Array<Spec> = [
	{
		method: 'ping',
		kind: 'request_response',
		input: s.object({ id: Id }),
		output: s.object({ id: Id, at: s.number })
	},
	{
		method: 'session_load',
		kind: 'request_response',
		input: s.object({}),
		output: s.object({ ids: s.array(Id), name: s.optional(s.string) })
	},
	{
		method: 'item_update',
		kind: 'remote_notification',
		input: s.object({ id: Id, enabled: s.boolean }),
		output: s.object({})
	},
	{
		method: 'toggle_main_menu',
		kind: 'local_call',
		input: s.object({ show: s.optional(s.boolean) }),
		output: s.object({ show: s.boolean })
	}
];

/** Whether the server renderer loaded, so its import is a value, never elided. */
export const renders = typeof render === 'function';
