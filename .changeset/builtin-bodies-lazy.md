---
'@fuzdev/gro': patch
---

fix: each builtin with no grants (`build`, `changeset`, `commit`, `deploy`, `dev`, `publish`, `reinstall`, `run`, `upgrade`) imports its body only when it runs, so importing its task module loads its `Args` and summary and no `node:` builtin or host module, and `@fuzdev/gro/deploy.task.ts` no longer reads the working directory when it loads; `deploy.task.ts` exports its default branches as `DEPLOY_SOURCE_BRANCH` and `DEPLOY_TARGET_BRANCH`
