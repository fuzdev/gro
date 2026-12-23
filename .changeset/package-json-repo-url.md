---
'@fuzdev/gro': patch
---

fix: `package_json_parse_repo_url` and `GITHUB_REPO_MATCHER` read the owner and repo of a GitHub url with a path or `#` after the repo, as in a monorepo's `/tree/main/packages/x`, and match only the hosts `github.com` and `www.github.com`, where `notgithub.com` matched too, and `www.github.com/o/r` with no scheme no longer does
