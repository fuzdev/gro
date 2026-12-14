---
'@fuzdev/gro': minor
---

**breaking** refactor: remove what nothing used
- `map_child_process_output`
- the `api_version` of `github_fetch_commit_prs`
- the `cwd` of `install_with_cache_healing` and its `NpmCommandRunner`
- the directory check of `resolve_input_files`, whose `search` must return only files
- the error for the old `gro/` prefix, so `gro gro/check` gets the one any path does
