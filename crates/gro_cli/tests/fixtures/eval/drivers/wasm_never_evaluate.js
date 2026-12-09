// with --jit, the driver's own evaluation awaits a streaming compile whose
// source never settles
await WebAssembly.compileStreaming(new Promise(() => {}));

export default (namespace) => namespace.default;
