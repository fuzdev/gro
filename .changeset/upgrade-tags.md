---
'@fuzdev/gro': patch
---

fix: `gro upgrade` keeps a dep declared by a tag, like `next`, on that tag, and reads a prerelease's tag from its words (`rc` in `19.0.0-rc-66855b96-20241106`); a hyphen range, like `1.2.3 - 2.3.4`, and a numeric prerelease go to `latest`, where it asked npm for a wrong version, and so does a range whose prerelease isn't in its first version, like `^1 || ^2.0.0-rc.1`
