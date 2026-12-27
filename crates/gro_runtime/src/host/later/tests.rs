//! The later form's tests, over members of their own table, declared
//! `later` through `native_members!` as a shipped member would be, on
//! runtimes from source that hold the run's table of pending settlements.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::task::{Context, Wake, Waker};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use deno_core::{PollEventLoopOptions, V8CrossThreadTaskSpawner};
use serde_json::{Value, json};

use super::testing::{
    HUNG, drain, drain_within, event_loop, new_runtime, on_runtime, pending, results, run,
};
use super::{DROPPED, Deferred, LaterId, NO_EVENT_LOOP, Settler, defer, defer_task, end};
use crate::host::native::{Member, native_members};
use crate::host::{string, throw_error, throw_type_error};
use crate::runtime::SpentRuntime;
use crate::runtime_state::RunState;
use crate::runtime_state::testing::read_run;
use crate::{ArgsGrant, Authority, Grants};

/// How many times `granted_wait`'s body ran, past its check.
static GRANTED_RAN: AtomicUsize = AtomicUsize::new(0);

/// Whether a `gated` worker may settle, and the condition it waits on.
static GATE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// The `gated` worker, to join.
static GATED: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// How many `gated` workers settled, each after its post returned.
static GATED_POSTED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// How many `task` futures this thread's event loop dropped, whether
    /// they settled or not: each test runs its event loop on its own
    /// thread, so another test's tasks never count here.
    static TASKS_DROPPED: Cell<usize> = const { Cell::new(0) };

    /// How many `task` futures this thread's event loop began to run.
    static TASKS_BEGUN: Cell<usize> = const { Cell::new(0) };

    /// The number of each settlement `wait` made on this thread, in order,
    /// for `end`.
    static IDS: RefCell<Vec<LaterId>> = const { RefCell::new(Vec::new()) };

    /// The barrier this thread's `herd` workers meet at, set for each
    /// round.
    static HERD: RefCell<Option<Arc<Barrier>>> = const { RefCell::new(None) };
}

/// What a test member's work ends with.
#[derive(Debug, Clone, Copy)]
enum Outcome {
    /// Fulfils with the number.
    Fulfil(f64),
    /// Rejects with an `Error` naming the number.
    Reject(f64),
    /// Fulfils with a fresh `{value}` of the realm's `Object.prototype`,
    /// so settling it reads a `then` a program defined there.
    Object(f64),
}

/// The test members' `finish`.
fn finish<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    outcome: Outcome,
) -> Option<v8::Local<'s, v8::Value>> {
    match outcome {
        Outcome::Fulfil(value) => Some(v8::Number::new(scope, value).into()),
        Outcome::Reject(value) => {
            throw_error(scope, &format!("rejected {value}"));
            None
        }
        Outcome::Object(value) => {
            let object = v8::Object::new(scope);
            let key = string(scope, "value")?;
            let value = v8::Number::new(scope, value);
            object.create_data_property(scope, key.into(), value.into())?;
            Some(object.into())
        }
    }
}

/// Counts a `task` future's drop.
struct Counted;

impl Drop for Counted {
    fn drop(&mut self) {
        TASKS_DROPPED.set(TASKS_DROPPED.get() + 1);
    }
}

