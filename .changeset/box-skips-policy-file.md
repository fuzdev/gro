---
'@fuzdev/gro': patch
---

fix: no boxed run writes the project's `gro.policy.json`: the run's kernel box gives it no rule under `gen`, `format`, `sync`, a task the policy file lists with `gen` or `format`, `--allow-write=.`, or `--allow-run-write=<program>:.`, finding it by its device and inode rather than its name, so a genfile, a listed task, or a tool can't change what the next run accepts or lists; the box's refusal says `(but .git, node_modules, the dot-entries, symlinks, hard-linked files, gro.policy.json)` of the entries it writes, and names `gro.policy.json` among what stays read-only where the project has one
