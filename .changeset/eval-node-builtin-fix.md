---
'@fuzdev/gro': patch
---

fix: in `gro eval`, a Node built-in's refusal no longer offers Gro's host module, which eval refuses, or the Node gro, which has no `eval`: a project's module is told `Fix: an eval's module imports neither a Node built-in nor a host module, so compute the value without 'node:fs'`, and a package's `Fix: use a version of '<pkg>' that doesn't import it`; the error's kind and exit code are unchanged
