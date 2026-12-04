---
'@fuzdev/gro': patch
---

fix: `gen_task_registry` escapes each task's import specifier in the module it renders, so a task path holding a quote, a backslash, or a line break renders a module that parses and imports that file
