---
'@fuzdev/gro': minor
---

fix: `gro publish --no-sync` with an install warns that it ignores the sync option, as `gro build` and `gro dev` do, where it said it ran sync for install only

**breaking** `BuildCacheMetadataOptions`, whose `build_dirs` no caller passed, is removed, and `create_build_cache_metadata` takes `BuildCacheKeyOptions` and always discovers the output directories
