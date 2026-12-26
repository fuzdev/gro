// a streaming compile whose source never settles, which nothing awaits: the run ends
WebAssembly.compileStreaming(new Promise(() => {}));
console.log('end');
