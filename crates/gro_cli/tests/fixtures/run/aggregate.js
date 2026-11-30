const members = [new Error('a'), new TypeError('b', { cause: new RangeError('c') })];
const error = new AggregateError(members, 'all');
console.error(error);
throw error;
