---
'@fuzdev/gro': patch
---

feat: on gro, `gro policy` now diffs `gro.policy.json` against what gro runs in the project, before it lists the installed packages.

What gro runs is `gro.config.ts`, the genfiles under `src`, the listed tasks, and Gro's own `binary_main`, which every command runs. Each is walked as a command resolves it, through Gro's embedded library into the packages it reaches.

The diff tells what the project's own modules reach. It names each package and kind of grant that needs acceptance, with the chain of imports that reached it, and what the file accepts that nothing gro runs imports. It shows each entry that fails on gro, with the modules on the way printed as a tree and a short reason for each refusal, a missing or out-of-range peer of Gro's as one row. When nothing differs, one line says the file matches. What's refused only if an `import()` runs, and the `import()`s of a computed name, follow.

In the listing, a package it couldn't look for reads `(not found, because <reason>)`. A project with no `gro.policy.json` now says so, instead of saying the file accepts no package. The last line now reads `this lists what files import by name, a review signal; it doesn't see what a module is handed by a call or a re-export, what a computed import() or a patched intrinsic reaches, an unlisted task, or a file changed after it ran`. A refused import's message now says why no entry can name its package with "because" where it said "since".
