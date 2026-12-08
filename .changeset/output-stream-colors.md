---
'@fuzdev/gro': minor
---

feat: `ProcessOutput` gains `colors`, whether output to the stream is colored. On gro it's the console's own decision for the stream, fixed when the run starts. On the Node gro it's the same rule (`FORCE_COLOR`, then `NO_COLOR`, `NODE_DISABLE_COLORS`, `CLAUDECODE`, or `TERM=dumb`, then whether the stream is a terminal), its variables read once, on the first read of `colors`, and Node's own console can color differently. A `gro run` script can color its output as the console does without granting the color variables, and a hand-written `ProcessOutput`, like a test's mock, needs the member
