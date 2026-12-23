---
'@fuzdev/gro': patch
---

fix: the help of `gro changeset`, `check`, `clean`, `commit`, `deploy`, `gen`, `release`, `run`, `test`, and `typecheck` says what their args do, like `gro deploy --force`, which allows another target branch and isn't what overwrites it, and `gro test --dir`, the directory searched for tests
