---
'@fuzdev/gro': patch
---

fix: the Node loader hands a `type: 'json'` import to Node as JSON, where it ran the text as code, so a file that isn't JSON is refused by name, a `__proto__` key is the object's own, and the object is the one `require` gives
