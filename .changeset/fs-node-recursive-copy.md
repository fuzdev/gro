---
'@fuzdev/gro': patch
---

fix: on Node, `FsDir.copy` with `recursive` copies entry by entry as on gro, no longer by Node's `cp`:

- a file over a file is written in place, so a file held open sees it, where `cp` replaced it with a new one; so a file over a read-only file fails `permission_denied`, where `cp` replaced it, and a source that can't be read no longer removes the file at `to`
- a file onto a dangling symlink writes where the link leads, as without `recursive`, where `cp` replaced the link, and a directory onto one fails `already_exists`, where it failed `io_error`
- a dangling symlink is copied as the link over a symlink at `to`, where `cp` followed it and failed
- a FIFO, a socket, or a device at `to` fails `io_error`, where `cp` replaced it
- what the copy makes or writes over gets its source's permission bits less setuid, setgid, and sticky, a directory once its entries are in, where `cp` kept them on a directory, and on a file wherever the kernel did, as for an empty one
