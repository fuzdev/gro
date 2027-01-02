---
'@fuzdev/gro': minor
---

**breaking** feat: on gro, a run's box holds more

- where the machine allows user namespaces, every path a run doesn't write is read-only, its mode and times included, and a run that may start a program sees no process but its own
- there, a move between two directories granted apart fails with `EXDEV`, where a copy works
- a directory on stdin, stdout, or stderr is refused, exit 2
- on a terminal, the console escapes control characters but for newline, tab, and color, and `console.clear()` does nothing; `stdout.ts` and `stderr.ts` write raw
- the console prints `<redacted>` for what may be a credential, like a URL's password or an `authorization` header
