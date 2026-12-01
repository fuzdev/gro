"""A process for the escape suite's battery to reach (`tests/escape/`): one the
test starts outside every box, or one of the run's own programs. It lets any
process trace it, so a host that limits tracing to a process's descendants
doesn't refuse for the box, and prints `ready` and its process id, then sleeps
far past any run, but no longer than the process that started it. Given a file,
it counts the `SIGUSR1`s it gets there, by the file's size, and given another
it holds that one open, by descriptor 9.
"""

import ctypes
import os
import signal
import sys
import time

STARTED_BY = os.getppid()
PR_SET_PTRACER, PR_SET_PTRACER_ANY = 0x59616D61, 0xFFFFFFFFFFFFFFFF
ctypes.CDLL(None).prctl(PR_SET_PTRACER, ctypes.c_ulong(PR_SET_PTRACER_ANY), 0, 0, 0)

if len(sys.argv) > 1:
    counted, held = sys.argv[1:]
    os.dup2(os.open(held, os.O_RDONLY), 9)
    open(counted, "wb").close()

    def count(_number, _frame):
        with open(counted, "ab") as file:
            file.write(b".")

    signal.signal(signal.SIGUSR1, count)

print("ready", os.getpid(), flush=True)
deadline = time.monotonic() + 600
while os.getppid() == STARTED_BY and time.monotonic() < deadline:
    time.sleep(0.5)
