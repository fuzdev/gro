//! What a watch's buffer holds of what it's told, with no call waiting.

use super::*;

fn change(change: Change, path: &str) -> WatchEvent {
    WatchEvent::Change {
        change,
        path: path.to_owned(),
        is_directory: false,
    }
}

fn rescan(path: &str) -> WatchEvent {
    WatchEvent::missed(path.to_owned())
}

/// A `rescan` of the directory at `path`, which isn't watched for `why`.
fn unwatched(path: &str, why: &str) -> WatchEvent {
    WatchEvent::unwatched(path.to_owned(), &io::Error::other(why))
}

fn held(queue: &Queue) -> Vec<WatchEvent> {
    queue.lock().events.iter().cloned().collect()
}

/// An event the same as the last one held adds nothing, and one the same as an
/// earlier one does.
#[test]
fn consecutive_equal_events_are_one() {
    let queue = Queue::new(10, "/w".to_owned());
    let (a, b) = (change(Change::Updated, "a"), change(Change::Updated, "b"));
    for event in [&a, &a, &b, &b, &a, &a] {
        queue.push(event.clone());
    }
    queue.push(rescan("d"));
    queue.push(rescan("d"));
    queue.push(rescan("e"));
    assert_eq!(held(&queue), [a.clone(), b, a, rescan("d"), rescan("e")]);
}

/// As many as `max_pending` are held, and the next takes them all for one
/// `rescan` of everything, which nothing is held beside.
#[test]
fn past_max_pending_all_is_one_rescan() {
    let queue = Queue::new(2, "/w".to_owned());
    let events = ["a", "b", "c", "d"].map(|path| change(Change::Added, path));
    queue.push(events[0].clone());
    queue.push(events[1].clone());
    assert_eq!(held(&queue), events[..2]);
    // one that merges takes no place
    queue.push(events[1].clone());
    assert_eq!(held(&queue), events[..2]);
    queue.push(events[2].clone());
    assert_eq!(held(&queue), [rescan("")]);
    queue.push(events[3].clone());
    assert_eq!(held(&queue), [rescan("")]);
    assert!(queue.lock().overflowed);
}

/// Ending it with a failure keeps what's held, and with none drops it, a
/// failure not yet thrown too; nothing is held after.
#[test]
fn an_end_keeps_what_s_held_only_with_a_failure() {
    let queue = Queue::new(10, "/w".to_owned());
    let event = change(Change::Added, "a");
    queue.push(event.clone());
    queue.end(Some(Ended::Gone));
    queue.push(change(Change::Added, "b"));
    assert_eq!(held(&queue), [event]);
    assert!(queue.lock().failure.is_some());
    queue.end(None);
    assert_eq!(held(&queue), []);
    assert!(queue.lock().failure.is_none() && queue.lock().ended);
}

/// A close waits for the watch's task past the end, and only for that.
#[test]
fn a_close_waits_for_the_task() {
    let queue = Queue::new(10, "/w".to_owned());
    queue.end(None);
    queue.when_stopped(Settler::of_nothing());
    assert_eq!(queue.lock().closers.len(), 1);
    queue.stopped();
    queue.when_stopped(Settler::of_nothing());
    assert_eq!(queue.lock().closers.len(), 0);
}

/// `rescan`s of one directory are one, which says why it isn't watched when any
/// did, the first reason kept.
#[test]
fn a_merged_rescan_keeps_why() {
    let queue = Queue::new(10, "/w".to_owned());
    for event in [
        rescan("d"),
        unwatched("d", "first"),
        unwatched("d", "second"),
        rescan("d"),
        unwatched("e", "other"),
    ] {
        queue.push(event);
    }
    let kept = [unwatched("d", "first"), unwatched("e", "other")];
    assert_eq!(held(&queue), kept);
}

/// The one `rescan` past `max_pending` says why a directory isn't watched: the
/// first of those held, else the one that overflowed it, else one told since.
#[test]
fn past_max_pending_the_first_reason_is_kept() {
    let add = |path: &str| change(Change::Added, path);
    let told = [
        [
            add("a"),
            unwatched("d", "one"),
            unwatched("e", "two"),
            add("b"),
        ],
        [
            add("a"),
            add("b"),
            unwatched("d", "one"),
            unwatched("e", "two"),
        ],
        [add("a"), add("b"), add("c"), unwatched("d", "one")],
    ];
    for events in told {
        let queue = Queue::new(2, "/w".to_owned());
        for event in events {
            queue.push(event);
        }
        queue.push(add("z"));
        queue.push(unwatched("f", "three"));
        queue.push(rescan(""));
        let expected = WatchEvent::Rescan {
            path: String::new(),
            unwatched: unwatched("d", "one").into_unwatched(),
        };
        assert_eq!(held(&queue), [expected]);
    }
}
