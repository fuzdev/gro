---
'@fuzdev/gro': patch
---

fix: `net` keeps a credential out of `narrow`'s errors, refuses an encoded `*`, and names a redirect it refuses:

- `net.narrow` no longer repeats a value that isn't a host, unless it's only a host with a `*` in it, where one like `https://user:secret@example.com` was printed whole
- `net.narrow` refuses a host that decodes to one holding a `*`, such as `%2a.example.com`, where it refused only a literal `*`
- a host or scheme `net.fetch` refuses on a redirect says so in the error's `cause`, like `a redirect leads to example.com:443, which isn't in this net's hosts`
