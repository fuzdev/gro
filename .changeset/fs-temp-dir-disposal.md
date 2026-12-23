---
'@fuzdev/gro': patch
---

fix: on Node, disposing of a `fs.temp_dir` that can't be removed rejects with an `FsError` naming the directory, as on gro, where it rejected with Node's own error
