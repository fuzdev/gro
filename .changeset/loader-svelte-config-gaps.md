---
'@fuzdev/gro': patch
---

fix: three gaps in how the Node loader loads Svelte and SvelteKit modules:

- the `experimental` compiler options, like `async`, apply to `.svelte.ts` modules, not only components
- an env var declared with a name SvelteKit reserves, like `delete`, is refused by name, where importing `$app/env/public` or `$app/env/private` failed with a `SyntaxError` in generated code
- an error from a preprocessor or the Vite config whose `message` or `stack` isn't a string, or can't be read, is reported at once, where the load waited 60 seconds and blamed the preprocessor for never settling
