/**
 * The children a host module started, the private part of the spawn host module that `spawn.ts`
 * calls: `ChildWatch`, one child from launch until it has ended and its pipes are done with, its
 * timers and its stop, the result it ends in, and the host's `exit` and signal hooks that kill
 * what's left, taken for the first launch and given back once no child needs them.
 *
 * Copies at load the Node functions it calls, as `spawn.ts` does, so a later patch of one can't
 * change how a child is stopped or which listeners the hooks use. The hooks are registered on
 * the first launch, never when this module loads.
 *
 * @module
 */

import * as node_os from 'node:os';
import type { ChildProcess } from 'node:child_process';

import type { SpawnResult } from '../spawn.ts';
import { SpawnError } from '../spawn_error.ts';
import { create_record, freeze_methods } from './records.ts';
import type { OutputFeed } from './spawn_capture.ts';

// copied at load rather than imported by name, as `spawn.ts` copies the functions it calls
// the signals' numbers by name, copied at load into a null-prototype record
const signal_numbers: Record<string, number> = create_record({ ...node_os.constants.signals });
const { freeze } = Object;
const { pid: host_pid } = process;
const process_on = process.on.bind(process);
const process_prepend_listener = process.prependListener.bind(process);
const process_off = process.off.bind(process);
const process_raw_listeners = process.rawListeners.bind(process);
const process_kill = process.kill.bind(process);
const set_timer = setTimeout;
const clear_timer = clearTimeout;
const set_immediate = setImmediate;

/**
 * How long a call waits for a pipe to close after the direct child exits.
 */
export const EXIT_DRAIN_MS = 2000;

/**
 * How long a stopped child gets between `SIGTERM` and `SIGKILL`.
 */
const STOP_GRACE_MS = 2000;

export const to_launch_error = (name: string, path: string, error: unknown): SpawnError =>
	new SpawnError('launch_failed', name, {
		cause: new Error(`${name} at ${path} didn't start`, { cause: error })
	});

const to_result = (
	code: number | null,
	signal: string | null,
	stop: StopReason | null
): SpawnResult => {
	// Node names a child's end only by a key of this table, which it builds from the same
	// platform list, and a real-time signal by none, so it's an exit with code 0
	const signal_number = signal === null ? null : signal_numbers[signal]!;
	if (stop !== null) {
		return freeze(create_record<SpawnResult>({ kind: stop, code, signal, signal_number }));
	}
	return freeze(
		signal === null
			? // `exit` always has a code or a signal for a process that started
				create_record<SpawnResult>({ kind: 'exited', code: code! })
			: create_record<SpawnResult>({ kind: 'signaled', signal, signal_number: signal_number! })
	);
};

type StopReason = 'timed_out' | 'aborted';

const ignore_error = (): void => {
	// a stream error has nothing to report past the child's own result
};

/**
 * Sends `signal` to the group `pid` leads, `false` when no such group is left.
 * Only ever reached with the pid of a child this module started as a group leader.
 */
const signal_group = (pid: number, signal: NodeJS.Signals | 0): boolean => {
	try {
		process_kill(-pid, signal);
		return true;
	} catch {
		return false;
	}
};

/**
 * One child, from launch until it has ended and its pipes are done with.
 */
export class ChildWatch {
	readonly name: string;
	readonly pin: string;
	readonly child: ChildProcess;
	readonly group: boolean;
	readonly feeds: Array<OutputFeed> = [];
	readonly started: Promise<void>;
	readonly closed: Promise<SpawnResult>;
	#resolve_closed!: (result: SpawnResult) => void;
	#exited = false;
	#settled = false;
	#stop: StopReason | null = null;
	#code: number | null = null;
	#signal: string | null = null;
	#timeout_timer: ReturnType<typeof set_timer> | null = null;
	#grace_timer: ReturnType<typeof set_timer> | null = null;
	#drain_timer: ReturnType<typeof set_timer> | null = null;
	#abort_listener: Disposable | null = null;
	#drain_cut = false;

