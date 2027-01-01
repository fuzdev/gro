---
'@fuzdev/gro': patch
---

fix: the Node loader and the env shims handle four cases they got wrong:

- a relative `--import` after the loader's own resolves from the working directory, where it resolved from the directory above
- an `--import` preload after the loader's that ends the loader's worker, by throwing or exiting, fails the load at once with its error as the `cause`, where the load waited 60 seconds and blamed a preprocessor
- `src/env/index.js` and `src/env/index.ts` win over `src/env.js` and `src/env.ts` when both are there, as in SvelteKit
- an env var can be named like one of the shim's own bindings, such as `__gro_env`, which made `$app/env/*` a syntax error
