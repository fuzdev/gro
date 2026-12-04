---
'@fuzdev/gro': patch
---

fix: on the Node gro, `gro run` with no file, or with only `--`, is a usage error, `a file to run is required: gro run <file> [<args...>]`, exit 2, as on gro, where it logged its usage and exited 0
