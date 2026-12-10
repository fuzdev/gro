try {
	await import.defer('./import_defer_rejects_child.js');
	console.log('settled');
} catch (error) {
	console.log('rejected', error.message);
}
