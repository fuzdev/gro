// with --jit, a streaming compile whose source never settles, which nothing
// awaits, so the drain has nothing to wait for
WebAssembly.compileStreaming(new Promise(() => {}));

export default 1;
