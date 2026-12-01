---
'@fuzdev/gro': patch
---

fix: in Gro's own checkout, which installs no `@fuzdev/gro`, a command the binary leaves to Node (like `gro dev`, `gro publish`, or `gro task <path>`) runs the checkout's own build, `dist/invoke.js` with `dist/loader.js` registered, after a note naming it, instead of refusing with exit 2; with that build missing it's refused, exit 2, naming the missing file and `npm i` and `npm run bootstrap`