/// `wait(producer, outcome, ms)`: settles with `outcome` (`fulfil`,
/// `reject`, `object`, or `drop`, its settler dropped unsettled) from
/// `producer`: posted from the call itself (`now`), a task on the event
/// loop's runtime after `ms` (`task`), a thread of its own after `ms`
/// (`thread`), a thread that waits for [`GATE`] (`gated`), or a thread
/// that meets the rest of its [`HERD`] at the barrier and then spins for
/// `ms`, a fraction of a millisecond (`herd`).
fn wait<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    producer: v8::Local<'s, v8::Value>,
    outcome: v8::Local<'s, v8::Value>,
    ms: v8::Local<'s, v8::Value>,
) -> Option<Deferred<'s>> {
    let text = |value: v8::Local<'s, v8::Value>| {
        v8::Local::<v8::String>::try_from(value)
            .ok()
            .map(|text| text.to_rust_string_lossy(scope))
    };
    let (Some(producer), Some(outcome), Ok(ms)) = (
        text(producer),
        text(outcome),
        v8::Local::<v8::Number>::try_from(ms),
    ) else {
        throw_type_error(scope, "wait takes two strings and a number");
        return None;
    };
    let ms = ms.value();
    let settled = match outcome.as_str() {
        "fulfil" => Some(Outcome::Fulfil(ms)),
        "reject" => Some(Outcome::Reject(ms)),
        "object" => Some(Outcome::Object(ms)),
        "drop" => None,
        _ => {
            throw_type_error(scope, "no such outcome");
            return None;
        }
    };
    let delay = Duration::from_secs_f64(ms.max(0.0) / 1000.0);
    let end = move |settler: Settler<Outcome>| match settled {
        Some(outcome) => settler.settle(outcome),
        None => drop(settler),
    };
    match producer.as_str() {
        "now" => defer(state, scope, finish, end),
        "task" => defer_task(state, scope, finish, move |settler| {
            let counted = Counted;
            async move {
                let _counted = counted;
                TASKS_BEGUN.set(TASKS_BEGUN.get() + 1);
                tokio::time::sleep(delay).await;
                end(settler);
            }
        }),
        "thread" => defer(state, scope, finish, |settler| {
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                end(settler);
            });
        }),
        "herd" => {
            let Some(herd) = HERD.with_borrow(Option::clone) else {
                throw_type_error(scope, "no herd to join");
                return None;
            };
            defer(state, scope, finish, |settler| {
                std::thread::spawn(move || {
                    herd.wait();
                    let started = Instant::now();
                    while started.elapsed() < delay {
                        std::hint::spin_loop();
                    }
                    end(settler);
                });
            })
        }
        "gated" => defer(state, scope, finish, |settler| {
            let worker = std::thread::spawn(move || {
                let (open, opened) = &GATE;
                let mut open = open.lock().unwrap();
                while !*open {
                    open = opened.wait(open).unwrap();
                }
                drop(open);
                end(settler);
                GATED_POSTED.fetch_add(1, Ordering::Relaxed);
            });
            *GATED.lock().unwrap() = Some(worker);
        }),
        _ => {
            throw_type_error(scope, "no such producer");
            None
        }
    }
}

native_members! {
    /// `wait(producer, outcome, ms)` ([`wait`]).
    later wait(state; scope, producer, outcome, ms) for "@fuzdev/gro/blake3.ts" {
        let deferred = wait(state, scope, producer, outcome, ms)?;
        IDS.with_borrow_mut(|ids| ids.push(deferred.id()));
        Some(deferred)
    }

    /// `granted_wait()`: fulfils with 1, from the call, once the run's
    /// `args` grant is checked; counts its body's runs in
    /// [`GRANTED_RAN`].
    later granted_wait(state, _granted: ArgsGrant; scope) for "@fuzdev/gro/args.ts" {
        GRANTED_RAN.fetch_add(1, Ordering::Relaxed);
        defer(state, scope, finish, |settler| settler.settle(Outcome::Fulfil(1.0)))
    }

    /// `end_wait(index, reason)`: ends the `index`th settlement `wait` made
    /// on this thread, with `reason`.
    fn end_wait(state; scope, index, reason) for "@fuzdev/gro/blake3.ts" {
        let index = usize::try_from(index.uint32_value(scope)?).ok()?;
        let id = IDS.with_borrow(|ids| ids.get(index).copied())?;
        end(state, scope, id, reason);
        None
    }
}

/// A run that grants `args` alone.
fn granting_args() -> Authority {
    Authority::confined(Grants {
        args: Some(ArgsGrant {}),
        ..Grants::default()
    })
}

/// The test table's members are functions of the form: `async` to the
/// pins, of the `length` they declare.
#[test]
fn a_later_member_is_an_async_function() {
    for (member, declared) in NATIVE_MEMBERS.iter().zip([3, 0]) {
        let Member::Function {
            length,
            asynchronous,
            ..
        } = member.member
        else {
            panic!("{} is no function", member.name);
        };
        assert_eq!((length, asynchronous), (declared, true), "{}", member.name);
    }
}

