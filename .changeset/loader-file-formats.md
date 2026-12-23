---
'@fuzdev/gro': minor
---

fix: the Node loader, which `gro run`, tasks, genfiles, and `register.js` load through, gives a file the format Node gives it and follows its symlinks as Node does, where it ran every file imported by a relative or absolute path as an ES module at the path as written:

- a `.json` file imported without `with {type: 'json'}` fails with `ERR_IMPORT_ATTRIBUTE_MISSING`, where its text ran as JS
- a `.cjs`, `.wasm`, or CommonJS `.cts` file loads, and so does a `.js` file that's CommonJS by its `package.json` or its code, all of which failed before
- ES module code fails in a `.cjs` or `.cts` file, however it's reached, and in a `.js` or extensionless file under `"type": "commonjs"`, in a linked workspace package too: name it `.mjs`, `.mts`, or `.ts`, or set `"type": "module"`
- a script with neither kind of syntax runs as CommonJS where Node says so, so not in strict mode
- an ES module `.js` file whose `package.json` has no `"type"` can print Node's `MODULE_TYPELESS_PACKAGE_JSON` warning: set `"type": "module"`
- an extension Node doesn't know, like `.jsx`, `.tsx`, or `.txt`, fails
- a file reached through a symlink is the file it leads to: its extension, its `import.meta.url`, its `package.json`, and what its relative, `#`, and package imports name are the real file's, and it's one module by either path; so a package it imports, `svelte` for a Svelte module included, has to be installed where the real file is
