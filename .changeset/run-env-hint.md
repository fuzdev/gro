---
'@fuzdev/gro': patch
---

fix: on gro, the `--allow-run-env` hint no longer offers a glob covering cargo's registry tokens, like the `CARGO_*` that 0.243.0 hinted, so a script that took it should name the variables instead; the refusal says which variables the glob covers pass with no flag
