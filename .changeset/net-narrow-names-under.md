---
'@fuzdev/gro': minor
---

feat: `net.narrow` takes `*.example.com`, every name under `example.com` at any depth and not `example.com` itself, on any port or with its own, and `*`, every host

- a handle narrowed to it narrows to a name under it, like `api.example.com`, or to a longer one, like `*.api.example.com`
- only a handle that holds every host narrows to `*`; on gro it reaches public addresses alone, and a local host is named beside it, like `['*', 'localhost:3000']`, where on Node it reaches local ones too
- any other `*` in a host is still refused, with a new message: `a '*' in a host stands alone, for every host at a public address, or is the whole first part of a name, like '*.example.com': a.*.com`
