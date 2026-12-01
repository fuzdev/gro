---
'@fuzdev/gro': patch
---

fix: `gro upgrade` resolves `--node_modules_path` and `--lockfile_path` before it pulls or deletes anything, so a refusal leaves the checkout as it was, where it pulled and deleted first; it checks `--only` against `package.json` as the pull leaves it, before deleting anything, where it deleted first; `--only a --only a` upgrades `a`, where it failed with `Some deps to upgrade were not found: ` and no name
