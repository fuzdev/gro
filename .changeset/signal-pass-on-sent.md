---
'@fuzdev/gro': patch
---

feat: on gro, a `SIGINT` or `SIGHUP` a process sends a run, like a supervisor's `kill -INT` of gro alone, is passed on to the children in the run's own group, as a `SIGTERM` already was, so a tool like a watch mode no longer outlives it; the terminal's Ctrl-C or hangup, which reaches those children already, isn't passed on, so a tool never gets it twice; the Node gro, which can't tell the two apart, still passes neither on
