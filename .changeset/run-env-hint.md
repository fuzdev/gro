---
'@fuzdev/gro': patch
---

fix: on gro, the `--allow-run-env` hint never offers a glob covering cargo's registry tokens, like `CARGO_*`, and the refusal says which variables the glob covers pass with no flag, `CARGO_HOME` and `CARGO_TARGET_DIR`
