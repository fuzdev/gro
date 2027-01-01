"""A shell's job control on a pseudo-terminal of its own (`tests/run/terminal.rs`):
the leader of the terminal's session starts its arguments past the first as a
job, in a process group of its own made the foreground, types at the terminal,
and waits on the job as a shell does, for a stop as for an end. It prints what
it saw, a line each. The first argument is the case:

- `alone`, the job stopped by `^Z`, continued as `fg` does, and ended by `^C`,
  its programs `answers.py`'s
- `piped`, the same, the job's output piped into `cat`, a second process of it
- `hand_back`, the foreground taken and handed back by `takes.py`, and a line
  typed for `reads.py`
- `keys`, the same, then `^Z`, `fg`, and `^C` with no program running
- `modes`, the same, then a program that sets the terminal's modes
- `killed`, the foreground taken by `takes.py`, killed by the run while it holds
  it, and a line typed for `reads.py`
- `exits`, the run ended while `takes.py` holds the foreground, the job a script
  that reads a line once the run has
- `background`, the job in the background, the foreground left to this process
- `background_takes`, the same, the foreground taken by `takes.py`
- `moved`, the job stopped by `^Z` as a program starts and continued as `bg` does,
  then the foreground taken by `takes.py`
- `reads_itself`, the job in the background reading the terminal by itself, then
  given the foreground and a line, and ended by `^C` as it reads the next

It learns of the job only by what a process outside the run's own list of
processes would: how the processes it started stop and end, the terminal's
foreground group, and files in `out/`, a question answered there or a lock
held. Each wait is bounded, and one that ends the case says what it waited
for. The terminal's own text goes to stderr.
"""

import fcntl
import os
import select
import signal
import sys
import termios
import time

# how long one wait lasts, in seconds: the one that ends a case and the two that
# then end its job come before the test's own deadline
STEP = 15

# who answers a question
NAMES = ["run", "shared", "captured"]
# who holds a lock, the run being waited on itself
PROGRAMS = ["shared", "captured"]

# what a shell gives a job back, whatever this process was started ignoring
DEFAULTS = [
    signal.SIGHUP,
    signal.SIGINT,
    signal.SIGQUIT,
    signal.SIGPIPE,
    signal.SIGTERM,
    signal.SIGTSTP,
    signal.SIGTTIN,
    signal.SIGTTOU,
]


class Late(Exception):
    """A wait past its bound, by what it was for."""


os.setsid()
screen, terminal = os.openpty()
fcntl.ioctl(terminal, termios.TIOCSCTTY, 0)
# a shell in the background sets the foreground, which would stop it
signal.signal(signal.SIGTTOU, signal.SIG_IGN)
shown = bytearray()
# the job's processes not reaped yet, the first its group's leader
job = []
group = None


def show(wait):
    """Reads what the terminal shows, so no write there waits for room."""
    while select.select([screen], [], [], wait)[0]:
        shown.extend(os.read(screen, 4096))
        wait = 0


def await_some(what, found):
    """What `found` returns once it's anything but `None`."""
    limit = time.monotonic() + STEP
    while (value := found()) is None:
        if time.monotonic() > limit:
            raise Late(what)
        show(0.01)
    return value


def read(name):
    try:
        with open(f"out/{name}") as file:
            return file.read()
    except FileNotFoundError:
        return None


def start(stages, background=False):
    global group
    reads = terminal
    for index, stage in enumerate(stages):
        after, writes = os.pipe() if index + 1 < len(stages) else (None, terminal)
        pid = os.fork()
        if pid == 0:
            try:
                os.setpgid(0, group or 0)
                # here alone: set by the shell too, it could come after a program
                # of the job's took the foreground, and undo that
                if not background:
                    os.tcsetpgrp(terminal, os.getpgrp())
                for number in DEFAULTS:
                    signal.signal(number, signal.SIG_DFL)
                for stream, end in enumerate([reads, writes, terminal]):
                    os.dup2(end, stream)
                os.execvp(stage[0], stage)
            finally:
                os._exit(127)
        group = group or pid
        try:
            # the child does it too, whichever is first
            os.setpgid(pid, group)
        except OSError:
            pass
        job.append(pid)
        if writes != terminal:
            os.close(writes)
        if reads != terminal:
            os.close(reads)
        reads = after


