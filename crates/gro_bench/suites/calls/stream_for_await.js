// `for await` over a `ReadableStream` of one chunk, which releases its reader at the end.
let sum = 0;
for (let i = 0; i < 20_000; i++) {
	const stream = new ReadableStream({
		start(controller) {
			controller.enqueue(1);
			controller.close();
		}
	});
	for await (const chunk of stream) sum += chunk;
}
console.log(sum);
