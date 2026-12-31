"""A program that writes what it was started holding above its three streams to
`out/inherited`.
"""

import os

held = []
for name in os.listdir("/proc/self/fd"):
    if int(name) > 2:
        try:
            held.append(os.readlink(f"/proc/self/fd/{name}"))
        except FileNotFoundError:
            # the listing's own
            pass
with open("out/inherited.new", "w") as file:
    file.write(", ".join(held) or "nothing")
os.rename("out/inherited.new", "out/inherited")