def change(pid):
    """How `pid` has stopped or ended since it was last asked, if it has."""
    changed, status = os.waitpid(pid, os.WNOHANG | os.WUNTRACED)
    if not changed:
        return None
    if os.WIFSTOPPED(status):
        return f"stopped by {signal.Signals(os.WSTOPSIG(status)).name}"
    job.remove(pid)
    if os.WIFSIGNALED(status):
        return f"ended by {signal.Signals(os.WTERMSIG(status)).name}"
    return f"exited {os.WEXITSTATUS(status)}"


def changes(what):
    """How each of the job's processes stops or ends, in their order."""
    return ", ".join([await_some(what, lambda: change(pid)) for pid in list(job)])


def foreground():
    owner = os.tcgetpgrp(terminal)
    return {group: "the job", os.getpgrp(): "the shell"}.get(owner, "another group")


def type_keys(keys):
    os.write(screen, keys)


asked = 0


def ask(names, what):
    """Asks a question and waits for each of `names` to answer it."""
    global asked
    asked += 1
    # renamed into place, so no one reads it half written
    with open("out/asked.new", "w") as file:
        file.write(f"{asked}\n")
    os.rename("out/asked.new", "out/asked")
    for name in names:
        await_some(
            f"{name} to answer {what}",
            lambda: read(f"{name}.answer") == f"{asked}\n" or None,
        )


def holders():
    """The programs running, each holding its lock for as long as it does."""
    held = []
    for name in PROGRAMS:
        with open(f"out/{name}.held") as file:
            try:
                fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                held.append(name)
    return held


def say(name, outcome):
    print(f"{name}: {outcome}", flush=True)


def listed(names):
    return ", ".join(names) or "none"


def control_job(stages):
    start(stages)
    ask(NAMES, "once started")
    say("leading", ", ".join(f"{name} {read(f'{name}.leads')}" for name in PROGRAMS))

    type_keys(b"\x1a")
    say("^Z", changes("the job to stop"))
    os.tcsetpgrp(terminal, os.getpgrp())
    before = {name: read(f"{name}.answer") for name in NAMES}
    # a process that isn't stopped has as long to answer as the captured
    # program takes to answer them all, one after another
    for _ in range(20):
        ask(["captured"], "while the job is stopped")
    say("stopped", listed([name for name in NAMES if read(f"{name}.answer") == before[name]]))

    os.tcsetpgrp(terminal, group)
    os.killpg(group, signal.SIGCONT)
    ask(NAMES, "after fg")
    say("fg", f"{listed(NAMES)} answer")

    say("running", listed(holders()))
    type_keys(b"\x03")
    say("^C", changes("the job to end"))
    try:
        await_some("the programs to end", lambda: not holders() or None)
    except Late:
        pass
    say("left", listed(holders()))


def hand_back(command):
    start([command])
    await_some("the foreground to be taken", lambda: read("taken"))
    say("while taken", f"{foreground()} in the foreground")
    with open("out/seen", "w"):
        pass
    [pid] = job
    # the next program tells of its start before a read that could stop it
    run = await_some(
        "the program to end and the next to start",
        lambda: "going on" if read("reading") is not None else change(pid),
    )
    say("taken", read("taken"))
    say("handed back", read("handed_back"))
    say("after", f"{run}, {foreground()} in the foreground")
    if run != "going on":
        return
    type_keys(b"typed\n")
    say("the run", changes("the run to read the terminal and exit"))
    say("read", read("read") or "nothing")


def taken(command):
    """The job, once `takes.py` holds the foreground."""
    start([command])
    await_some("the foreground to be taken", lambda: read("taken"))
    say("while taken", f"{foreground()} in the foreground")


def once(name, what):
    """`what` once `out/<name>` is there, or how the job stopped or ended before."""
    return await_some(what, lambda: what if read(name) is not None else change(job[0]))


