---
'@fuzdev/gro': patch
---

fix: a forwarded arg overrides the invoking task's in any spelling the task's `Args` gives it, so `-- gro foo -n b` replaces a direct `name`, where the direct arg won unless both were spelled alike; `merge_forwarded_args` takes the `Args` as an optional third argument
