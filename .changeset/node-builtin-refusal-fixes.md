---
'@fuzdev/gro': patch
---

fix: on gro, a `#` specifier the `"imports"` map to a Node built-in's bare name, like `"#fs": "fs"`, is refused as the built-in is, its fix naming Gro's host module for it (`@fuzdev/gro/fs.ts`) where it named the built-in, which is refused too, and a failed command's hint names the Node gro after it; a `node:` specifier naming no built-in gro knows of, like `node:nonexistent`, is refused saying so, with no hint; and a caught `import()` of an `"exports"` or `"imports"` target that names nothing, like `"x.js"` in `"exports"` or `".x"` in `"imports"`, or isn't a target at all, like a number, which Node refuses too, no longer fails the run ([run](https://github.com/fuzdev/gro/blob/main/src/docs/run.md#errors-and-exit-codes))
