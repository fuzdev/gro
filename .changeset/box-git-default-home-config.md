---
'@fuzdev/gro': patch
---

fix: when `GIT_CONFIG_GLOBAL` or `XDG_CONFIG_HOME` is set, gro's box also reads git's default home config, `~/.gitconfig` and `config`, `ignore`, and `attributes` in `~/.config/git` and `$XDG_CONFIG_HOME/git`, and what they include, so git granted to a run reads them as it does with neither variable set, where git failed on reading one (with `GIT_CONFIG_GLOBAL`, every command on `~/.gitconfig`); a default config the box can't read now refuses a run that may start git with either variable set too
