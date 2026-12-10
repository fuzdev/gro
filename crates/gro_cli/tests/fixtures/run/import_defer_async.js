const deferred = import.defer('./import_defer_async_child.js').then((ns) => {
	console.log('settled');
	return ns;
});
console.log('returned');
const ns = await deferred;
console.log('accessing');
console.log('value', ns.value);
