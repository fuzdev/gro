---
'@fuzdev/gro': patch
---

fix: `gro build` takes only a directory named `build` or `dist` as build output, where a file of that name failed the build, or was deleted when the workspace had uncommitted changes, and `gro clean --sveltekit` leaves such a file too
