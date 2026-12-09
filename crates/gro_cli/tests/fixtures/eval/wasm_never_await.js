// with --jit, a top-level await on a streaming compile whose source never
// settles: the evaluation waits with no JS running, V8 holding the compile
// job open
await WebAssembly.compileStreaming(new Promise(() => {}));

export default 1;
