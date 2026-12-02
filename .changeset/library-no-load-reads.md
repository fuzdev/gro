---
'@fuzdev/gro': minor
---

feat: loading the library modules the CLI reaches reads nothing of the process: the project root is a parameter, the CLI's from the cwd host module, and the CLI's listeners on the global `process` live in a Node-only internal module

**breaking** `paths.ts` no longer exports `paths`, `infer_paths`, or `IS_THIS_GRO`: build a project's `Paths` with `create_paths(cwd())` from the cwd host module, or `create_paths(fs_paths.project.path)`. These take the absolute project root as a new parameter: `print_path(path, root)` and `to_root_path(id, root)`, `cook_gro_config(raw, root)`, `load_task(id, name, root, import_module)`, `load_modules(files, validate, map, root, import_module, timings?)`, `load_genfiles(found, root, import_module, timings?)`, `run_gen(gen_modules, base, root, format_file?)`, `to_gen_result(origin_id, raw, root)`, `create_gen_context(base, origin_id, root)`, `should_trigger_gen(..., reported_invalid_inputs, root, import_module)`, and `normalize_gen_config` and `gen_inputs_match`, whose `root` had defaulted to the cwd. `create_empty_gro_config()` reads nothing of the process: its `watch.dir` is the relative `src/`, where it was absolute from the working directory, and `cook_gro_config` resolves it against the root, so a loaded config's is absolute as before.
