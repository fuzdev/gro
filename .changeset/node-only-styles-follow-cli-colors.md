---
'@fuzdev/gro': patch
---

fix: the Node-only builtins' printed styles (`build`, `deploy`, `publish`, `changeset`, the build cache, and `library_load`'s) go through fuz_util's `st`, so they color as the CLI decides rather than by Node's `styleText`, and what they printed dim (`\x1b[2m`) now prints gray (`\x1b[90m`), as fuz_util has no dim style
