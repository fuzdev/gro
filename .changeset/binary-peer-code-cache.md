---
'@fuzdev/gro': patch
---

perf: gro carries V8's code cache of the files of Gro's peers that its embedded modules load (`@fuzdev/fuz_util`, `@fuzdev/fuz_schema`, `esm-env`), pinned by BLAKE3 in `src/peer_cache.json`, so a command of Gro's and a `gro run` that imports `@fuzdev/gro` load them without parsing or compiling them when the project's installed files are those bytes, each one the run loads once it has loaded Gro's library (one loaded before that compiles from source); another version or a changed file compiles from source as before, and a run that never loads Gro's library reads none of it. The binary grows by the cache, and building it reads `node_modules`, so a fresh checkout runs `npm ci` before `cargo xtask build`
