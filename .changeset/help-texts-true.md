---
'@fuzdev/gro': patch
---

docs: help texts and messages say what these do:

- `--no-sync` of `gro build`, `dev`, `publish`, `release`, and `deploy` is ignored unless the install is off
- `gro deploy --no-pull` skips pulling the source branch, and `--dangerous` allows `main` or `master` as the target branch along with `--force`
- `gro build --allow_dirty` warns instead of failing when the build dirties the workspace
- `gro clean --build_dist` keeps `.gro/`, and `--sveltekit` deletes `build/` and `dist/` too
- `gro reinstall` takes the latest deps the ranges allow
- `gro upgrade` refuses a path to delete that is the project itself, and says so
- `gro check` on the Node gro says `gro.policy.json` wasn't diffed
