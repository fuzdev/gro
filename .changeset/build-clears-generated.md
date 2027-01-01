---
'@fuzdev/gro': patch
---

fix: `gro build` deletes `.svelte-kit/generated/build` before it runs `vite build`, so a file left beside the modules SvelteKit generates can't ship

- a `.svelte-kit` or `.svelte-kit/generated` that's a symlink now fails the build
