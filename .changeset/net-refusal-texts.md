---
'@fuzdev/gro': patch
---

fix: `net` keeps a refused URL's credentials out of its errors, refuses an encoded `*`, and names a redirect it refuses:

- `net.narrow` no longer repeats a value that isn't a host, unless it's only a host with a `*` in it, where one like `https://user:secret@example.com` was printed whole
- `net.narrow` refuses a host that decodes to one holding a `*`, such as `%2a.example.com`, where it refused only a literal `*`
- `net.fetch` leaves the URL out of the error for a request's URL that's invalid or holds credentials, and for an invalid `referrer`, where Node's own error printed it whole; these have no `cause`
- a host or scheme `net.fetch` refuses on a redirect says so in the error's `cause`, like `a redirect leads to example.com:443, which isn't in this net's hosts`
- a response `net.fetch` followed a redirect to can be cloned when a library replaced the global `Response` before `net` loaded, as Hono's Node server does, where `clone` threw
