---
'@fuzdev/gro': minor
---

fix: a `gro.config.ts` whose default export isn't a config object or a function refuses as a `TaskError` naming the file, like `` ./gro.config.ts's default export is undefined, expected a config object or a function returning one ``, and a function that returns no config object refuses as `` ./gro.config.ts's default export returned undefined, expected a config object ``, where they failed with an unexpected error's stack (a `TypeError` from inside the config's loading for the function); an array, exported or returned, is refused too

**breaking** `validate_gro_config_module` takes the project root as a third argument, `root`, and throws a `TaskError`
