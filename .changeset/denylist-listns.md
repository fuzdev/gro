---
'@fuzdev/gro': patch
---

fix: on gro, the run's box allows `rseq_slice_yield` and names `listns` among the calls it refuses:

- `rseq_slice_yield`, which ends a time-slice extension that `prctl` and `rseq` set up and gives up only the caller's own time slice, is allowed, where it failed `ENOSYS` as a number past the box's table on a kernel that has it
- `listns`, which lists namespaces, fails `ENOSYS` with the namespace and mount calls, as it did before as a number past the table
