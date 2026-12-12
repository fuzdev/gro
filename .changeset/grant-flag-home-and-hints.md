---
'@fuzdev/gro': patch
---

fix: on gro, a grant flag's directory or program name that is `~` or starts with `~/` is refused, exit 2, naming `$HOME`, where it resolved to a directory named `~`; under a task `gro.policy.json` lists, a refusal whose fix is the Node gro says to drop the task's entry, so `gro task` falls back to it, when the project has a Node gro; a refused write that would make a new entry at the project's top level in the run's box hints the box's rule; the walls note says a tool's failure may be its own; `gro --help` says what `gro policy` shows
