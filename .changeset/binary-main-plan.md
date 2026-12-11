---
'@fuzdev/gro': minor
---

**breaking** feat: `binary_main`'s `BinaryMainDeps` takes the values gro reads or decides natively as one `plan: BinaryMainPlan` (`home`, `log_level`, `version`, `cli_name`, `command_line`, `node_command`, `vitest_module_cache`, `diffs_policy`, `listed_task`), which gro's generated entry writes as JSON, beside the host modules and `import_url`; an unset `home` or `log_level` is `null`, not `undefined`
