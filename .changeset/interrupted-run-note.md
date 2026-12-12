---
'@fuzdev/gro': patch
---

feat: on gro, a boxed run that a signal ends while a tool it started runs, or whose tool ends by Ctrl-C (a watch mode quit), prints one note that the tools ran in kernel boxes and one that looked stuck may have been waiting on a wall, in place of nothing or the full walls note; a tool's real failure still gets the walls note