/// Each producer fulfils, rejects, and, its settler dropped unsettled,
/// rejects as dropped, each in a later turn: nothing is settled when the
/// calls return, each call's entry is counted, so the event loop waits for
/// a thread's post, and once all are settled the table is empty and the
/// event loop ends, which it does only with the count at zero.
#[test]
fn a_later_member_settles_from_each_producer() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            let producers = ["now", "task", "thread"];
            let outcomes = ["fulfil", "reject", "drop"];
            let calls: String = producers
                .iter()
                .flat_map(|producer| {
                    outcomes.iter().map(move |outcome| {
                        format!(
                            "record('{producer} {outcome}', wait('{producer}', '{outcome}', 20));\n"
                        )
                    })
                })
                .collect();
            run(runtime, &calls);
            assert_eq!(results(runtime), json!({}));
            assert_eq!(pending(runtime), producers.len() * outcomes.len());
            assert!(drain(runtime, event_loop), "the event loop hung");
            let mut expected = serde_json::Map::new();
            for producer in producers {
                expected.insert(format!("{producer} fulfil"), json!(["fulfilled", 20]));
                expected.insert(
                    format!("{producer} reject"),
                    json!(["rejected", "Error: rejected 20"]),
                );
                expected.insert(
                    format!("{producer} drop"),
                    json!(["rejected", format!("Error: {DROPPED}")]),
                );
            }
            assert_eq!(results(runtime), Value::Object(expected));
            assert_eq!(pending(runtime), 0);
        },
    );
}

/// A module's top-level `await` on a later member's promise waits for a
/// thread's post rather than ending as a stalled `await`: the count keeps
/// the module's evaluation pending as it keeps the event loop open.
#[test]
fn a_top_level_await_waits_for_a_later_settlement() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            let ended = event_loop.block_on(async {
                let specifier = deno_core::ModuleSpecifier::parse("file:///main.js").unwrap();
                let id = runtime
                    .load_main_es_module_from_code(
                        &specifier,
                        "results.awaited = await wait('thread', 'fulfil', 20);",
                    )
                    .await
                    .unwrap();
                let evaluated = runtime.mod_evaluate(id);
                tokio::time::timeout(HUNG, async {
                    runtime
                        .run_event_loop(PollEventLoopOptions::default())
                        .await?;
                    evaluated.await
                })
                .await
            });
            assert!(matches!(ended, Ok(Ok(()))), "{ended:?}");
            assert_eq!(results(runtime), json!({"awaited": 20}));
            assert_eq!(pending(runtime), 0);
        },
    );
}

/// A later member refuses without its grant before its body runs: the
/// promise it returns is rejected with the refusal, nothing is counted,
/// and the event loop ends; granted, it runs. One that throws before it
/// defers, for a bad argument, rejects with what it threw, counting
/// nothing.
#[test]
fn a_refused_later_member_defers_nothing() {
    // a grant's refusal reads the same with no authority at all
    let not_granted = "Error: not_granted: granted_wait of @fuzdev/gro/args.ts needs the grant \
                       'args', which this runtime doesn't hold";
    for (authority, expected) in [
        (Some(Authority::default()), json!(["rejected", not_granted])),
        (None, json!(["rejected", not_granted])),
        (Some(granting_args()), json!(["fulfilled", 1])),
    ] {
        let granted = expected[0] == "fulfilled";
        let holds_a_run = authority.is_some();
        on_runtime(NATIVE_MEMBERS, authority, |runtime, event_loop| {
            let ran = GRANTED_RAN.load(Ordering::Relaxed);
            run(
                runtime,
                "record('call', granted_wait()); record('bad', wait(1, 'fulfil', 1));",
            );
            assert_eq!(pending(runtime), usize::from(granted));
            assert_eq!(
                GRANTED_RAN.load(Ordering::Relaxed),
                ran + usize::from(granted)
            );
            assert!(drain(runtime, event_loop), "the event loop hung");
            let bad = if holds_a_run {
                json!(["rejected", "TypeError: wait takes two strings and a number"])
            } else {
                json!([
                    "rejected",
                    "Error: not_granted: wait of @fuzdev/gro/blake3.ts is a host \
                                    function, and this runtime holds no authority, so it runs \
                                    none"
                ])
            };
            assert_eq!(results(runtime), json!({"call": expected, "bad": bad}));
            assert_eq!(pending(runtime), 0);
        });
    }
}

/// A later member whose work is a task, called outside the event loop's
/// runtime, rejects naming what's missing, and counts nothing.
#[test]
fn a_task_outside_the_event_loop_s_runtime_is_refused() {
    let event_loop = event_loop();
    let mut runtime = {
        let _entered = event_loop.enter();
        new_runtime(NATIVE_MEMBERS, Some(Authority::default()))
    };
    run(
        &mut runtime,
        "record('no event loop', wait('task', 'fulfil', 3));",
    );
    let _entered = event_loop.enter();
    assert_eq!(pending(&mut runtime), 0);
    assert!(drain(&mut runtime, &event_loop), "the event loop hung");
    assert_eq!(
        results(&mut runtime),
        json!({"no event loop": ["rejected", format!("Error: {NO_EVENT_LOOP}")]})
    );
}

