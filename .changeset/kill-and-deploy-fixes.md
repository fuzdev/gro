---
'@fuzdev/gro': patch
---

fix: `child.kill()` and `gro deploy` handle three cases they got wrong:

- on Node, `child.kill()` returns `true` for a running child the OS refuses to signal, as on gro, where `false` said it had ended
- `gro deploy` deletes the local target branch it fetched when the clone after it fails, where it left the branch behind
- `gro deploy` escapes control characters in the ignored file names, paths, remote URLs, and git output it prints
