---
'@fuzdev/gro': patch
---

fix: the Node loader, the env shims, and the library build handle six cases they got wrong:

- a relative `--import` after the loader's own resolves from the working directory, where it resolved from the directory above
- an `--import` preload after the loader's that ends the loader's worker, by throwing or exiting, fails the load at once with its error as the `cause`, where the load waited 60 seconds and blamed a preprocessor
- `src/env/index.js` and `src/env/index.ts` win over `src/env.js` and `src/env.ts` when both are there, as in SvelteKit
- an env var can be named like one of the shim's own bindings, such as `__gro_env`, which made `$app/env/*` a syntax error
- `gro build` warns of a relative `.ts` import in a component's markup, like `{#await import('./x.ts')}`, which it ships as written
- an import inside a `<Script>` component is left alone when the file doesn't parse, where it was read as a `<script>` block's