def keys(command):
    taken(command)
    with open("out/seen", "w"):
        pass
    say("after", f"{once('going_on', 'going on')}, {foreground()} in the foreground")
    type_keys(b"\x1a")
    say("^Z", changes("the job to stop"))
    os.tcsetpgrp(terminal, os.getpgrp())
    os.tcsetpgrp(terminal, group)
    os.killpg(group, signal.SIGCONT)
    type_keys(b"\x03")
    say("^C", changes("the job to end"))


def modes(command):
    taken(command)
    with open("out/seen", "w"):
        pass
    say("after", f"{once('reading', 'going on')}, {foreground()} in the foreground")
    say("the run", changes("the run to set the modes and exit"))
    say("set", "ok" if read("set") is not None else "no")


def killed(command):
    taken(command)
    say("after", f"{once('reading', 'going on')}, {foreground()} in the foreground")
    say("the program", read("ended"))
    type_keys(b"typed\n")
    say("the run", changes("the run to read the terminal and exit"))
    say("read", read("read") or "nothing")


def exits(command):
    script = '"$@"; echo "exited $?" > out/reading; read -r line; echo "$line" > out/read'
    taken(["sh", "-c", script, "sh", *command])
    with open("out/seen", "w"):
        pass
    after = once("reading", "going on")
    say("after", f"{after}, {foreground()} in the foreground")
    say("the run", (read("reading") or "").strip())
    type_keys(b"typed\n")
    say("the script", changes("the script to read the terminal and exit"))
    say("read", (read("read") or "nothing").strip())


def background(command):
    start([command], background=True)
    say("after", f"{once('going_on', 'going on')}, {foreground()} in the foreground")
    say("inherited", read("inherited"))
    os.killpg(group, signal.SIGINT)
    say("SIGINT", changes("the job to end"))
    say("then", f"{foreground()} in the foreground")


def background_takes(command):
    start([command], background=True)
    await_some("the foreground to be taken", lambda: read("taken"))
    say("while taken", f"{foreground()} in the foreground")
    with open("out/seen", "w"):
        pass
    say("after", f"{once('going_on', 'going on')}, {foreground()} in the foreground")


def moved(command):
    start([command])
    await_some("the program to start", lambda: read("started"))
    type_keys(b"\x1a")
    say("^Z", changes("the job to stop"))
    os.tcsetpgrp(terminal, os.getpgrp())
    os.killpg(group, signal.SIGCONT)
    with open("out/take", "w"):
        pass
    await_some("the foreground to be taken", lambda: read("taken"))
    say("while taken", f"{foreground()} in the foreground")
    with open("out/seen", "w"):
        pass
    say("after", f"{once('going_on', 'going on')}, {foreground()} in the foreground")


def reads_itself(command):
    start([command], background=True)
    say("in the background", changes("the job to read the terminal"))
    os.tcsetpgrp(terminal, group)
    os.killpg(group, signal.SIGCONT)
    type_keys(b"typed\n")
    once("read", "the run to read the terminal")
    # written whole by one call, but made before it
    await_some("the line", lambda: read("read") or None)
    say("read", read("read").strip())
    type_keys(b"\x03")
    say("^C", changes("the job to end"))


def end():
    """Ends what the case left running, which is nothing once it passes."""
    try:
        # its programs end once there's nothing to answer
        os.remove("out/asked")
    except FileNotFoundError:
        pass
    # the run kills what leads a group of its own as SIGTERM ends it
    for number in [signal.SIGTERM, signal.SIGKILL]:
        if not job:
            break
        os.killpg(group, number)
        os.killpg(group, signal.SIGCONT)
        try:
            while job:
                await_some("the job to end", lambda: change(job[0]))
        except Late:
            pass


case, command = sys.argv[1], sys.argv[2:]
try:
    if case == "alone":
        control_job([command])
    elif case == "piped":
        control_job([command, ["cat"]])
    else:
        {
            "hand_back": hand_back,
            "keys": keys,
            "modes": modes,
            "killed": killed,
            "exits": exits,
            "background": background,
            "background_takes": background_takes,
            "moved": moved,
            "reads_itself": reads_itself,
        }[case](command)
except Late as late:
    say("waited too long for", late)
finally:
    end()
    show(0)
    sys.stderr.write(shown.decode(errors="replace").replace("\r\n", "\n"))
