---
'@fuzdev/gro': patch
---

fix: when a task's boolean arg fails validation because the args parser took the arg after the flag as its value, as `gro format --check 'src/**/*.ts'` reads the pattern as `check`'s value, the issue adds `; a flag takes the arg after it as its value, so put --check after the task's other args`
