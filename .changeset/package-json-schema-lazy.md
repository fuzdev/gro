---
'@fuzdev/gro': minor
---

perf: `@fuzdev/gro/package_json.ts` loads fuz_util's `PackageJson` schema only when it validates a `package.json`, so a command that validates none doesn't load the schema's module; `package_json_to_exports` no longer validates the exports it builds, which `package_json_sync` validates with the rest of the file

**breaking** `package_json_serialize` returns a `Promise<string>`, rejecting where it threw when the object fails the schema
