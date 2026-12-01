---
'@fuzdev/gro': patch
---

fix: on the Node gro, a `--` before `gro run`'s path ends Gro's flags and the arg after it is the path whatever it's named, as on gro: `gro run -- x.ts` runs `x.ts`, `gro run -- -a.js` runs the file `-a.js`, and `gro run -- a.js -- x` passes `-- x` to the script, where each printed the usage and exited 0; a flag before the `--` is refused with a hint that keeps the path after its `--`, like `` `gro run -- -a.js --x` ``
