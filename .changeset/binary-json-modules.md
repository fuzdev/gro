---
'@fuzdev/gro': minor
---

feat: on gro, a `.json` file imported `with {type: 'json'}` loads as a JSON module, its one export the `default` V8's JSON parse makes, through the same resolution, file identity, size cap, and box as any module, by a static import and `import()` alike, in `gro run`, a command of Gro's, and `gro eval`, and `import.meta.resolve('./data.json')` returns its URL. A `.json` file imported with no `type` is refused naming `with {type: 'json'}`, a `type` of `'json'` on any other file is refused, where Node loads a `.ts` file as a TypeScript module, ignoring the type, and a JSON module that fails to parse is a `SyntaxError` led by its path, as Node's is. An entry in no project imports one only from a directory `--allow-read=` names, and `gro policy`'s census parses no `.json` file ([what loads](https://github.com/fuzdev/gro/blob/main/src/docs/run.md#what-loads))

**breaking** `gro eval`'s graph dump is version 3: a module's `format` can be `json`, and `graph_version` is `3`. A reader refuses a version it doesn't know, so fuz_eval refuses the dump until it reads version 3. In eval, a `.json` file imported with no `type`, which failed as a `resolve`, now fails as a `link`.
