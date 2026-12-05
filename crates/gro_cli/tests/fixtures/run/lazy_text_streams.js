// The text streams as a run's first use of the streams: each makes a `TransformStream` from the
// global, which loads the streams' script then. Prints what went through them and the global's
// descriptor after.
const encoder = new TextEncoderStream();
const writer = encoder.writable.getWriter();
void writer.write('gro');
void writer.close();
const decoded = [];
for await (const chunk of encoder.readable.pipeThrough(new TextDecoderStream())) {
	decoded.push(chunk);
}
const descriptor = Object.getOwnPropertyDescriptor(globalThis, 'TransformStream');
console.log(decoded.join(''), descriptor && 'value' in descriptor);
