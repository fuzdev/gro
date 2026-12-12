---
'@fuzdev/gro': patch
---

fix: on gro, a run-env refusal names every variable a program's `pass_env` asks that `--allow-run-env=` doesn't forward, not only the first, and its hint names a glob whose prefix holds a letter or digit and ends in `_` (`CARGO_*`), single-quoted for a shell
