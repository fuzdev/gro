---
'@fuzdev/gro': minor
---

**breaking** feat: add `child.net`, a `Net` for asking a server the child runs

- `SpawnChild` has a `net` that reaches `localhost`, `127.0.0.1`, and `[::1]` over `http:`, and no other host
- any server on the machine's loopback answers it, not the child's alone; in gro's box, only the run's own can
- **breaking** a hand-written `SpawnChild`, like a test's fake, needs a `net` too
