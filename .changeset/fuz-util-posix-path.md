---
'@fuzdev/gro': minor
---

feat: the library imports its `posix_*` path functions and `to_file_url` from `@fuzdev/fuz_util/path.ts`

**breaking** the `@fuzdev/fuz_util` peer floor is `>=0.84.0`, so a project upgrades fuz_util along with Gro. On the binary, the embedded library's import of `@fuzdev/fuz_util` is held to that range: a project on an older version is refused, naming the version it installs and `npm i -D '@fuzdev/fuz_util@>=0.84.0'`. On Node, an older fuz_util fails to load the library with a missing-export `SyntaxError`, after npm's peer warning at install.