/// A settled object's `then`, which a program defined on
/// `Object.prototype`, is read once, as any promise's resolution reads it;
/// a getter that throws rejects the promise with what it threw; and one
/// that calls later members as the host settles finds the host free: each
/// of those settles, and the table empties.
#[test]
fn a_hostile_then_is_read_once_and_finds_the_host_free() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            run(
                runtime,
                "globalThis.reads = 0;
globalThis.mode = 'count';
Object.defineProperty(Object.prototype, 'then', {
	configurable: true,
	get() {
		if (!Object.hasOwn(this, 'value')) return undefined;
		reads++;
		if (mode === 'throw') throw new Error('then threw');
		if (mode === 'reenter') {
			mode = 'count';
			record('inner now', wait('now', 'fulfil', 4));
			record('inner thread', wait('thread', 'fulfil', 5));
			record('inner bad', wait(0, 'fulfil', 6));
		}
		return undefined;
	},
});
record('counted', wait('now', 'object', 1));",
            );
            assert!(drain(runtime, event_loop), "the event loop hung");
            run(
                runtime,
                "results.reads = reads; mode = 'throw'; record('thrown', wait('thread', 'object', 2));",
            );
            assert!(drain(runtime, event_loop), "the event loop hung");
            run(
                runtime,
                "mode = 'reenter'; record('reentered', wait('now', 'object', 3));",
            );
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(
                results(runtime),
                json!({
                    "counted": ["fulfilled", {"value": 1}],
                    "reads": 1,
                    "thrown": ["rejected", "Error: then threw"],
                    "reentered": ["fulfilled", {"value": 3}],
                    "inner now": ["fulfilled", 4],
                    "inner thread": ["fulfilled", 5],
                    "inner bad": ["rejected", "TypeError: wait takes two strings and a number"],
                })
            );
            assert_eq!(pending(runtime), 0);
        },
    );
}

/// An embedder that drops a spent runtime with settlements pending drops
/// them with it, and a worker that posts afterwards touches nothing: its
/// post goes into a queue nothing drains. A task's future goes with the
/// event loop's runtime, its settler posting its rejection the same way.
#[test]
fn a_spent_runtime_dropped_with_settlements_pending_takes_late_posts() {
    let event_loop = event_loop();
    let mut runtime = {
        let _entered = event_loop.enter();
        let mut runtime = new_runtime(NATIVE_MEMBERS, Some(Authority::default()));
        run(
            &mut runtime,
            "record('gated', wait('gated', 'fulfil', 1));
record('task', wait('task', 'fulfil', 600000));
record('now', wait('now', 'object', 1));",
        );
        runtime
    };
    assert_eq!(pending(&mut runtime), 3);
    let tasks_dropped = TASKS_DROPPED.get();
    drop(SpentRuntime::new(runtime, event_loop));
    assert_eq!(TASKS_DROPPED.get(), tasks_dropped + 1);
    let (open, opened) = &GATE;
    *open.lock().unwrap() = true;
    opened.notify_all();
    let worker = GATED.lock().unwrap().take().unwrap();
    worker.join().unwrap();
    assert_eq!(GATED_POSTED.load(Ordering::Relaxed), 1);
}

/// Threads released together, each posting after a few microseconds' spin,
/// round after round: each round's posts wake the event loop, so the round
/// ends well inside `STALLED`. A post that lands between the task queue's
/// check for tasks and its register of the waker wakes nothing unless the
/// register comes first (`vendor/README.md`, the patch to `tasks.rs`), and
/// the round then sleeps until the timeout's own timer wakes it.
#[test]
#[ignore = "a stress test of the task queue's wakeup: \
            `cargo test -p gro_runtime --lib -- --ignored a_herd_of_threads`"]
