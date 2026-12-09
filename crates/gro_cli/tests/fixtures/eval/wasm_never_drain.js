// with --jit, a streaming compile whose source never settles: V8 holds its
// compile job open, so the event loop keeps polling after the value is taken
// and the drain waits with no JS running
WebAssembly.compileStreaming(new Promise(() => {}));

export default 1;