	constructor(name: string, pin: string, child: ChildProcess, group: boolean) {
		this.name = name;
		this.pin = pin;
		this.child = child;
		this.group = group;
		this.closed = new Promise((resolve) => {
			this.#resolve_closed = resolve;
		});
		// the only rejection of a launch that fails, seen through `started` by every caller
		this.started = new Promise((resolve, reject) => {
			child.on('spawn', resolve);
			// also fires for a failed `kill` of a running child, which isn't a launch failure
			child.on('error', (error) => {
				if (child.pid === undefined) reject(to_launch_error(name, pin, error));
			});
		});
		this.started.catch(ignore_error);
		child.stdin?.on('error', ignore_error);
		child.stdout?.on('error', ignore_error);
		child.stderr?.on('error', ignore_error);
		child.on('exit', (code, signal) => {
			this.#on_exit(code, signal);
		});
		child.on('close', (code, signal) => {
			if (!this.#exited) {
				this.#code = code;
				this.#signal = signal;
			}
			this.#settle();
		});
	}

	get drain_cut(): boolean {
		return this.#drain_cut;
	}

	/**
	 * Arms the timeout and takes the abort listener once the child is known to be running.
	 */
	arm(timeout_ms: number | null, abort_listener: Disposable | null): void {
		if (timeout_ms !== null) {
			this.#timeout_timer = set_timer(() => {
				this.stop('timed_out');
			}, timeout_ms);
			this.#timeout_timer.unref();
		}
		this.#abort_listener = abort_listener;
	}

	/**
	 * Sends `signal` to the child or its group, while the child is running.
	 */
	send(signal: NodeJS.Signals): boolean {
		if (this.#exited) return false;
		return this.#send(signal);
	}

	#send(signal: NodeJS.Signals): boolean {
		if (this.group) return signal_group(this.child.pid!, signal);
		return this.child.kill(signal);
	}

	/**
	 * Stops the child, `SIGTERM` and then `SIGKILL`, recording why when `reason` is given.
	 */
	stop(reason: StopReason | null): void {
		if (this.#exited || this.#settled) return;
		if (this.#stop === null) this.#stop = reason;
		this.#send('SIGTERM');
		if (this.#grace_timer !== null) return;
		this.#grace_timer = set_timer(() => {
			this.#on_grace_end();
		}, STOP_GRACE_MS);
		this.#grace_timer.unref();
	}

	/**
	 * The grace is over. A group is still signaled when its leader has exited, since what
	 * ignored `SIGTERM` may have outlived it with its pipes redirected, and its tracking ends here.
	 * A group keeps its id while any member lives, so a kill can only reach a recycled id
	 * once the group has emptied, within this bound.
	 */
	#on_grace_end(): void {
		this.#grace_timer = null;
		this.#send('SIGKILL');
		if (this.#settled) untrack_child(this);
	}

	/**
	 * Kills the child or group at once and drops its pipes, for a captured call over its cap.
	 */
	kill_for_cap(): void {
		this.#send('SIGKILL');
		this.child.stdout?.destroy();
		this.child.stderr?.destroy();
	}

	/**
	 * Kills what can't be left when the host exits. A group is killed even after its
	 * leader exits, since something may still be in it. Never throws.
	 */
	kill_for_host_exit(): void {
		try {
			if (this.group) signal_group(this.child.pid!, 'SIGKILL');
			else if (!this.#exited) this.child.kill('SIGKILL');
		} catch {
			// the host is exiting, and a failed kill can't be allowed to stop that
		}
	}

	#on_exit(code: number | null, signal: string | null): void {
		this.#exited = true;
		this.#code = code;
		this.#signal = signal;
		this.#clear_timeout_timer();
		// a pid alone can't be signaled once it's reaped, a group still can
		if (!this.group && this.#grace_timer !== null) {
			clear_timer(this.#grace_timer);
			this.#grace_timer = null;
		}
		this.#drain_timer = set_timer(() => {
			this.#on_drain_bound();
		}, EXIT_DRAIN_MS);
		// not unref'd: a paused stream holds no active handle, and `closed` must still settle
	}

	/**
	 * The direct child has exited and something still holds a pipe: kill what's left of the
	 * group, stop reading, and let the call finish.
	 */
	#on_drain_bound(): void {
		this.#drain_timer = null;
		const { stdout, stderr } = this.child;
		this.#drain_cut =
			(stdout !== null && !stdout.readableEnded) || (stderr !== null && !stderr.readableEnded);
		if (this.group) signal_group(this.child.pid!, 'SIGKILL');
		for (let i = 0; i < this.feeds.length; i++) this.feeds[i]!.on_drain_bound();
		if (this.feeds.length === 0) {
			stdout?.destroy();
			stderr?.destroy();
		}
		this.#settle();
	}

	#clear_timeout_timer(): void {
		if (this.#timeout_timer !== null) clear_timer(this.#timeout_timer);
		this.#timeout_timer = null;
	}

	#settle(): void {
		if (this.#settled) return;
		this.#settled = true;
		this.#clear_timeout_timer();
		if (this.#drain_timer !== null) clear_timer(this.#drain_timer);
		dispose_abort_listener(this.#abort_listener);
		// a pending grace kill still needs the exit and signal hooks to know this group, unless
		// it's already empty
		if (this.#grace_timer !== null && this.group && !signal_group(this.child.pid!, 0)) {
			clear_timer(this.#grace_timer);
			this.#grace_timer = null;
		}
		if (this.#grace_timer === null) untrack_child(this);
		this.#resolve_closed(to_result(this.#code, this.#signal, this.#stop));
	}
}

// frozen, as `spawn.ts` freezes its handle classes, so code that imports this module by path
// can't patch a method that every child's watch calls
freeze_methods(ChildWatch.prototype);
freeze(ChildWatch);

// never exposed: what the exit hook and the signal hook walk, a child leaving once it's done
const running_children = new Set<ChildWatch>();
let exit_hook_installed = false;
let running_groups = 0;
// launches that failed with the hooks taken, each holding them until a signal that reached the
// host during it has been dispatched
let held_launches = 0;
let held_groups = 0;

// `SIGQUIT` is left out on purpose: a listener moves it to the event loop, and a hung host
// must still dump core, the reason to send it
const HOST_SIGNALS: ReadonlyArray<NodeJS.Signals> = freeze(['SIGINT', 'SIGTERM', 'SIGHUP']);

// the signals the hook takes only while a group runs, a child in the terminal's group getting
// these from the terminal
const GROUP_ONLY_HOST_SIGNALS: ReadonlyArray<NodeJS.Signals> = freeze(['SIGINT', 'SIGHUP']);

// names the signal hook across copies of this module, each with its own children to signal
const SIGNAL_HOOK_KEY = Symbol.for('@fuzdev/gro/spawn.signal_hook');

/**
 * Whether any listener on `signal` isn't a copy of the signal hook. Raw listeners include
 * `once` wrappers, which a handler already running has removed from the plain count.
 */
const has_other_signal_listener = (signal: NodeJS.Signals): boolean => {
	const listeners = process_raw_listeners(signal) as unknown as ReadonlyArray<
		Record<symbol, unknown>
	>;
	for (let i = 0; i < listeners.length; i++) {
		if (listeners[i]![SIGNAL_HOOK_KEY] !== true) return true;
	}
	return false;
};

/**
 * Registered for the host's `exit`. Synchronous and exception-free, so it can't hang or crash
 * the exit, covering `process.exit` and an uncaught exception alike (`invoke.ts`'s handler exits).
 */
const on_host_exit = (): void => {
	try {
		for (const watch of running_children) watch.kill_for_host_exit();
	} catch {
		// patched intrinsics at worst, and the exit must still happen
	}
};

/**
 * Registered for the signals that end the host: `SIGTERM` while any child runs or launches, the
 * others only while a group does, since a terminal's interrupt never reaches a child in its own
 * session. Prepended so it counts a `process.once` listener before that listener removes itself.
 * When another listener is on the signal it decides what happens, and the `exit` hook covers
 * the children if that's an exit. Alone but for copies of itself, it kills its groups, sends
 * a `SIGTERM` on to the children sharing its group, which a `SIGKILL` wouldn't let pass it to
 * their own, and raises the signal again with this listener gone, so the host dies by the
 * signal's default action, each copy signaling its own children in turn.
 */
const on_host_signal = (signal: NodeJS.Signals): void => {
	if (has_other_signal_listener(signal)) return;
	try {
		for (const watch of running_children) {
			if (watch.group) watch.kill_for_host_exit();
			else if (signal === 'SIGTERM') watch.send('SIGTERM');
		}
	} catch {
		// the signal still gets its default action below
	}
	disarm_signal_hooks();
	process_kill(host_pid, signal);
};

(on_host_signal as unknown as Record<symbol, unknown>)[SIGNAL_HOOK_KEY] = true;

const arm_group_signal_hooks = (): void => {
	for (let i = 0; i < GROUP_ONLY_HOST_SIGNALS.length; i++) {
		process_prepend_listener(GROUP_ONLY_HOST_SIGNALS[i]!, on_host_signal);
	}
};

const disarm_group_signal_hooks = (): void => {
	for (let i = 0; i < GROUP_ONLY_HOST_SIGNALS.length; i++) {
		process_off(GROUP_ONLY_HOST_SIGNALS[i]!, on_host_signal);
	}
};

const disarm_signal_hooks = (): void => {
	for (let i = 0; i < HOST_SIGNALS.length; i++) process_off(HOST_SIGNALS[i]!, on_host_signal);
};

/**
 * Takes the hooks a child needs before it's launched, since the child can run, and be seen
 * running, before the launch returns: a signal arriving in between waits for the listener,
 * which runs once the child is tracked, where with no listener the signal's default action
 * would end the host and leave the child.
 */
export const take_hooks = (group: boolean): void => {
	if (!exit_hook_installed) {
		exit_hook_installed = true;
		process_on('exit', on_host_exit);
	}
	if (running_children.size + held_launches === 0) {
		process_prepend_listener('SIGTERM', on_host_signal);
	}
	if (group && running_groups + held_groups === 0) arm_group_signal_hooks();
};

/**
 * Gives back the hooks a launch took when it tracked no child, two turns of the event loop
 * later, so a poll has read any signal that reached the host during the launch: Node drops a
 * signal whose last listener is removed before the loop reads it, which would leave running
 * a host the signal's default action would have ended. The turns are ref'd, so the host
 * doesn't exit with the signal unread.
 */
export const release_hooks = (group: boolean): void => {
	held_launches++;
	if (group) held_groups++;
	set_immediate(() => {
		set_immediate(() => {
			held_launches--;
			if (group) held_groups--;
			drop_idle_hooks();
		});
	});
};

export const track_child = (watch: ChildWatch): void => {
	running_children.add(watch);
	if (watch.group) running_groups++;
};

const untrack_child = (watch: ChildWatch): void => {
	if (!running_children.delete(watch)) return;
	if (watch.group) running_groups--;
	drop_idle_hooks();
};

/**
 * Removes the signal hooks no running child or held launch needs.
 */
const drop_idle_hooks = (): void => {
	if (running_groups + held_groups === 0) disarm_group_signal_hooks();
	if (running_children.size + held_launches === 0) process_off('SIGTERM', on_host_signal);
};

/**
 * Never throws, so a forged signal's `removeEventListener` can't crash the host from an event.
 */
export const dispose_abort_listener = (listener: Disposable | null): void => {
	try {
		listener?.[Symbol.dispose]();
	} catch {
		// nothing to report and nothing left to clean up
	}
};
