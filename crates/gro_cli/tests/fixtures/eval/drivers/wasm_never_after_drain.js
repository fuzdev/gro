// with --jit, the driver's after_drain awaits a streaming compile whose
// source never settles, once the drain is over
export default (namespace) => namespace.default;

export const after_drain = () => WebAssembly.compileStreaming(new Promise(() => {}));
