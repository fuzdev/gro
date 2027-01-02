---
'@fuzdev/gro': minor
---

feat: gro runs `watch`, which it refused to import

- `@fuzdev/gro/watch.ts` needs no grant on gro, so any package may import it: it watches only the fs handle it's passed
- on gro, a watcher reports one `rescan` of everything when the kernel dropped events, and a `rescan` of a directory holding a name that isn't UTF-8, with an `error` when it's a directory's
- a `rescan` for a directory that couldn't be watched has an `error`, an `FsError` saying why, on Node too: a program that ignores it may miss later changes there
- past the system's watch limit that error names `fs.inotify.max_user_watches`, since Linux's own text reads as a full disk
- on gro, an entry's consecutive `update`s not yet read arrive as one, and the iteration can throw `FsError` `io_error`
