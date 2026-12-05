---
'@fuzdev/gro': patch
---

perf: `gro run`, `gro eval`, and a command of Gro's on the binary start without loading `URLPattern`, the streams, `Blob` and `File`, or the compression streams: each group is an accessor on the global object (and `URL.createObjectURL` and `URL.revokeObjectURL` on `URL`) until a program first gets or sets one, which loads the group's code from the binary's code cache and makes each the data property it was before, so a start runs fewer instructions and a program sees the accessor's descriptor before its first use; a use that first loads this code with too little stack left throws a `RangeError` and loads nothing
