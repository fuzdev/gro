"""A program that reads a line of the terminal, in the run's process group,
making `out/reading` first and writing the line to `out/read`.
"""

import os
import signal

signal.alarm(120)
with open("out/reading", "w"):
    pass
line = os.read(0, 100).decode()
with open("out/read", "w") as file:
    file.write(line.strip())
