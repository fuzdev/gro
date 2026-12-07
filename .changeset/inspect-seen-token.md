---
'@fuzdev/gro': patch
---

fix: on gro's runtime, the console hands a value's inspection method (`Symbol.for('Deno.customInspect')` or `Symbol.for('Deno.privateCustomInspect')`) an opaque token for the objects enclosing the value, never the objects, and the console's color tables are read-only; a `seen` option that isn't a live token is ignored, so a method that reads `seen` as an array fails, and a program's `Deno.cwd` is no longer called
