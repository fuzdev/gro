# SvelteKit app plugin

Gro's [SvelteKit app plugin](/src/lib/gro_plugin_sveltekit_app.ts)
runs `vite dev` and `vite build` for SvelteKit projects.

```ts
// gro.config.ts
import type {CreateGroConfig} from '@fuzdev/gro';
import {gro_plugin_sveltekit_app} from '@fuzdev/gro/gro_plugin_sveltekit_app.ts';

const config: CreateGroConfig = async (cfg) => {
	cfg.plugins = async () => [
		// included in the default config when `@sveltejs/kit` is a dep or dev dep
		// (a peer dep doesn't count - it declares what a package works with, not what it is)
		gro_plugin_sveltekit_app(),
	];
	return cfg;
};

export default config;
```

In development (`gro dev`), spawns `vite dev`, and with `gro dev --no-watch` does nothing.

In production (`gro build`), deletes `.svelte-kit/generated/build`, then runs `vite build`, which generates it again.
SvelteKit rewrites only the files it generates there, so without this a file something else left beside them could ship in the build.

- A symlink at `.svelte-kit/generated/build` is removed, and what it leads to is kept.
  One at `.svelte-kit` or `.svelte-kit/generated` fails the build, since Gro doesn't follow it to remove files.
- With SvelteKit's `outDir` set to another directory, the modules there aren't deleted.
- `gro dev` deletes nothing, and neither does `vite build` run on its own.
