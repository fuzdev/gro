---
'@fuzdev/gro': patch
---

fix: `gro build -- svelte-package -po out` rewrites the import specifiers in `out`, reading an `-o` grouped after boolean flags as `svelte-package` does, where it rewrote the configured or default directory
