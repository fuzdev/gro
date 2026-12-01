---
'@fuzdev/gro': patch
---

fix: `gro gen` and `gro gen --check` fail when two genfiles write one output, naming the path and the genfiles, before reading or writing any output (`validate_gen_outputs` in `@fuzdev/gro/gen.ts`); an absolute `filename` is normalized, so its `..` segments resolve, and one naming its own genfile is refused as a relative one is
