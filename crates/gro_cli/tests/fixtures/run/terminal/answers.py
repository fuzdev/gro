"""A program of `answers.js`'s that answers each question `shell.py` asks in
`out/asked`, in `out/<name>.answer`, its name its argument, and holds a lock on
`out/<name>.held` until it ends: by a signal, once there's no question, or by its
own alarm, past any case's deadline. What it leads, a process group, a session, or
nothing, it writes to `out/<name>.leads` first, never a number: a private list of
processes has none for a group or session from outside it.
"""

import fcntl
import os
import signal
import sys
import time

name = sys.argv[1]
signal.alarm(120)
# the terminal's interrupt ends it with no traceback, unless it was started
# ignoring it
if signal.getsignal(signal.SIGINT) != signal.SIG_IGN:
    signal.signal(signal.SIGINT, signal.SIG_DFL)
with open(f"out/{name}.leads", "w") as file:
    if os.getsid(0) == os.getpid():
        file.write("a session")
    elif os.getpgrp() == os.getpid():
        file.write("a group")
    else:
        file.write("nothing")
held = open(f"out/{name}.held", "w")
fcntl.flock(held, fcntl.LOCK_EX)
answered = None
while True:
    try:
        with open("out/asked") as file:
            asked = file.read()
    except FileNotFoundError:
        break
    if asked != answered:
        with open(f"out/{name}.answer", "w") as file:
            file.write(asked)
        answered = asked
    time.sleep(0.01)
