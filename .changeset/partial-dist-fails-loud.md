---
'@fuzdev/gro': patch
---

fix: the global `gro` run in a checkout of `@fuzdev/gro` whose `dist/` holds `gro.js` but not a file it runs (`invoke.js` or `loader.js`), a build cut short, fails naming the missing file and the rebuild instead of silently running the global Gro's copy; a project not named `@fuzdev/gro` that installs no Gro runs the global one, never its own `dist/`, even with a `dist/gro.js`
