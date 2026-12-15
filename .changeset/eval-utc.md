---
'@fuzdev/gro': patch
---

fix: `gro eval` pins its time zone to UTC itself, whatever the host's `TZ` or `/etc/localtime`, where it refused any other
