//! Names looked up by `getaddrinfo`, which blocks, each on one of a few threads
//! of its own.
//!
//! They aren't tokio's blocking pool, which panics at a lookup where it has no
//! thread and can make none, and the binary aborts at a panic. Here that lookup
//! fails, and its connection with it.
//!
//! A thread is made as a lookup finds none free, up to [`LOOKUP_LIMIT`], and
//! then waits for the next for as long as the [`Lookups`] lives. A lookup that
//! has begun can't be stopped, so one that's given up on keeps its thread until
//! the C library is done with it.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::io;
use std::net::{IpAddr, ToSocketAddrs as _};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

/// The most names looked up at a time. Another waits for one of those to end.
const LOOKUP_LIMIT: usize = 16;

/// A lookup thread's stack. glibc's resolver keeps its buffers on it.
const LOOKUP_STACK: usize = 256 * 1024;

/// The addresses a name has, or why there are none.
type Found = io::Result<Vec<IpAddr>>;

/// Looks names up, on threads that end once it's dropped.
#[derive(Debug)]
pub struct Lookups {
    shared: Arc<Shared>,
    /// Each thread's.
    stack: usize,
    resolve: fn(&str) -> Found,
}

#[derive(Debug, Default)]
struct Shared {
    queue: Mutex<Queue>,
    /// Told of each lookup added, and of the end.
    changed: Condvar,
}

#[derive(Debug, Default)]
struct Queue {
    /// Those no thread has begun, the earliest first.
    waiting: VecDeque<Arc<Lookup>>,
    threads: usize,
    /// How many threads have nothing to do.
    idle: usize,
    has_ended: bool,
}

#[derive(Debug)]
struct Lookup {
    name: String,
    answer: Mutex<Answer>,
}

#[derive(Debug, Default)]
struct Answer {
    found: Option<Found>,
    waker: Option<Waker>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lookups {
    /// The system's way of looking a name up. It has no thread yet.
    pub fn new() -> Self {
        Self::with(LOOKUP_STACK, resolve)
    }

    fn with(stack: usize, resolve: fn(&str) -> Found) -> Self {
        Self {
            shared: Arc::default(),
            stack,
            resolve,
        }
    }

    /// Makes the first thread, so that no lookup fails for want of one: later
    /// ones wait for it where no more can be made.
    ///
    /// # Errors
    ///
    /// Returns why it couldn't be made.
    pub fn start_thread(&self) -> io::Result<()> {
        self.add_thread(&mut lock(&self.shared.queue))
    }

    /// The addresses `name` has, of either family. Dropped, it leaves the queue.
    ///
    /// # Errors
    ///
    /// Returns [`Unanswered::NoThread`] where there's no thread to look it up on,
    /// and else the lookup's own error.
    pub async fn addresses(&self, name: &str) -> Result<Vec<IpAddr>, Unanswered> {
        let waiting = self.add(name).map_err(Unanswered::NoThread)?;
        poll_fn(|cx| {
            let mut answer = lock(&waiting.lookup.answer);
            if let Some(found) = answer.found.take() {
                return Poll::Ready(found.map_err(Unanswered::Failed));
            }
            answer.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// Queues a lookup of `name`, with a thread to come to it.
    fn add(&self, name: &str) -> io::Result<Waiting<'_>> {
        let lookup = Arc::new(Lookup {
            name: name.to_owned(),
            answer: Mutex::default(),
        });
        let mut queue = lock(&self.shared.queue);
        if queue.idle <= queue.waiting.len() && queue.threads < LOOKUP_LIMIT {
            let added = self.add_thread(&mut queue);
            // else the ones there are come to it
            if queue.threads == 0 {
                added?;
            }
        }
        queue.waiting.push_back(Arc::clone(&lookup));
        drop(queue);
        self.shared.changed.notify_one();
        Ok(Waiting {
            shared: &self.shared,
            lookup,
        })
    }

    fn add_thread(&self, queue: &mut Queue) -> io::Result<()> {
        let shared = Arc::clone(&self.shared);
        let resolve = self.resolve;
        std::thread::Builder::new()
            .stack_size(self.stack)
            .spawn(move || shared.work(resolve))?;
        queue.threads += 1;
        Ok(())
    }
}

impl Drop for Lookups {
    fn drop(&mut self) {
        lock(&self.shared.queue).has_ended = true;
        self.shared.changed.notify_all();
    }
}

impl Shared {
    /// Looks up each name as it comes, until the end.
    fn work(&self, resolve: fn(&str) -> Found) {
        while let Some(lookup) = self.next() {
            let found = resolve(&lookup.name);
            let waker = {
                let mut answer = lock(&lookup.answer);
                answer.found = Some(found);
                answer.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }

    /// The next lookup, waited for, or `None` at the end.
    fn next(&self) -> Option<Arc<Lookup>> {
        let mut queue = lock(&self.queue);
        loop {
            if queue.has_ended {
                return None;
            }
            if let Some(lookup) = queue.waiting.pop_front() {
                return Some(lookup);
            }
            queue.idle += 1;
            queue = self
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
            queue.idle -= 1;
        }
    }
}

/// A lookup somebody waits for, taken off the queue as this is dropped if no
/// thread has begun it.
struct Waiting<'a> {
    shared: &'a Shared,
    lookup: Arc<Lookup>,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        lock(&self.shared.queue)
            .waiting
            .retain(|waiting| !Arc::ptr_eq(waiting, &self.lookup));
    }
}

/// Why a name has no addresses.
#[derive(Debug)]
pub enum Unanswered {
    /// It wasn't looked up.
    NoThread(io::Error),
    Failed(io::Error),
}

fn resolve(name: &str) -> Found {
    // std asks for both families (`AF_UNSPEC`), so an IPv4 address never comes
    // back mapped, which the rules refuse. It's asked for no port, which goes with
    // the address after it's checked
    let found = (name, 0).to_socket_addrs()?;
    Ok(found.map(|address| address.ip()).collect())
}

#[cfg(test)]
mod tests;
