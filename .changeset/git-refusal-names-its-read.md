---
'@fuzdev/gro': patch
---

fix: the kernel box's refusal of git's files says which of git's reads the file is in: the project's `.git`'s, the home config's, or a default home config (`~/.gitconfig`, `git/` in `~/.config` or `XDG_CONFIG_HOME`) that `GIT_CONFIG_GLOBAL` or `XDG_CONFIG_HOME` overrides, which a program reads when the variable doesn't reach it; a linked worktree's `commondir` that isn't a regular file is named as the file it is
