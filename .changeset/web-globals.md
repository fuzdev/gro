---
'@fuzdev/gro': minor
---

feat: gro has `Headers`, `Request`, `Response`, and `FormData` as globals, with no grant

- `structuredClone` is gro's own: a `URL`, `Headers`, or `Response` in the value is refused as on Node, where it cloned as `{}`
