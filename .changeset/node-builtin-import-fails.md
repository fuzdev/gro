---
'@fuzdev/gro': minor
---

feat: on gro, an `import()` of a Node built-in, by a `node:` specifier, a bare name Node resolves as one like `fs`, or a `#` specifier the `"imports"` map to such a bare name, fails the run even when the program catches it, in the project's code or a package's, and is listed like any refusal by rule, so a run that probed for Node and branched on the refusal exits 1 where it exited 0; so does such an import in a module an `import()` loads, a genfile's or a config's included. `import.meta.resolve`, which imports nothing, still doesn't fail a run. It guards against careless code, not code that means to detect Node unrecorded, as `typeof process` does ([run](https://github.com/fuzdev/gro/blob/main/src/docs/run.md#errors-and-exit-codes))
