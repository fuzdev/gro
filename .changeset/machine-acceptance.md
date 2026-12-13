---
'@fuzdev/gro': minor
---

**breaking** feat: on gro, a boxed run whose box would read a directory outside the project, a package linked into it or another checkout's `node_modules` it links, is refused, exit 2, naming each, until this machine accepts it for the project with `gro policy accept`, kept in `$XDG_STATE_HOME/gro/accepted.json` (else `~/.local/state/gro`); `gro policy revoke` revokes them, `gro policy` lists them, and a run whose write grants would reach the store is refused
