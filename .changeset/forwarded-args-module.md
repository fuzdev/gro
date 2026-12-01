---
'@fuzdev/gro': minor
---

feat: `@fuzdev/gro/forwarded_args.ts` holds the forwarded-args functions

**breaking** the forwarded-args functions moved from `task_args.ts` to the new `forwarded_args.ts`: `to_forwarded_argv`, `to_implicit_rest_args`, `to_unread_flag_sections`, `has_forwarded_flag`, `to_forwarded_flag_value`, `to_forwarded_args`, `merge_forwarded_args`, and `to_forwarded_args_by_command`. Import them from `@fuzdev/gro/forwarded_args.ts`; `task_args.ts` keeps `RUN_TASK_NAME`, `to_grant_flags`, `to_task_args`, `to_raw_rest_args`, and their types.
