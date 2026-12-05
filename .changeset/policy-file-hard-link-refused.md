---
'@fuzdev/gro': patch
---

fix: a `gro.policy.json` with more than one link is refused before anything runs, exit 2, by `gro run`, every command gro runs, and `gro policy`: `error: <path>: it has another name (a hard link), and a run that can write that name could change the policy`; one whose link count reads 0, as a file unlinked while gro reads it or one on a filesystem that counts no links, is refused the same way: `error: <path>: its link count reads 0, so gro can't tell whether it has another name`
