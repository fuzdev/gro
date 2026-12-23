---
'@fuzdev/gro': patch
---

fix: `gro publish` reads the project after the checkout and the pull, and finds the `changeset` command after the install, not before, so a version bump that changes nothing is refused, a changelog the bump creates is always committed, and the project's own Changesets runs where the pull adds it; it resumes only a release commit whose tag is neither local nor on the remote, not one another machine finished; a project that isn't a library is refused after the checkout and the pull, and a missing `changeset` command after the install too
