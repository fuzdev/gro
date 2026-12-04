---
'@fuzdev/gro': patch
---

fix: `print_command_args`, the `[running command]` log line before a CLI runs, quotes each arg as a shell reads it back and escapes control characters, so `git commit -m 'a b'` prints as it would be typed, and it takes a `ReadonlyArray`
