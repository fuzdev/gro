---
'@fuzdev/gro': minor
---

feat: gro runs `stdin`, which it refused to import

- `gro run` grants the project's own modules `@fuzdev/gro/stdin.ts`, as it does `stdout` and `stderr`
- a package needs the project's `gro.policy.json` to accept it: `"stdin": true`
- on gro, `gro check` now fails on a package that imports `stdin`, in what gro runs from the project, until its entry accepts it, where it printed that and went on
