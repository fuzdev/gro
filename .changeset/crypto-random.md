---
'@fuzdev/gro': minor
---

feat: on gro, `crypto.getRandomValues` and `crypto.randomUUID` come from the operating system's random source with no grant, as `Math.random` needs none; `gro eval` refuses both, as it refuses `Math.random`
