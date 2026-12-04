---
'@fuzdev/gro': patch
---

fix: `gro upgrade` installs a dependency declared by a protocol, a path, or `user/repo` (`file:../x`, `link:`, `workspace:`, a git URL, `github:`, an `npm:` alias) as declared, where it installed `@latest` or a tag read from the text (`file:../fuz-util` as the tag `util`)
