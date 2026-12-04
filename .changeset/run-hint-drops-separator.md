---
'@fuzdev/gro': patch
---

fix: on the Node gro, the hint for `gro run --x 3 -- a.js` is `gro run a.js --x 3`, dropping the `--` before the script's path, which the script would have received as an arg
