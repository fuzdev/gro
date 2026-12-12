---
'@fuzdev/gro': minor
---

**breaking** feat: a command of Gro's refuses an arg spelled as a grant flag (`-A` or starting `--allow-`) after the command word and before the first `--`, on the Node gro and gro alike, before the config loads: after a `gro task` path, where it was handed to the task as its own arg, and among a builtin's own args, which its `Args` refused without saying where the flag goes; the Node gro's `gro run` refuses one before its script path the same way; the refusal names the command with every grant flag right after the command word, like `` `--allow-env=HOME` is the command's own arg where it is, not a grant: grant flags go right after the command word, like `gro task --allow-env=HOME src/x.task.ts` ``; so before the first `--` the `--allow-` prefix is reserved for grant flags, and a task's own flag can't start with it (a snake_case `--allow_dirty` is the task's); `gro run`'s args after its script path, and everything from the first `--`, are unchanged
