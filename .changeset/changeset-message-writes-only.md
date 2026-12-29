---
'@fuzdev/gro': minor
---

**breaking** feat: `gro changeset "message"` writes the changeset and runs no git, where it staged it, and committed and pushed when everything else was staged

- stage, commit, and push it yourself, with the config a first run inits
- `gro changeset` with no message still stages `.changeset/` after its prompt, and on a first run no longer stages the config before it
- `gro changeset --origin` is removed, as it pushes nothing
