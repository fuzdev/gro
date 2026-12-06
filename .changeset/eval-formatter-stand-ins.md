---
'@fuzdev/gro': patch
---

fix: in `gro eval`, the stand-ins for `Intl.DateTimeFormat.prototype.format`'s getter, the function it returns, and `formatToParts` have the originals' name, length, and constructibility: methods with no `prototype` that can't be constructed
