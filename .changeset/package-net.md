---
'@fuzdev/gro': minor
---

feat: `gro.policy.json` accepts a package `net`, by host

- `"packages": {"some_client": {"net": {"hosts": ["api.example.com", "*.example.org"]}}}` lets the package import `@fuzdev/gro/net.ts` and reach the hosts that both its entry and the run's `--allow-net` hold, `*` included
- a host in the file is written only as gro reads it, so `A.test` or one in Unicode is refused, naming the plain form, and so is a name holding more than letters, digits, `.`, `-`, and `_`, where the flag takes them all
- `*` accepts every host at a public address: `localhost` or a private address is named in both
- on gro, `gro check` now fails on a package that imports `net`, in what gro runs from the project, until its entry accepts it, where it printed that and went on
- `gro policy` shows an accepted package's hosts and directories, like `some_client: fs (reads src; temp), net (api.example.com, *.example.org)`, where it showed `fs` alone
