// with --jit, a top-level await on a streaming compile whose source never
// settles, which leaves nothing to run
await WebAssembly.compileStreaming(new Promise(() => {}));

export default 1;
