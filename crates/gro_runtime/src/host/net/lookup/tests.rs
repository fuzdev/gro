//! The threads names are looked up on, over a resolver of the tests' own.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::super::testing::block_on;
use super::*;

const FOUND: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7));

/// A stack no address space holds, so no thread with it can be made.
const NO_ROOM: usize = 1 << 60;

#[expect(clippy::unnecessary_wraps, reason = "it's a resolver")]
fn found(_: &str) -> Found {
    Ok(vec![FOUND])
}

fn threads(lookups: &Lookups) -> usize {
    lock(&lookups.shared.queue).threads
}

fn wait_until(mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// With no thread and none to be had, the lookup fails and the process goes on.
#[test]
fn a_lookup_with_no_thread_to_be_had_fails() {
    let lookups = Lookups::with(NO_ROOM, found);
    let failed = block_on(lookups.addresses("a.test"));
    assert!(matches!(failed, Err(Unanswered::NoThread(_))), "{failed:?}");
    assert!(lookups.start_thread().is_err());
    assert!(lock(&lookups.shared.queue).waiting.is_empty());
}

/// With one there and no more to be had, each lookup waits for it.
#[test]
fn the_threads_there_are_look_every_name_up() {
    fn slow(name: &str) -> Found {
        std::thread::sleep(Duration::from_millis(2));
        found(name)
    }
    let mut lookups = Lookups::with(LOOKUP_STACK, slow);
    lookups.start_thread().unwrap();
    lookups.stack = NO_ROOM;
    block_on(async {
        let mut waiting = Vec::new();
        // all of them queued at once
        for _ in 0..20 {
            let mut lookup = Box::pin(lookups.addresses("a.test"));
            match poll_fn(|cx| Poll::Ready(lookup.as_mut().poll(cx))).await {
                // answered already, and not to be polled again
                Poll::Ready(found) => assert_eq!(found.unwrap(), [FOUND]),
                Poll::Pending => waiting.push(lookup),
            }
        }
        for lookup in waiting {
            let ended = tokio::time::timeout(Duration::from_secs(20), lookup).await;
            assert_eq!(ended.unwrap().unwrap(), [FOUND]);
        }
    });
    assert_eq!(threads(&lookups), 1);
}

/// No more than the limit run at once, a thread with nothing to do is used before
/// another is made, and one given up on before it began never begins.
#[test]
fn the_threads_are_few() {
    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    static BEGUN: AtomicUsize = AtomicUsize::new(0);
    static HELD: Mutex<bool> = Mutex::new(true);
    fn held(name: &str) -> Found {
        RUNNING.fetch_add(1, Ordering::SeqCst);
        BEGUN.fetch_add(1, Ordering::SeqCst);
        wait_until(|| !*lock(&HELD));
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        found(name)
    }
    let lookups = Lookups::with(LOOKUP_STACK, held);
    let waiting: Vec<_> = (0..LOOKUP_LIMIT + 5)
        .map(|_| lookups.add("a.test").unwrap())
        .collect();
    wait_until(|| RUNNING.load(Ordering::SeqCst) == LOOKUP_LIMIT);
    assert_eq!(threads(&lookups), LOOKUP_LIMIT);
    assert_eq!(lock(&lookups.shared.queue).waiting.len(), 5);
    drop(waiting);
    assert!(lock(&lookups.shared.queue).waiting.is_empty());
    *lock(&HELD) = false;
    wait_until(|| lock(&lookups.shared.queue).idle == LOOKUP_LIMIT);
    assert_eq!(BEGUN.load(Ordering::SeqCst), LOOKUP_LIMIT);

    let one = Lookups::with(LOOKUP_STACK, found);
    for _ in 0..3 {
        assert_eq!(block_on(one.addresses("a.test")).unwrap(), [FOUND]);
        wait_until(|| lock(&one.shared.queue).idle == 1);
    }
    assert_eq!(threads(&one), 1);
}

/// The threads end with what looked names up.
#[test]
fn the_threads_end() {
    let lookups = Lookups::with(LOOKUP_STACK, found);
    for _ in 0..3 {
        lookups.start_thread().unwrap();
    }
    wait_until(|| lock(&lookups.shared.queue).idle == 3);
    let shared = Arc::downgrade(&lookups.shared);
    drop(lookups);
    wait_until(|| shared.strong_count() == 0);
}
