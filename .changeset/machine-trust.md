---
'@fuzdev/gro': minor
---

**breaking** feat: on gro, a boxed run that would read a directory outside the project, like a linked package or another checkout's `node_modules`, is refused, exit 2, naming each, until this machine trusts it for the project
- `gro trust` trusts them, `gro untrust` drops them, and `gro policy` lists them
- they're kept in `$XDG_STATE_HOME/gro/trust.json` (else `~/.local/state/gro`), and a run whose write grants would reach that store is refused
