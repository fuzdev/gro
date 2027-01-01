"""Runs a command on a pseudo-terminal, and exits with its code.

Its first argument names the streams the terminal is on, `stdout`, `stderr`, or `both`, and the
rest are the command. What reaches the terminal goes to this program's stdout, byte for byte but
for the line breaks the terminal writes as CRLF, and a stream the terminal isn't on is this
program's stderr.
"""

import os
import pty
import sys

on, command = sys.argv[1], sys.argv[2:]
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
_, status = os.waitpid(pid, 0)
sys.stdout.buffer.write(read.replace(b"\r\n", b"\n"))
sys.stdout.flush()
sys.exit(os.waitstatus_to_exitcode(status))
