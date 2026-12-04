---
'@fuzdev/gro': patch
---

fix: `gro sync` counts an `exports` object of conditions with no subpath key, like `{"types": "./index.d.ts", "default": "./index.js"}`, as one export, the root's, logging `updated package.json exports with 1 total export` where it counted each condition
