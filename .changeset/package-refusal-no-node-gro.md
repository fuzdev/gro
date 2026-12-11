---
'@fuzdev/gro': patch
---

fix: on gro, a package's import of a host module refused under a command of Gro's no longer ends with `. Fix: run this on the Node gro (…)`, which suggested dropping all confinement to get past one refusal: the message ends with what `gro.policy.json` would have to accept; where no entry can name the package, but for a `node_modules` that couldn't be read, with a fix: `. Fix: hand the package what it needs from the project's code`, or for a package that isn't in the project root's `node_modules` by the name it was imported by, `. Fix: install it in the project root's node_modules and import it by that name first, or hand it what it needs from the project's code`; or, for a grant it can't accept for a package yet, like `env` or `spawn`, under every command and `gro run` alike, `can't accept 'env' for a package yet. Fix: hand the package what it needs from the project's code, or use a version of '<name>' that doesn't import it`
