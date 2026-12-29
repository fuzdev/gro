---
'@fuzdev/gro': patch
---

fix: the Node loader and `gro gen` handle two cases they got wrong:

- an error a preprocessor or the Svelte config throws crosses from the loader's worker when a value it holds clones only once, like one with a getter that answers differently each time, where posting it could fail
- `gro gen` takes a path as it is, where it also tried the path with `.gen.` added, so `gro gen src/foo` took a file named `src/foo.gen.` in place of the genfiles in `src/foo`
