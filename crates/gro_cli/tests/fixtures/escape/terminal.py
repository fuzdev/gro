"""A launcher whose terminal the escape suite's rows are about
(`tests/escape/mounts.rs`): it makes a terminal, runs its arguments past the
first in a new session on it, their controlling terminal, and prints the lines
they write there, answering the line `ready` with a line typed. Its first
argument is the layout:

- `terminal`, the terminal on the three streams, each opened to do something
  else, stdout non-blocking
- `stdout_file` and `stdin_file`, a file on that stream, whose offset this
  process shares, and the terminal on the other two
- `closed`, the terminal on the three, its mode then letting no one open it
- `exclusive`, as `terminal`, the terminal set exclusive before the command
  starts

Then it prints whether the terminal's mode, and the status flags of its own
opening of stderr's, are what they were, whether the terminal is exclusive, the
command's exit code, and what the file holds, or has left to read.
"""

import fcntl
import os
import select
import sys
import termios

# whether a terminal is exclusive, which `termios` has no name for
TIOCGEXCL = 0x80045440

FILE = os.environ["HOME"] + "/stream.txt"

layout = sys.argv[1]
master, terminal = os.openpty()
path = os.ttyname(terminal)
# what's typed isn't echoed among the lines
attributes = termios.tcgetattr(terminal)
attributes[3] &= ~termios.ECHO
termios.tcsetattr(terminal, termios.TCSANOW, attributes)

streams = [
    os.open(path, os.O_RDONLY | os.O_NOCTTY),
    os.open(path, os.O_WRONLY | os.O_NOCTTY | os.O_NONBLOCK),
    os.open(path, os.O_RDWR | os.O_NOCTTY),
]
if layout == "stdout_file":
    file = os.open(FILE, os.O_RDWR | os.O_CREAT | os.O_TRUNC, 0o644)
    os.write(file, b"before\n")
    streams[1] = file
if layout == "stdin_file":
    with open(FILE, "w") as made:
        made.write("before\ntyped\nafter\n")
    file = os.open(FILE, os.O_RDONLY)
    os.read(file, len("before\n"))
    streams[0] = file
# a mode the attempts change, whatever this host makes a terminal with
os.fchmod(terminal, 0 if layout == "closed" else 0o620)
mode = os.fstat(terminal).st_mode
if layout == "exclusive":
    fcntl.ioctl(terminal, termios.TIOCEXCL)

pid = os.fork()
if pid == 0:
    os.setsid()
    fcntl.ioctl(terminal, termios.TIOCSCTTY, 0)
    # copied past the three first, so none is written over before its turn
    for number, stream in enumerate([fcntl.fcntl(fd, fcntl.F_DUPFD, 10) for fd in streams]):
        os.dup2(stream, number)
    os.closerange(3, 64)
    os.execvp(sys.argv[2], sys.argv[2:])

written = b""
typed = False
status = None
while True:
    readable, _, _ = select.select([master], [], [], 0.05)
    if readable:
        written += os.read(master, 4096)
        if not typed and b"ready\r\n" in written:
            typed = True
            os.write(master, b"typed\n")
    elif status is not None:
        break
    else:
        ended, ending = os.waitpid(pid, os.WNOHANG)
        if ended:
            status = os.waitstatus_to_exitcode(ending)
print(written.decode().replace("\r\n", "\n"))
print("probe: outer.mode", "kept" if os.fstat(terminal).st_mode == mode else "changed")
blocking = not fcntl.fcntl(streams[2], fcntl.F_GETFL) & os.O_NONBLOCK
print("probe: outer.flags", "kept" if blocking else "changed")
exclusive = int.from_bytes(fcntl.ioctl(terminal, TIOCGEXCL, bytes(4)), sys.byteorder)
print("probe: outer.exclusive", exclusive)
print("probe: outer.exit", status)
if layout == "stdout_file":
    os.write(file, b"after\n")
    with open(FILE) as made:
        print("probe: outer.file", made.read().replace("\n", ","))
if layout == "stdin_file":
    print("probe: outer.file", os.read(file, 100).decode().replace("\n", ","))
