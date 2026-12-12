---
'@fuzdev/gro': patch
---

feat: on gro, a boxed run that a signal ends while a tool it started runs, or whose tool ends by Ctrl-C (a watch mode quit), prints one note that a boxed tool that looked stuck may have been waiting on the network or an unreadable directory, in place of nothing or the full walls note; a tool's real failure still gets the walls note
