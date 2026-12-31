---
'@fuzdev/gro': minor
---

feat: gro runs `net`, granted by `--allow-net=<hosts>`

- `gro run --allow-net=example.com,localhost:3000 x.ts` grants the project's modules `@fuzdev/gro/net.ts`, which gro refused to import, with those hosts, each for any port or with its own: a host alone, `'*.example.com'` for every name under `example.com`, or `'*'` for every host at a public address
- Gro's commands take the flag for the project code they run, like a genfile under `gro gen`
- in gro's box, the flag beside a grant of a program, or in a project whose root is `/`, is refused on a machine that can't make the run its own process list
- the Node gro takes the flag like the other grant flags, warning that it has no effect, where it was a usage error
