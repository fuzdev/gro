---
'@fuzdev/gro': patch
---

fix: the loader loads a `type: 'json'` import of a package's file, like `svelte-docinfo/package.json` or a package importing its own JSON, which it refused with `ERR_IMPORT_ATTRIBUTE_MISSING`; `library_load.ts` imports `svelte-docinfo/package.json` this way, so it needs this loader or none
