---
'@fuzdev/gro': patch
---

perf: `gro dev` starts without checking every file against every genfile

- each genfile still runs once at startup, and none is imported into the dev process until a file changes
- a genfile that fails to import or whose `inputs` are invalid is logged by `gro_plugin_gen` at the first change rather than at startup
