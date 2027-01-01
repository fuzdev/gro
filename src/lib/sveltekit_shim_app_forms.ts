// shim for $app/forms
// @see https://github.com/sveltejs/kit/issues/1485
// @see https://svelte.dev/docs/kit/$app-forms

import type {
	applyAction as base_applyAction,
	deserialize as base_deserialize,
	enhance as base_enhance
} from '$app/forms';
import { noop, noop_async } from '@fuzdev/fuz_util/function.ts';

export const applyAction: typeof base_applyAction = noop_async;
export const deserialize: typeof base_deserialize = () => ({}) as any;
// an attachment as `{@attach enhance()}`, and an action result as `use:enhance`, called with the form
export const enhance = ((form_or_submit?: unknown) =>
	typeof form_or_submit === 'object' ? { destroy: noop } : noop) as typeof base_enhance;
