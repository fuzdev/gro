---
'@fuzdev/gro': minor
---

fix: every `npm install` Gro runs passes `--include=dev`, so no spelling of npm's production setting, like `NPM_CONFIG_OMIT=dev` or an npmrc's `omit=dev`, leaves out the devDependencies a build needs

- an `--omit=dev` forwarded with `gro upgrade -- npm --omit=dev` has no effect now, so run npm itself for an install without them
