// A table of what never stops iterating, which a stop is no throw of.
console.table({
	row: 1,
	*[Symbol.iterator]() {
		for (;;);
	}
});
