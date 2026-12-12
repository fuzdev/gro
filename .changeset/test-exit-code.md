---
'@fuzdev/gro': patch
---

fix: `gro test` exits with Vitest's exit code when Vitest fails, like `130` for a watch mode quit with Ctrl-C, where it exited `1`, and for Vitest killed by a signal `128` plus its number, as `gro run` does for its script; `to_spawn_result_exit_code` in `cli.ts` is that code for a `SpawnResult`
