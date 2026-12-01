---
'@fuzdev/gro': patch
---

fix: `gro upgrade` checks `--only` against `package.json` and resolves `--node_modules_path` and `--lockfile_path` before it pulls or deletes anything, so a refusal leaves the checkout as it was, where it pulled and deleted first; after a pull it checks `--only` again against the pulled `package.json` before deleting; `--only a --only a` upgrades `a`, where it failed with `Some deps to upgrade were not found: ` and no name
