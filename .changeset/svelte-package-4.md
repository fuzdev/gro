---
'@fuzdev/gro': minor
---

**breaking** feat: require `@sveltejs/package` 4, which writes modules, components, and assets to `dist/src/` and type declarations to `dist/types/`

- the generated `exports` point there, with a component's types at `dist/types/*.d.svelte.ts`. A `.json` module is copied to both. Run `gro sync` after upgrading
- rename a path into `dist` by hand, as `bin` and a package's task path have: `dist/foo.js` is `dist/src/foo.js`
- Gro's own CLI is `dist/src/gro.js`
- `svelte-package` 4 runs no preprocessor, so a component ships as written, `<script lang="ts">` included
- `gro build` fails with an older `@sveltejs/package` installed, naming the install command
- `gro build` no longer rewrites `.ts` imports, which `svelte-package` does now in `dist/src/`; the declarations keep them, as TypeScript resolves them. `dist_rewrite_imports.ts`, `to_forwarded_flag_value` and `SVELTE_SCRIPT_MATCHER` are gone
