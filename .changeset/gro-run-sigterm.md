---
'@fuzdev/gro': minor
---

**breaking** fix: on Node, a `SIGTERM` sent to the `gro run` command is passed to the script, and Gro waits for it and exits with its code, where it died by the signal at once, so a server that shuts down cleanly on one exits `0`
