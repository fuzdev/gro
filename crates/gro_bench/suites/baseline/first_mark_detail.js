// A program's first `performance.mark` given a `detail`, which the mark clones: on gro, the snapshot
// holds the script that clones it, so the first clone loads nothing.
console.log(typeof performance.mark('gro', { detail: { at: 1 } }).detail);
