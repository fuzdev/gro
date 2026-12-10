const ns = await import.defer('./import_defer_timer_child.js');
console.log('settled');
console.log('value', ns.value);
