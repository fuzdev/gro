"""A program that takes the terminal's foreground for a process group of its own
and hands it back to the group it took it from, as an interactive shell does,
writing how each went to `out/taken` and `out/handed_back`: `ok`, or the
error's name. Between the two it waits for `out/seen`.
"""

import errno
import os
import signal
import time

signal.alarm(120)
signal.signal(signal.SIGTTOU, signal.SIG_IGN)


def set_foreground(name, group):
    try:
        os.tcsetpgrp(0, group)
        outcome = "ok"
    except OSError as error:
        outcome = errno.errorcode[error.errno]
    # renamed into place, so it's read whole
    with open(f"out/{name}.new", "w") as file:
        file.write(outcome)
    os.rename(f"out/{name}.new", f"out/{name}")


before = os.tcgetpgrp(0)
os.setpgid(0, 0)
set_foreground("taken", os.getpgrp())
while not os.path.exists("out/seen"):
    time.sleep(0.01)
set_foreground("handed_back", before)
