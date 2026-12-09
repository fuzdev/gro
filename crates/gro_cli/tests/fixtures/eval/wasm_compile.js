// with --jit, a compile V8 runs as a background job that settles: the
// smallest module, its magic number and version
const module = await WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));

export default module instanceof WebAssembly.Module;
