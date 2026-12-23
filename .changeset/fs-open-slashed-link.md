---
'@fuzdev/gro': patch
---

fix: on Node, `open_read` with `follow: false`, and `open_write` with it and `create: false`, of a symlink named with a trailing `/` that leads out of the handle fail `outside_root`, as on gro, where they followed it and failed by what was there, `is_a_directory`, `not_a_directory`, or `not_found`
