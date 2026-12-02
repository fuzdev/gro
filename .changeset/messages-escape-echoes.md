---
'@fuzdev/gro': minor
---

fix: more of gro's messages escape what the user gave or git read, printing each control or format character as its `\u{…}` escape: a task name or path that resolves to nothing, a directory `gro task` can't read, a grant flag, a glob, a git branch, tag, or remote, a deploy target, origin, or build directory, and an `--only` name `gro upgrade` can't find; and more quote each arg of a command they print as a shell reads it back: a forwarded `--help`, a failed `gro run`, `git push`, `git remote prune`, `git clone`, `git remote get-url` and `set-url`, `git checkout --orphan`, and `npm install`, and the path `gro upgrade` refuses to delete

**breaking** gro's git functions (`git_push`, `git_pull`, `git_fetch`, `git_checkout`, and the rest that take a branch or tag name) also refuse a name holding a C1 control, a line or paragraph separator, or a format character like U+202E, which git accepts and gro's printer escapes, the refusal naming the character class: `gro commit` and `gro changeset` commit but refuse to push from such a current branch, `gro publish` refuses such a `--branch`, and `gro deploy` such a `--source` or `--target`
