---
'@fuzdev/gro': minor
---

**breaking** feat: `gro changeset` runs no git, with a message or without one, and a message needs Changesets 3 or later

- stage, commit, and push what it writes yourself, the config a first run inits included: both forms staged it, and a message's committed and pushed too when everything else was staged
- a message is written by Changesets' own `add --message`, and an older Changesets is refused before anything is written; the prompt still runs on any version
- a message that's a number Changesets would change, like `007`, is refused
- `gro changeset --origin` is removed, as it pushes nothing
- cancelling the prompts of a first run's `changeset init` says no config was written, where it failed reading one
