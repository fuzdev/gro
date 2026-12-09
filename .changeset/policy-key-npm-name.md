---
'@fuzdev/gro': patch
---

fix: `gro.policy.json` takes a package key only in npm's ASCII form, of letters (either case), digits, `.`, `_`, `~`, and `-`, each part starting with a letter or a digit, scoped or not, so a bidi control, a non-ASCII lookalike, or a blank filler can't make a key read as another; a file with any other key is refused, exit 2, `error: <path>: packages["<key>"] names no package: a key is a package's whole name in npm's ASCII form, of letters, digits, '.', '_', '~', and '-', each part starting with a letter or a digit, scoped or not`, and a copy installed under such a name is one no entry can name, in `gro policy`, `gro check`'s diff, and a run's link check
