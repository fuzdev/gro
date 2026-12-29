---
'@fuzdev/gro': patch
---

fix: `gro deploy` hides the user info of the remote URLs it prints when the deploy clone's differs from the project's, like `https://<redacted>@example.com/repo.git`, and says so when only that differs

- a user name alone in an SSH URL, like `ssh://git@example.com/repo.git`, is still printed
