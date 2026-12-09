// with --jit, the driver's call awaits a streaming compile whose source
// never settles
export default async () => {
	await WebAssembly.compileStreaming(new Promise(() => {}));
	return 1;
};
