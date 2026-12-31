"""A program that sets the terminal's modes, as `stty` does, in the run's process
group, making `out/reading` first and `out/set` once it has.
"""

import signal
import termios

signal.alarm(120)
with open("out/reading", "w"):
    pass
termios.tcsetattr(0, termios.TCSANOW, termios.tcgetattr(0))
with open("out/set", "w"):
    pass
