---
'@fuzdev/gro': patch
---

fix: on Node, `FsDir.copy` reads and writes a file itself, as on gro, no longer by Node's `copyFile`:

- a file it makes gets its owner and group as any new file does, and one it writes over keeps its own, where either took the source's when the process could set both
- no copy is setuid, setgid, or sticky at any point, where one could be until the copy ended
- a copy onto a mount that refuses permission bits, as a CIFS share can, fails `permission_denied`, as on gro, where Node ignored the refusal
- under Node's `--permission`, which disables `fchmod`, a copy fails `io_error`
- a copy that fails leaves the file at `to`, emptied or part written, or as it was when the process can't set its bits, where the file was removed
- a file that reports no size, like those in `/proc`, is copied with its contents, where the copy was empty
- a copy no longer shares its source's blocks on a filesystem that can (a reflink), so copying a large file there takes longer and its space
