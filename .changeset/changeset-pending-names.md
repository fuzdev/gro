---
'@fuzdev/gro': patch
---

fix: `gro publish` and `changeset_has_pending` count the changesets Changesets does: a symlinked one counts, and a hidden file, a `readme.md` in any case, `AGENTS.md`, `CLAUDE.md`, and `GEMINI.md` don't
