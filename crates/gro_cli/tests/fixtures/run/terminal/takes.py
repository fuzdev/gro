"""A program that takes the terminal's foreground for a process group of its own
and hands it back to the group it took it from, as an interactive shell does,
writing how each went to `out/taken` and `out/handed_back`: `ok`, or the
error's name. Between the two it waits for `out/seen`, or with the argument
`holds` for as long as it's let. With `waits` it writes `out/started` first and
takes the foreground once `out/take` is there.
"""

import errno
import os
import signal
import sys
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


if "waits" in sys.argv:
    with open("out/started", "w"):
        pass
    while not os.path.exists("out/take"):
        time.sleep(0.01)
    # long enough for the job's other processes to have gone on too
    time.sleep(0.3)
before = os.tcgetpgrp(0)
os.setpgid(0, 0)
set_foreground("taken", os.getpgrp())
while "holds" in sys.argv or not os.path.exists("out/seen"):
    time.sleep(0.01)
set_foreground("handed_back", before)
