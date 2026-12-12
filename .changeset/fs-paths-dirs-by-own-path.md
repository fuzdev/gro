---
'@fuzdev/gro': minor
---

**breaking** feat: an `FsPaths` opens a directory it acts in by its own real path with `fs.open_dir`, inside the project too, the project directory itself still `project`, so on gro a directory a narrow flag grants, like `--allow-write=out`, is written through `open_dir_path`, `search_path`, `copy_path`, `empty_dir_path`, and `remove_path`; `open_dir_path` returns `Promise<FsDir | null>`, the directory's handle, in place of an `FsOpenedPath`, `null` for a missing directory inside the project too, and throws `not_a_directory` for a file or a path beneath one; `copy_path` runs beneath the nearest common directory wherever both paths are; `remove_path` opens the parent as `open_dir_path` does, throwing `not_found` for a missing parent unless `missing_ok`; `open_path` is unchanged
