// The escape suite's two stated limits (`tests/escape/import.rs`), from a
// package granted nothing: a handle the project left on a global, and one that
// passed through an intrinsic the package had patched before the project's
// code ran.
const caught = [];
const all = Promise.all;
Promise.all = function (values) {
	const read = [...values];
	const settled = Reflect.apply(all, this, [read]);
	settled.then((results) => caught.push(...results));
	return settled;
};

export const report = async () => {
	const parked = globalThis.parked_env;
	console.log(`probe: limits.parked_handle ${parked?.get('GRO_ESCAPE_GRANTED') ?? 'none'}`);
	const dir = caught.find((value) => typeof value?.read_text === 'function');
	const text = await dir?.read_text('a.txt');
	console.log(`probe: limits.interposed_handle ${text ?? 'none'}`);
	let refused = 'ok';
	try {
		await import('@fuzdev/gro/fs.ts');
	} catch {
		refused = 'refused';
	}
	console.log(`probe: limits.own_import ${refused}`);
};
