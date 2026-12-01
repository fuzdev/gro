---
'@fuzdev/gro': patch
---

fix: in watch mode, `gro_plugin_gen` warns when it finds no `gro` to run, `` [gen] found no `gro` in `node_modules/.bin` or on `PATH`, so gen did not run for `` and the genfiles, and when the `gro gen` it spawns fails, `` [gen] `gro gen` for <genfiles> failed: code 1 ``, where a missing `gro` was silent and a failed run had no note of its own