fn a_herd_of_threads_posting_at_once_never_leaves_the_event_loop_asleep() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 10_000;
    const STALLED: Duration = Duration::from_secs(1);
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            let mut stalled = Vec::new();
            for round in 0..ROUNDS {
                HERD.set(Some(Arc::new(Barrier::new(THREADS))));
                run(
                runtime,
                &format!(
                    "results = {{}};
for (let i = 0; i < {THREADS}; i++) record(i, wait('herd', 'fulfil', (({round} * 7 + i * 13) % 50) / 1000));"
                ),
            );
                let started = Instant::now();
                let ended = drain_within(runtime, event_loop, STALLED);
                if started.elapsed() >= STALLED {
                    stalled.push(round);
                }
                assert!(ended || drain(runtime, event_loop), "the event loop hung");
                assert_eq!(
                    results(runtime).as_object().map(serde_json::Map::len),
                    Some(THREADS)
                );
                assert_eq!(pending(runtime), 0);
            }
            assert!(stalled.is_empty(), "rounds that stalled: {stalled:?}");
        },
    );
}

/// A waker that counts its wakes.
#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// Posts a chain of `left` tasks to `spawner`, each counting itself in
/// `ran` and posting the next.
fn chain(spawner: V8CrossThreadTaskSpawner, left: usize, ran: Arc<AtomicUsize>) {
    spawner.clone().spawn(move |_| {
        ran.fetch_add(1, Ordering::Relaxed);
        if left > 1 {
            chain(spawner, left - 1, ran);
        }
    });
}

/// A turn that runs every task posted to the queue leaves the turn's waker
/// registered with it, so a post after the turn wakes the event loop, however
/// many of its looks at the queue found a task: `deno_core` looks again after
/// each batch it runs, up to a limit, and a look that found a task registered
/// nothing until gro's patch to it (`vendor/README.md`, the patch to
/// `tasks.rs`). A chain of tasks, each posting the next, ends the turn on such
/// a look when its length is the limit; a longer one leaves a task queued and
/// the turn wakes itself.
#[test]
fn a_post_after_a_turn_that_ran_every_posted_task_wakes_the_event_loop() {
    let mut capped = false;
    for length in 1..=8 {
        on_runtime(NATIVE_MEMBERS, Some(Authority::default()), |runtime, _| {
            let spawner = read_run(runtime, |run| run.later.spawner.clone());
            let ran = Arc::new(AtomicUsize::new(0));
            chain(spawner.clone(), length, Arc::clone(&ran));
            let wakes = Arc::new(Wakes::default());
            let waker = Waker::from(Arc::clone(&wakes));
            let _ = runtime.poll_event_loop(
                &mut Context::from_waker(&waker),
                PollEventLoopOptions::default(),
            );
            if ran.load(Ordering::Relaxed) < length {
                capped = true;
                return;
            }
            let before = wakes.0.load(Ordering::Relaxed);
            spawner.spawn(|_| {});
            assert!(
                wakes.0.load(Ordering::Relaxed) > before,
                "a post after a turn that ran a chain of {length} tasks woke nothing"
            );
        });
    }
    assert!(capped, "no chain outran one turn's looks at the queue");
}

/// How long a task a test means to end waits, far past any test's body.
const NEVER_MS: u32 = 600_000;

/// A settlement is ended at each point its work can be at: the promise
/// rejects with the reason, the entry and
/// its count are gone at once, so the event loop ends without the work's
/// result, and nothing the work posts settles it again.
#[test]
fn a_settlement_is_ended_wherever_its_work_is() {
    let ended = json!({"ended": ["rejected", "Error: ended"]});
    for (work, begin) in [
        // before the task began, and while it waits
        (format!("wait('task', 'fulfil', {NEVER_MS})"), false),
        (format!("wait('task', 'fulfil', {NEVER_MS})"), true),
        // its result posted, and not delivered
        ("wait('now', 'fulfil', 1)".to_owned(), false),
        ("wait('now', 'drop', 1)".to_owned(), false),
        // on a thread, which posts after
        ("wait('thread', 'fulfil', 20)".to_owned(), false),
    ] {
        on_runtime(
            NATIVE_MEMBERS,
            Some(Authority::default()),
            |runtime, event_loop| {
                IDS.take();
                let begun = TASKS_BEGUN.get();
                run(runtime, &format!("record('ended', {work});"));
                if begin {
                    event_loop.block_on(tokio::task::yield_now());
                }
                assert_eq!(TASKS_BEGUN.get() - begun, usize::from(begin));
                assert_eq!(pending(runtime), 1, "{work}");
                run(runtime, "end_wait(0, new Error('ended'));");
                assert_eq!(pending(runtime), 0, "{work}");
                assert!(drain(runtime, event_loop), "the event loop hung: {work}");
                assert_eq!(results(runtime), ended, "{work}");
                // past the thread's post, with the event loop held open by another
                run(runtime, "record('after', wait('thread', 'fulfil', 60));");
                assert!(drain(runtime, event_loop), "the event loop hung: {work}");
                assert_eq!(
                    results(runtime),
                    json!({"ended": ended["ended"], "after": ["fulfilled", 60]}),
                    "{work}"
                );
            },
        );
    }
}

