---
'@fuzdev/gro': patch
---

fix: on gro, `gro typecheck` and `gro check` no longer fail in a SvelteKit project whose svelte-check resolves the Vite config for a build

- SvelteKit's plugin then writes `.svelte-kit/types` and `.svelte-kit/generated/build`, which svelte-check's box refused and now lets it write
- `BuiltinToolDir` in `@fuzdev/gro/builtin_host.ts` gains `.svelte-kit/generated/build`
