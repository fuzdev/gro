---
'@fuzdev/gro': patch
---

fix: `gro upgrade` keeps a dep declared by a tag, like `next`, on that tag, and reads a prerelease's tag from its words (`rc` in `19.0.0-rc-66855b96-20241106`); a hyphen range, a numeric prerelease, and a range whose prerelease isn't in its first version, like `^1 || ^2.0.0-rc.1`, go to `latest`, where it asked npm for a wrong version
