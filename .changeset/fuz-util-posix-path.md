---
'@fuzdev/gro': minor
---

feat: Gro's `@fuzdev/fuz_util` peer floor is `>=0.84.0`, whose `posix_*` path functions and `to_file_url` the library now imports

**breaking** a project upgrades fuz_util to 0.84.0 or later along with Gro. On the binary, the embedded library's import of `@fuzdev/fuz_util` is held to that range: a project on an older version is refused, naming the version it installs and `npm i -D '@fuzdev/fuz_util@>=0.84.0'`. On Node, an older fuz_util fails to load the library with a missing-export `SyntaxError`, and npm reports the peer conflict at install.
