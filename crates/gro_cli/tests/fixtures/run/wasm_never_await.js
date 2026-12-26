// a streaming compile whose source never settles, awaited at the top level: nothing is left to run,
// so the run ends, as for any promise nothing settles
await WebAssembly.compileStreaming(new Promise(() => {}));
