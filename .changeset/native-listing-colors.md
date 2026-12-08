---
'@fuzdev/gro': patch
---

fix: on gro, the natively answered `gro` and `gro -v` color as the console decides for both streams, plain when piped or under `NO_COLOR` and colored under `FORCE_COLOR=1` or on a terminal, where they colored the logger's label always; colored, they print the bytes Gro's CLI prints, the builtins' names cyan and the usage headings gray
