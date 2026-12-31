"""What a program of the run's does to the terminal on its streams
(`tests/escape/mounts.rs`), each printed on stderr, a terminal in every layout
of `terminal.py`, as `probe: <prefix>.<name> <outcome>`, the prefix its
argument: each stream's mode and times changed, by its descriptor and by its
link in `/proc`, to a mode that opens the terminal to no one else, and the
terminal set exclusive by it; how each was opened; and then what a program does
with its terminal.
"""

import errno
import fcntl
import os
import signal
import sys
import termios
import tty

ACCESS = {os.O_RDONLY: "reads", os.O_WRONLY: "writes", os.O_RDWR: "both"}


def say(name, outcome):
    os.write(2, f"probe: {sys.argv[1]}.{name} {outcome}\n".encode())


def probe(name, act):
    try:
        act()
        say(name, "ok")
    except OSError as error:
        say(name, errno.errorcode[error.errno])
    except termios.error as error:
        say(name, errno.errorcode[error.args[0]])


for fd in (0, 1, 2):
    probe(f"{fd}_moded", lambda: os.fchmod(fd, 0o600))
    probe(f"{fd}_retimed", lambda: os.utime(fd, (1, 1)))
    probe(f"{fd}_link_moded", lambda: os.chmod(f"/proc/self/fd/{fd}", 0o600))
    probe(f"{fd}_exclusive", lambda: fcntl.ioctl(fd, termios.TIOCEXCL))
    flags = fcntl.fcntl(fd, fcntl.F_GETFL)
    waits = "non_blocking" if flags & os.O_NONBLOCK else "blocking"
    say(f"{fd}_opened", f"{ACCESS[flags & os.O_ACCMODE]}_{waits}")

os.write(2, b"ready\n")
line = b""
while not line.endswith(b"\n"):
    byte = os.read(0, 1)
    if not byte:
        break
    line += byte
say("read", line.decode().strip())
os.write(1, b"written\n")


def raw():
    before = termios.tcgetattr(2)
    tty.setraw(2)
    assert not termios.tcgetattr(2)[3] & termios.ICANON
    termios.tcsetattr(2, termios.TCSADRAIN, before)
    assert termios.tcgetattr(2)[3] & termios.ICANON


owner = os.tcgetpgrp(2)


def foreground():
    signal.signal(signal.SIGTTOU, signal.SIG_IGN)
    os.setpgid(0, 0)
    os.tcsetpgrp(2, os.getpgrp())
    assert os.tcgetpgrp(2) == os.getpgrp() != owner


def handed_back():
    os.tcsetpgrp(2, owner)
    assert os.tcgetpgrp(2) == owner


probe("raw", raw)
probe("foreground", foreground)
probe("handed_back", handed_back)
probe("named", lambda: os.ttyname(2))
# seen by the launcher where this is still its own opening
fcntl.fcntl(2, fcntl.F_SETFL, fcntl.fcntl(2, fcntl.F_GETFL) | os.O_NONBLOCK)
