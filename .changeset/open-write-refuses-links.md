---
'@fuzdev/gro': minor
---

feat: `open_write` refuses a final symlink unless `follow: true`

- it followed one by default, so opening a path that was a link emptied the file it pointed at
- pass `follow: true` to write through a link on purpose
- an open refused for a symlink says so in its `cause`, where it named a symlink loop
