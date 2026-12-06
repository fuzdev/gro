---
'@fuzdev/gro': patch
---

fix: on gro, no command's closure holds the install role (`npm_cli`), so a boxed `gro sync` can no longer start npm from its config or genfiles unless `--allow-run=npm` grants it; a command that installs, like `gro sync --install` or `gro check --install`, still runs on the Node gro, as before
