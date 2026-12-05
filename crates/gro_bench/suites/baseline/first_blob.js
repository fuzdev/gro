// A program's first use of `Blob`: on gro, the first get loads its script, from the binary's code
// cache; elsewhere it's there from the start.
console.log(new Blob(['gro']).size);
