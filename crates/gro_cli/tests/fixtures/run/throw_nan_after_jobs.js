// a module that throws `NaN` after jobs that throw reports `NaN`, as on Node
for (let i = 0; i < 3; i++) {
	Promise.resolve().then(() => {
		throw new TypeError('job');
	});
}
throw NaN;
