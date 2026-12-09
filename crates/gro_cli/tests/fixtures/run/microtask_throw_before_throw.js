// a `queueMicrotask` callback's throw in the evaluation's drain is an
// uncaught error, reported over the module's throw, as on Node
queueMicrotask(() => {
	throw new TypeError('micro');
});
throw new Error('top');
