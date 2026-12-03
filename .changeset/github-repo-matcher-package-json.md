---
'@fuzdev/gro': minor
---

perf: `package_json.ts` no longer imports `github.ts`, so of Gro's commands only `publish`, and `release` through it, loads it and fuz_util's `fetch.ts`, for the changelog; and loading the config loads fuz_util's `json.ts`, `bytes.ts`, and `hex.ts` only when `gro build` hashes a `build_cache_config`

**breaking** `GITHUB_REPO_MATCHER` moved from `github.ts` to `package_json.ts`: import it from `@fuzdev/gro/package_json.ts`
