---
'@fuzdev/gro': patch
---

fix: a failed `svelte-kit sync` says how it ended (`` `svelte-kit sync` failed: code 1 ``); `configure_colored_output_with_path_replacement`, which shortens the project's path in `gro typecheck`'s svelte-check output, maps whole lines, so a path split across two reads is shortened, replaces the path only where its last segment ends, so a sibling like `/a/proj2` is left alone, inserts the replacement as is, and shortens nothing for a project at `/`; `gro run`'s missing-file error and `gro clean`'s unlink warning print their paths' control characters escaped
