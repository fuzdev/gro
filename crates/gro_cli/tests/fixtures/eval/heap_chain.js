// grows the heap a small array at a time, each held by the next, past any
// cap: no array grows to hold them, so the run's thread allocates nothing
// large, and it's a collection that first finds no memory for a page
let kept = null;
for (let i = 0; ; i++) kept = { kept, array: new Array(1000).fill(i) };
