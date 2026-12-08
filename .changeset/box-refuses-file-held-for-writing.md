---
'@fuzdev/gro': patch
---

fix: on gro, the run's kernel box refuses to go up, exit 1, while the process holds a file above stderr open for writing, which Landlock, checking only an open, would leave writable past its walls; the refusal names each file and its descriptor, like `the process holds /tmp/x open for writing (descriptor 9), …`, and a correct run never prints it, since the box's first step closes every inherited descriptor and gro opens none for writing before the box
