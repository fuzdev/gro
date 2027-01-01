---
'@fuzdev/gro': patch
---

fix: `gro publish` stops when GitHub answers a used-up rate limit with a 403, as it does on a 429, where it went on and wrote commit links in the changelog in place of pull request links

- `github_fetch_commit_prs` and `update_changelog` throw on a 403 whose `x-ratelimit-remaining` is `0`; any other 403 still links the commit
