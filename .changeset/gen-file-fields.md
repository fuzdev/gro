---
'@fuzdev/gro': patch
---

fix: a genfile that returns a file whose `filename` isn't a string or `format` isn't a boolean fails with an error naming the genfile and the field, and so does a `filename` that names a directory, like `made/` or `..`, where a wrong `filename` failed with a bare `TypeError` or a filesystem error and a wrong `format` was taken as true or false; `filename: null`, which meant the default name, is refused too: leave it out
