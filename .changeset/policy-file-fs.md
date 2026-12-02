---
'@fuzdev/gro': minor
---

feat: on gro, a project's `gro.policy.json` accepts a package `fs`, an object naming the project's directories it reads and writes and whether it makes temporary directories (`{"packages": {"some_package": {"fs": {"read": ["src"], "write": ["src/generated"], "temp": true}}}}`), each write at or beneath a read; the package imports a namespace of its own whose handles reach only those directories, where the run reaches them, at what both allow, and act as the package wherever they go (a guardrail until the intrinsics are frozen), and a refusal names the package, with a hint naming the entry's JSON path, and the run's flag where the run lacks the grant too ([the policy file](https://github.com/fuzdev/gro/blob/main/src/docs/authority.md#the-policy-file))
