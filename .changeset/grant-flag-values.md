---
'@fuzdev/gro': patch
---

fix: the warning that grant flags have no effect names each flag once, without its value, where it printed each value whole

- a refusal of a misplaced or misspelled `--allow-net` prints its list as `…`, in the command line it gives too, like `gro task --allow-read=. --allow-net=… src/x.task.ts`, since a URL typed there can hold a credential; every other flag still prints as typed
- a misplaced grant flag that takes a list and has no `=`, like `gro --allow-read . run x.ts`, is told it takes one after `=`, where the hint on its place printed the arg after it, often the list, as part of the command
