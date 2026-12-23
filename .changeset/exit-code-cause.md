---
'@fuzdev/gro': patch
---

fix: an error uncaught outside any task with no `exit_code` of its own exits `1`, where one with a `cause` exited with the cause's code
