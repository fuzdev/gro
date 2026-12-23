---
'@fuzdev/gro': patch
---

fix: `load_from_env` reads only a key's own value, never `Object.prototype`'s, and `resolve_env_vars` says `Invalid value` for a validator that throws an error with no message
