---
'@fuzdev/gro': patch
---

fix: a `gro.policy.json` with more than one link is refused before anything runs, exit 2, by `gro run`, every command gro runs, and `gro policy`: `error: <path>: it has another name (a hard link), and a run that can write that name could change the policy`
