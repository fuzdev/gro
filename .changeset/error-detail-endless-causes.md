---
'@fuzdev/gro': patch
---

fix: `format_error_detail` and `format_error_causes` end a chain of causes that have no message at `MAX_ERROR_CAUSES`, where one that makes a new cause on each read never ended
