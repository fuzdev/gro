"""Runs a command on a pseudo-terminal, and exits with its code.

Its first argument names the streams the terminal is on, `stdout`, `stderr`, or `both`, and the
rest are the command. What reaches the terminal goes to this program's stdout, byte for byte but
for the line breaks the terminal writes as CRLF, and a stream the terminal isn't on is this
program's stderr. Once the terminal shows what the variable `INTERRUPT_AT` holds, when it's set,
Ctrl-C is typed at it, once.
"""

import os
import pty
import sys

on, command = sys.argv[1], sys.argv[2:]
interrupt_at = os.environ.pop("INTERRUPT_AT", "").encode()
kept = os.dup(2)
pid, fd = pty.fork()
if pid == 0:
    for stream, name in ((1, "stdout"), (2, "stderr")):
        if on not in (name, "both"):
            os.dup2(kept, stream)
    os.close(kept)
    os.execvp(command[0], command)
read = b""
while True:
    try:
        chunk = os.read(fd, 65536)
    except OSError:
        break
    if not chunk:
        break
    read += chunk
    if interrupt_at and interrupt_at in read:
        os.write(fd, b"\x03")
        interrupt_at = b""
_, status = os.waitpid(pid, 0)
sys.stdout.buffer.write(read.replace(b"\r\n", b"\n"))
sys.stdout.flush()
sys.exit(os.waitstatus_to_exitcode(status))