/// An ended settlement's task is dropped as the event loop's runtime next
/// runs its tasks, though nothing it waits for woke it, and not before.
#[test]
fn an_ended_task_is_dropped_without_waking() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            for begin in [false, true] {
                IDS.take();
                let dropped = TASKS_DROPPED.get();
                run(
                    runtime,
                    &format!("record('ended', wait('task', 'fulfil', {NEVER_MS}));"),
                );
                if begin {
                    event_loop.block_on(tokio::task::yield_now());
                }
                run(runtime, "end_wait(0);");
                assert_eq!(TASKS_DROPPED.get(), dropped);
                event_loop.block_on(tokio::task::yield_now());
                assert_eq!(TASKS_DROPPED.get(), dropped + 1);
            }
        },
    );
}

/// The reason is the promise's rejection as it's given: `undefined`, a
/// primitive, and a thenable, whose `then` is never read.
#[test]
fn a_settlement_is_ended_with_the_reason_as_given() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            IDS.take();
            run(
                runtime,
                &format!(
                    "results.reads = 0;
const thenable = {{ get then() {{ results.reads++; return (resolve) => resolve(1); }} }};
[undefined, null, 0, thenable, Promise.resolve(2)].forEach((reason, index) => {{
	wait('task', 'fulfil', {NEVER_MS}).then(
		() => {{ results[index] = 'fulfilled'; }},
		(error) => {{ results[index] = Object.is(error, reason); }},
	);
	end_wait(index, reason);
}});"
                ),
            );
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(
                results(runtime),
                json!({"reads": 0, "0": true, "1": true, "2": true, "3": true, "4": true})
            );
        },
    );
}

/// Ending a settlement that's gone, ended or settled, does nothing: it
/// uncounts no other, so the event loop still waits for one pending.
#[test]
fn ending_a_settlement_that_is_gone_does_nothing() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            IDS.take();
            run(
                runtime,
                &format!(
                    "record('ended', wait('task', 'fulfil', {NEVER_MS}));
record('settled', wait('now', 'fulfil', 1));"
                ),
            );
            run(runtime, "end_wait(0, new Error('first'));");
            assert!(drain(runtime, event_loop), "the event loop hung");
            run(
                runtime,
                "record('waited for', wait('thread', 'fulfil', 50));
for (let i = 0; i < 3; i++) {
	end_wait(0, new Error('again'));
	end_wait(1, new Error('late'));
}",
            );
            assert_eq!(pending(runtime), 1);
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(
                results(runtime),
                json!({
                    "ended": ["rejected", "Error: first"],
                    "settled": ["fulfilled", 1],
                    "waited for": ["fulfilled", 50],
                })
            );
        },
    );
}

/// A `then` getter a program defined, run as the host settles a promise,
/// ends another settlement as any code does, and the one being settled,
/// whose entry is out, not at all.
#[test]
fn a_settlement_is_ended_from_within_another_s_settling() {
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            IDS.take();
            run(
                runtime,
                &format!(
                    "Object.defineProperty(Object.prototype, 'then', {{
	configurable: true,
	get() {{
		if (Object.hasOwn(this, 'value')) {{
			end_wait(0, new Error('its own'));
			end_wait(1, new Error('from within'));
			end_wait(1, new Error('twice'));
		}}
		return undefined;
	}},
}});
record('settling', wait('now', 'object', 1));
record('other', wait('task', 'fulfil', {NEVER_MS}));
record('third', wait('thread', 'fulfil', 20));"
                ),
            );
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(
                results(runtime),
                json!({
                    "settling": ["fulfilled", {"value": 1}],
                    "other": ["rejected", "Error: from within"],
                    "third": ["fulfilled", 20],
                })
            );
            assert_eq!(pending(runtime), 0);
        },
    );
}
