---
'@fuzdev/gro': minor
---

feat: `crypto.getRandomValues` and `crypto.randomUUID` on gro's runtime, from the operating system's random source with no grant, as `Math.random` needs none; `gro eval` refuses both, as it refuses `Math.random`
