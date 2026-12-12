---
'@fuzdev/gro': patch
---

fix: on gro, the hint after an fs refusal the run grants says a handle keeps the grant it was opened with, as `fs.project` keeps the project's, and the hint after a symlink leaving its root says to open its target's directory by its own path with `fs.open_dir`, under a flag naming that directory; a package's says to accept the target's directory in the project and open it there
