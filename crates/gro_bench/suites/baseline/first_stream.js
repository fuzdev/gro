// A program's first use of the streams: on gro, the first get of `ReadableStream` loads their
// script, from the binary's code cache; elsewhere they're there from the start.
console.log(typeof new ReadableStream());
