---
'@fuzdev/gro': minor
---

feat: `print_path` escapes a path's control and bidirectional formatting characters as `\u{…}`, so a file name can't move the cursor or recolor a terminal through `gro gen`'s lines or any other path printed through `print_path`; the escaper is exported as `escape_controls` from `@fuzdev/gro/escape_controls.ts`
