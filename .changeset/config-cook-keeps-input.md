---
'@fuzdev/gro': patch
---

fix: `cook_gro_config` leaves the config it's given alone, where it deleted `build_cache_config` from it, so a frozen `gro.config.ts` export works, which failed every command, and a config cooked twice keeps its hash
