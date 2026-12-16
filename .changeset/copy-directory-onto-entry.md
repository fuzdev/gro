---
'@fuzdev/gro': patch
---

fix: on Node, `FsDir.copy` without `recursive` refuses what gro refuses before it touches the destination:

- a directory onto an existing entry fails `is_a_directory`, where it removed the file there, or the file a symlink there leads to, and made a dangling symlink's target
- a FIFO, a socket, or a device at either end fails `io_error`, where the copy waited on a FIFO and copied a device
- the file it makes or writes over gets the source's permission bits less setuid, setgid, and sticky, where it kept them wherever the kernel did, as for an empty file or a sticky one
