---
'@fuzdev/gro': minor
---

feat: `print_path` escapes a path's control characters, line and paragraph separators, and format characters (Unicode's `Cc`, `Zl`, `Zp`, and `Cf`: the zero-width ones, the soft hyphen, the byte order mark, the bidirectional controls, the tags) as `\u{…}`, the set the binary's printer escapes, so a file name can't move the cursor, recolor a terminal, or hide itself through `gro gen`'s lines or any other path printed through `print_path`; the escaper is exported as `escape_controls` from `@fuzdev/gro/escape_controls.ts`
