//! A request's rest and its response's reader, run over every order their
//! polls, the server, the source and the drops can come in. A run is replayed
//! from its start for each order, so nothing here is a model of the code: it's
//! the code, with a scheduler that polls a task only where the last waker it
//! gave was woken, but for one poll of a run that nothing asked for, as a task
//! that is moved gets.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Wake;

use super::super::tests::{request, timed};
use super::super::waiting::WAIT_LIMITS;
use super::*;

/// The most bytes each of a connection's two buffers takes for the server.
const ROOM: usize = 200;

/// What the server does next, where it can.
#[derive(Debug, Clone, Copy)]
enum Act {
    /// Sends these, where the client's buffer has room.
    Say(&'static str),
    /// Takes what comes until it has this many bytes in all.
    Take(usize),
    /// Takes no more, and says so.
    Deaf,
    /// Closes its side.
    Close,
    /// Breaks the connection.
    Reset,
}

/// What the source gives next.
#[derive(Debug, Clone, Copy)]
enum Gives {
    Chunk(usize),
    End,
    Failure,
}

/// One case, whose orders are all run.
#[derive(Clone)]
struct Case {
    name: &'static str,
    /// What came with the response's head.
    head: &'static str,
    acts: Vec<Act>,
    gives: Vec<Gives>,
    /// How much of a response the client's buffer holds.
    inbox: usize,
    reads: bool,
    may_drop_body: bool,
    may_drop_rest: bool,
    /// How often the reader may run within a poll of the sender's.
    preemptions: usize,
    /// Every byte of the response's body.
    body: &'static str,
    /// How the body ends for a reader, where neither half is dropped, or
    /// `None` where both wait for ever.
    end: Option<&'static str>,
    /// How much of the request the server gets, where it all has to come.
    whole: Option<usize>,
}

/// The order of one run: what was picked at each step, and of how many.
#[derive(Default)]
struct Order {
    /// Where picks past the replayed ones come from: the first of each, or a
    /// generator with this state.
    seed: Cell<u64>,
    picks: RefCell<Vec<(usize, usize)>>,
    at: Cell<usize>,
}

impl Order {
    fn pick(&self, count: usize) -> usize {
        if count == 1 {
            return 0;
        }
        let mut picks = self.picks.borrow_mut();
        let at = self.at.replace(self.at.get() + 1);
        if at == picks.len() {
            picks.push((self.random() % count, count));
        }
        assert_eq!(picks[at].1, count, "a run isn't replayed as it was");
        picks[at].0
    }

    fn random(&self) -> usize {
        let mut seed = self.seed.get();
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        self.seed.set(seed);
        usize::try_from(seed >> 33).unwrap()
    }

    /// Starts a new order, every pick of it random.
    fn shuffle(&self, seed: u64) {
        self.at.set(0);
        self.picks.borrow_mut().clear();
        self.seed.set(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    }

    /// Moves to the next order, or says there is none.
    fn advance(&self) -> bool {
        self.at.set(0);
        let mut picks = self.picks.borrow_mut();
        while let Some((pick, count)) = picks.pop() {
            if pick + 1 < count {
                picks.push((pick + 1, count));
                return true;
            }
        }
        false
    }
}

#[derive(Default)]
struct Wire {
    /// Written, and not flushed.
    staged: usize,
    /// Flushed, and not taken by the server.
    outbox: usize,
    taken: usize,
    inbox: VecDeque<u8>,
    is_deaf: bool,
    is_shut: bool,
    is_broken: bool,
    /// What the source can give now.
    ready: VecDeque<Gives>,
    reader: Option<Waker>,
    writer: Option<Waker>,
    source: Option<Waker>,
    drops: usize,
}

/// A task: whether its last waker was woken.
#[derive(Default)]
struct Task(RefCell<Arc<Flag>>);

struct Flag(AtomicBool);

impl Default for Flag {
    fn default() -> Self {
        Self(AtomicBool::new(true))
    }
}

impl Wake for Flag {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Task {
    fn is_awake(&self) -> bool {
        self.0.borrow().0.load(Ordering::Relaxed)
    }

    /// A new waker, the last one's wakes lost.
    fn waker(&self) -> Waker {
        let flag = Arc::new(Flag(AtomicBool::new(false)));
        *self.0.borrow_mut() = Arc::clone(&flag);
        flag.into()
    }
}

struct Run {
    case: Case,
    order: Rc<Order>,
    wire: RefCell<Wire>,
    sender: Task,
    reader: Task,
    body: RefCell<Option<ResponseBody<End>>>,
    got: RefCell<String>,
    end: RefCell<Option<String>>,
    preemptions: Cell<usize>,
    is_sending: Cell<bool>,
}

impl Run {
    fn can_read(&self) -> bool {
        self.case.reads && self.end.borrow().is_none() && self.reader.is_awake()
    }

