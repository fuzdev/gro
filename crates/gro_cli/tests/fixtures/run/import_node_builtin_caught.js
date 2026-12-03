// a caught `import()` of a Node built-in, by either form, fails the run like any refusal by rule
for (const specifier of ['node:fs', 'fs']) {
	try {
		await import(specifier);
	} catch {}
}
console.log('done');
