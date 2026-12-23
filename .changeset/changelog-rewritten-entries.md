---
'@fuzdev/gro': patch
---

fix: `update_changelog` leaves the entries it already rewrote, where a later `gro publish` took one beginning with a word like `refactor:` for a commit's and replaced the word with a broken link
