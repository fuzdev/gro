---
'@fuzdev/gro': patch
---

perf: the default config loads the plugins only when `gro dev` or a build creates them, so every other command in a project whose config doesn't import them starts without loading them, and a plugin module that fails to load fails only those