    /// Pulls once, dropping the pull where it waits.
    fn read(&self) {
        let waker = self.reader.waker();
        let mut body = self.body.borrow_mut();
        let Some(body) = &mut *body else {
            return;
        };
        let pull = pin!(body.chunk());
        let end = match pull.poll(&mut Context::from_waker(&waker)) {
            Poll::Pending => return,
            Poll::Ready(Ok(Some(data))) => {
                self.got
                    .borrow_mut()
                    .push_str(std::str::from_utf8(&data).unwrap());
                self.reader.0.replace(Arc::default());
                return;
            }
            Poll::Ready(Ok(None)) => "end".to_owned(),
            Poll::Ready(Err(error)) => format!("{error:?}"),
        };
        assert_eq!(
            self.wire.borrow().drops,
            1,
            "it ended with its connection open"
        );
        *self.end.borrow_mut() = Some(end);
    }

    /// Where the sender has left the handoff, the reader can run too, as on
    /// another thread.
    fn preempt(&self) {
        if !self.is_sending.get() || self.preemptions.get() == 0 {
            return;
        }
        let drops = self.case.may_drop_body && self.body.borrow().is_some();
        let reads = self.can_read() && self.body.borrow().is_some();
        let pick = self.order.pick(1 + usize::from(reads) + usize::from(drops));
        if pick == 0 {
            return;
        }
        self.preemptions.set(self.preemptions.get() - 1);
        if reads && pick == 1 {
            self.read();
        } else {
            let body = self.body.borrow_mut().take();
            drop(body);
        }
    }
}

/// The client's end of the connection, or its source.
struct End(Rc<Run>);

impl Drop for End {
    fn drop(&mut self) {
        self.0.wire.borrow_mut().drops += 1;
    }
}

impl AsyncRead for End {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.0.preempt();
        let mut wire = self.0.wire.borrow_mut();
        if !wire.inbox.is_empty() {
            let bytes: Vec<u8> = wire.inbox.drain(..).collect();
            buffer.put_slice(&bytes);
        } else if wire.is_broken {
            return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
        } else if !wire.is_shut {
            wire.reader = Some(cx.waker().clone());
            return Poll::Pending;
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for End {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.0.preempt();
        if self.0.wire.borrow().staged == ROOM {
            ready!(self.as_mut().poll_flush(cx))?;
        }
        let mut wire = self.0.wire.borrow_mut();
        if wire.is_deaf || wire.is_broken {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        let count = bytes.len().min(ROOM - wire.staged);
        wire.staged += count;
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut wire = self.0.wire.borrow_mut();
        if wire.is_deaf || wire.is_broken {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        let count = wire.staged.min(ROOM - wire.outbox);
        wire.outbox += count;
        wire.staged -= count;
        if wire.staged > 0 {
            wire.writer = Some(cx.waker().clone());
            return Poll::Pending;
        }
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        unreachable!("the codec never shuts a connection down")
    }
}

struct Source(Rc<Run>);

impl ChunkSource for Source {
    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        self.0.preempt();
        let mut wire = self.0.wire.borrow_mut();
        match wire.ready.pop_front() {
            Some(Gives::Chunk(size)) => Poll::Ready(Some(Ok(vec![b'u'; size]))),
            Some(Gives::End) => Poll::Ready(None),
            Some(Gives::Failure) => Poll::Ready(Some(Err(SourceFailed))),
            None => {
                wire.source = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Runs `case` in `order` until nothing can happen.
fn run(case: &Case, order: &Rc<Order>) {
    let _timed = timed();
    let run = Rc::new(Run {
        case: case.clone(),
        order: Rc::clone(order),
        wire: RefCell::default(),
        sender: Task::default(),
        reader: Task::default(),
        body: RefCell::default(),
        got: RefCell::default(),
        end: RefCell::default(),
        preemptions: Cell::new(case.preemptions),
        is_sending: Cell::new(false),
    });
    run.wire.borrow_mut().inbox.extend(case.head.bytes());
    let body = RequestBody::Chunks(Source(Rc::clone(&run)));
    let head = request("POST");
    let exchange = pin!(exchange(End(Rc::clone(&run)), &head, body, WAIT_LIMITS));
    let Poll::Ready(Ok(response)) = exchange.poll(&mut Context::from_waker(Waker::noop())) else {
        panic!("the response's head came first");
    };
    *run.body.borrow_mut() = Some(response.body);
    let mut rest = response.rest;
    assert!(rest.is_some());
    let mut acts: VecDeque<Act> = case.acts.iter().copied().collect();
    let mut gives: VecDeque<Gives> = case.gives.iter().copied().collect();
    let mut is_rest_dropped = false;
    let mut is_nudged = false;

    for step in 0.. {
        assert!(step < 500, "it never settles");
        let mut choices: Vec<char> = Vec::new();
        if rest.is_some() && run.sender.is_awake() {
            choices.push('s');
        }
        if run.body.borrow().is_some() && run.can_read() {
            choices.push('r');
        }
        {
            let wire = run.wire.borrow();
            let can = match acts.front() {
                None => false,
                Some(Act::Say(text)) => wire.inbox.len() + text.len() <= case.inbox,
                Some(Act::Take(count)) => wire.outbox > 0 || wire.taken >= *count,
                Some(_) => true,
            };
            // what a closed connection's server does changes nothing
            if can && wire.drops == 0 {
                choices.push('a');
            }
        }
        if !gives.is_empty() && rest.is_some() {
            choices.push('g');
        }
        if choices.is_empty() {
            // nothing more happens, unless a half is dropped
            choices.push('.');
        } else if !is_nudged {
            if rest.is_some() && !run.sender.is_awake() {
                choices.push('S');
            }
            if case.reads && !run.reader.is_awake() && run.body.borrow().is_some() {
                choices.push('R');
            }
        }
        if case.may_drop_body && run.body.borrow().is_some() {
            choices.push('b');
        }
        if case.may_drop_rest && rest.is_some() {
            choices.push('d');
        }
        let choice = choices[order.pick(choices.len())];
        is_nudged |= matches!(choice, 'S' | 'R');
        match choice {
            '.' => break,
            's' | 'S' => {
                let waker = run.sender.waker();
                run.is_sending.set(true);
                let done = Pin::new(rest.as_mut().unwrap())
                    .poll(&mut Context::from_waker(&waker))
                    .is_ready();
                run.is_sending.set(false);
                if done {
                    // before what is done is dropped too
                    let is_unread = run.body.borrow().is_none();
                    assert!(
                        !is_unread || run.wire.borrow().drops == 1,
                        "it kept the connection"
                    );
                    rest = None;
                }
            }
            'r' | 'R' => run.read(),
            'g' => {
                let mut wire = run.wire.borrow_mut();
                wire.ready.extend(gives.pop_front());
                wake_up(&mut wire.source);
            }
            'b' => {
                let body = run.body.borrow_mut().take();
                drop(body);
            }
            'd' => {
                is_rest_dropped = true;
                rest = None;
            }
            _ => act(&mut run.wire.borrow_mut(), &mut acts),
        }
    }

    let is_body_dropped = run.body.borrow().is_none();
    let got = run.got.borrow().clone();
    let end = run.end.borrow().clone();
    let wire = run.wire.borrow();
    assert!(case.body.starts_with(&got), "{got:?} was given");
    if end.as_deref() == Some("end") {
        assert_eq!(got, case.body, "it was cut short");
    }
    let waits = case.end.is_none() && !is_body_dropped && !is_rest_dropped;
    assert_eq!(
        rest.is_some(),
        waits,
        "the rest waits for a wake that never comes"
    );
    if case.reads && !is_body_dropped && !waits {
        assert!(
            end.is_some(),
            "the reader waits for a wake that never comes"
        );
    }
    if is_body_dropped || end.is_some() {
        assert_eq!(wire.drops, 1, "the connection is open");
    }
    if !is_body_dropped && !is_rest_dropped && !waits {
        if case.reads {
            assert_eq!(end.as_deref(), case.end);
        }
        if let Some(whole) = case.whole {
            assert_eq!(wire.taken + wire.outbox, whole, "the request was cut");
        }
    }
    if is_rest_dropped && case.reads && !is_body_dropped && end.as_deref() != case.end {
        assert_eq!(end.as_deref(), Some("Source"));
    }
    drop(wire);
    drop(rest);
    drop(run.body.borrow_mut().take());
    assert_eq!(run.wire.borrow().drops, 1);
}

fn wake_up(waker: &mut Option<Waker>) {
    if let Some(waker) = waker.take() {
        waker.wake();
    }
}

fn act(wire: &mut Wire, acts: &mut VecDeque<Act>) {
    match acts.pop_front() {
        Some(Act::Say(text)) => wire.inbox.extend(text.bytes()),
        Some(Act::Take(count)) => {
            wire.taken += std::mem::take(&mut wire.outbox);
            if wire.taken < count {
                acts.push_front(Act::Take(count));
            }
            wake_up(&mut wire.writer);
            return;
        }
        Some(Act::Deaf) => {
            wire.is_deaf = true;
            wake_up(&mut wire.writer);
            return;
        }
        Some(Act::Close) => wire.is_shut = true,
        Some(Act::Reset) => {
            wire.is_broken = true;
            wake_up(&mut wire.writer);
        }
        None => {}
    }
    wake_up(&mut wire.reader);
}

const TO_CLOSE: &str = "HTTP/1.1 200 \r\n\r\n";
const OF_4: &str = "HTTP/1.1 413 \r\nContent-Length: 4\r\n\r\nab";
const CHUNKED_AB: &str = "HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n";
/// The request's head, and what frames a chunk of 150 bytes and the end.
const HEAD: usize =
    "POST / HTTP/1.1\r\nHost: a.test\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        .len();
const CHUNK: usize = 150 + "96\r\n\r\n".len();
const LAST: usize = "0\r\n\r\n".len();

fn cases() -> Vec<Case> {
    use Act::{Close, Deaf, Reset, Say, Take};
    use Gives::{Chunk, End, Failure};
    let whole = HEAD + 2 * CHUNK + LAST;
    let base = Case {
        name: "a server that responds as it reads",
        head: TO_CLOSE,
        acts: vec![Take(HEAD), Say("ab"), Take(whole), Say("cd"), Close],
        gives: vec![Chunk(150), Chunk(150), End],
        inbox: 100,
        reads: true,
        may_drop_body: false,
        may_drop_rest: false,
        preemptions: 2,
        body: "abcd",
        end: Some("end"),
        whole: Some(whole),
    };
    let stuck = Case {
        name: "a response that ends in two pieces, its server reading nothing",
        head: OF_4,
        acts: vec![Say("cd")],
        gives: vec![Chunk(150), Chunk(150), Chunk(150)],
        whole: None,
        ..base
    };
    let last = Case {
        name: "a response whose last chunk comes alone, its server reading nothing",
        head: CHUNKED_AB,
        acts: vec![Say("0\r\n\r\n")],
        body: "ab",
        ..stuck.clone()
    };
    let slow = Case {
        name: "a response in many pieces, its source and its server giving no more",
        acts: vec![Say("c"), Say("d"), Close],
        gives: vec![Chunk(150)],
        head: "HTTP/1.1 200 \r\n\r\nab",
        whole: None,
        ..base
    };
    let silent = Case {
        name: "a source and a server that give no more, and close nothing",
        acts: vec![Say("ab")],
        gives: vec![Chunk(150)],
        body: "ab",
        whole: None,
        end: None,
        ..base
    };
    let failing = Case {
        name: "a source that fails",
        acts: vec![Say("ab"), Take(10_000)],
        gives: vec![Chunk(150), Failure],
        body: "ab",
        end: Some("Source"),
        whole: None,
        ..base
    };
    let deaf = Case {
        name: "a server that takes no more and responds",
        acts: vec![Take(HEAD), Say("ab"), Deaf, Say("cd"), Close],
        whole: None,
        ..base.clone()
    };
    let broken = Case {
        name: "a connection that breaks",
        acts: vec![Say("ab"), Take(HEAD), Reset],
        body: "ab",
        end: Some("Read(Kind(ConnectionReset))"),
        whole: None,
        ..base.clone()
    };
    let faulty = Case {
        name: "a response that faults",
        head: CHUNKED_AB,
        acts: vec![Take(HEAD), Say("z")],
        body: "ab",
        end: Some("Body(ChunkLine)"),
        whole: None,
        ..base.clone()
    };
    let narrow = Case {
        name: "a server held back by its reader",
        acts: vec![Say("ab"), Say("cd"), Take(whole), Close],
        inbox: 2,
        ..base.clone()
    };
    let read = [
        base, stuck, last, slow, silent, failing, deaf, broken, faulty, narrow,
    ];
    let mut cases = Vec::new();
    for case in read {
        cases.push(Case {
            reads: false,
            ..case.clone()
        });
        for (may_drop_body, may_drop_rest) in [(true, false), (false, true), (true, true)] {
            cases.push(Case {
                may_drop_body,
                may_drop_rest,
                preemptions: 1,
                ..case.clone()
            });
        }
        cases.push(case);
    }
    cases
}

#[test]
fn every_order_of_the_two_ends_as_it_should() {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(case) = cases().get(next.fetch_add(1, Ordering::Relaxed)) {
                    let failure = check(case);
                    let failure = failure.map(|failure| format!("{}: {failure}", case.name));
                    failed.lock().unwrap().extend(failure);
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// How many of a case's orders are run in turn, and then at random where it has
/// more.
const ORDERS: u64 = 1000;

/// Runs `case` in its orders, giving the first that fails.
fn check(case: &Case) -> Option<String> {
    let order = Rc::new(Order::default());
    let mut runs = 0;
    loop {
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(case, &order)));
        runs += 1;
        if let Err(panic) = ran {
            let text = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()));
            let picks: Vec<usize> = order.picks.borrow().iter().map(|pick| pick.0).collect();
            return Some(format!("{text:?} after {picks:?}"));
        }
        if runs == 2 * ORDERS {
            return None;
        }
        if runs >= ORDERS {
            order.shuffle(runs);
        } else if !order.advance() {
            return None;
        }
    }
}
