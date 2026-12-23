---
'@fuzdev/gro': patch
---

fix: git reads that some repos and configs broke: `git_current_branch_name` returns `main`, not `heads/main`, when a tag is named `main` too; `git_head_subject` leaves out the signature status `log.showSignature` adds, so `gro publish` resumes; `git_current_branch_first_commit_hash` returns one of several roots, the last git lists, not all of them, and works beside a file named `HEAD`; and `git_check_setting_pull_rebase`, which `gro deploy` checks, accepts every spelling git reads as true, like `yes`, and a value from an included file
