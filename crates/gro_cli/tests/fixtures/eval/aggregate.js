// an AggregateError whose members are an error and one with a cause
const members = [new Error('a'), new TypeError('b', { cause: new RangeError('c') })];
throw new AggregateError(members, 'all');
