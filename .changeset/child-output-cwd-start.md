---
'@fuzdev/gro': patch
---

fix: `map_child_process_output_cwd`, which `gro typecheck` prints svelte-check's output through, replaces `cwd` only where a path starts, so with a `cwd` of `/app` it leaves `/usr/src/app/a.ts`, `node_modules/app/a.ts`, and `file:///app/a.ts` alone, where it printed `/usr/src./a.ts`
