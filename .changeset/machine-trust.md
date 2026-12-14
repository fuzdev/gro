---
'@fuzdev/gro': minor
---

**breaking** feat: on gro, a boxed run whose box would read a directory outside the project, a package linked into it or another checkout's `node_modules` it links, is refused, exit 2, naming each, until this machine trusts it for the project with `gro trust`, kept in `$XDG_STATE_HOME/gro/trust.json` (else `~/.local/state/gro`); `gro untrust` drops them, `gro policy` lists them, and a run whose write grants would reach the store is refused
