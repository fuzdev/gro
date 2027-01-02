---
'@fuzdev/gro': minor
---

**breaking** feat: `write`, `open_write`, and `copy` refuse a final symlink unless `follow: true`

- each followed one by default, so writing a path that was a link replaced what the file it pointed at held
- pass `follow: true` to write through a link on purpose; on `copy` it's the link at `to`, and one at `from` is still followed
- a refusal says so in its `cause`, where an open with `follow: false` named a symlink loop
- `create_new` and `atomic` never followed one, and still don't
