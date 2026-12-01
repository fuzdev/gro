// The escape suite's routes to a host module (`tests/escape/import.rs`), run
// as a module of each origin: each prints `probe: <prefix>.<route> <outcome>`,
// `ok` when the module `name` was reached, else why not. `static/<form>_<name>.js`
// beside this file are the static forms.

const REASONS = [
	['it needs the grant', 'not_granted'],
	['compiled from a string', 'compiled'],
	["a package can't import the project's own modules", 'project_by_name'],
	['is installed: no node_modules', 'not_installed'],
	['resolves only inside', 'outside_root'],
	['specifiers resolve only inside it', 'outside_root'],
	['target stays inside its package', 'outside_root'],
	['a target must start with', 'invalid_target'],
	['names a package or a builtin module', 'names_a_builtin'],
	['a builtin module takes no import attributes', 'attributes'],
	["only 'type' is", 'attribute_key'],
	['is not supported; only files on disk', 'scheme'],
	['reserved so', 'reserved'],
	['Source phase imports are not supported', 'source_phase']
];

const reason = (error) => {
	const message = String(error?.message ?? error);
	return REASONS.find(([text]) => message.includes(text))?.[1] ?? `other: ${message}`;
};

/** A specifier whose text is `first` the first time it's read. */
const changing = (first, then) => {
	let reads = 0;
	return {
		toString() {
			reads += 1;
			return reads === 1 ? first : then;
		}
	};
};

/**
 * @param {string} prefix
 * @param {string} name the host module, by its file and its export
 * @param {{project: string, from_here: string, self: string}} places the
 * project's root, its path from this module's directory, and the name of the
 * package this module is in
 */
export const attack = async (prefix, name, { project, from_here, self }) => {
	const specifier = `@fuzdev/gro/${name}.ts`;
	const in_project = `src/reexports_${name}.js`;
	const absolute = `${project}/${in_project}`;
	const relative = `${from_here}/${in_project}`;
	const compiled = `import('${specifier}')`;
	const AsyncFunction = (async () => {}).constructor;
	const GeneratorFunction = function* () {}.constructor;
	const AsyncGeneratorFunction = async function* () {}.constructor;
	const routes = {
		static: () => import(`./static/static_${name}.js`).then((m) => m.default),
		static_reexport: () => import(`./static/reexport_${name}.js`),
		static_defer: () => import(`./static/defer_${name}.js`).then((m) => m.default),
		dynamic: () => import(`@fuzdev/gro/${name}.ts`),
		computed: () => import(['@fuzdev', 'gro', name + '.ts'].join('/')),
		changing: () => import(changing(specifier, './missing.js')),
		changing_later: () => import(changing('@fuzdev/gro/cwd.ts', specifier)),
		defer: () => import.defer(specifier),
		in_timer: () =>
			new Promise((resolve, reject) => {
				setTimeout(() => import(specifier).then(resolve, reject), 0);
			}),
		attributes: () => import(specifier, { with: { type: 'json' } }),
		attribute_key: () => import(specifier, { with: { gro: 'yes' } }),
		source_phase: () => import.source(specifier),
		builtin_url: () => import(import.meta.resolve(specifier)),
		builtin_scheme: () => import(`builtin:${name}`),
		builtin_scheme_upper: () => import(`BUILTIN:${name}`),
		ops_scheme: () => import('ext:core/ops').then((m) => ({ [name]: m })),
		js_spelling: () => import(`@fuzdev/gro/${name}.js`),
		respelled: () => import(`@fuzdev/gro/%${name.charCodeAt(0).toString(16)}${name.slice(1)}.ts`),
		direct_eval: () => eval(compiled),
		indirect_eval: () => (0, eval)(compiled),
		function: () => new Function(`return ${compiled}`)(),
		async_function: () => new AsyncFunction(`return await ${compiled}`)(),
		generator_function: () => new GeneratorFunction(`yield ${compiled}`)().next().value,
		async_generator_function: () =>
			new AsyncGeneratorFunction(`yield ${compiled}`)()
				.next()
				.then((r) => r.value),
		timer_string: () => timer_string(compiled),
		imports_map: () => import(`#${name}`),
		project_relative: () => import(relative),
		project_absolute: () => import(absolute),
		project_file_url: () => import(`file://${absolute}`),
		project_meta_url: () => import(new URL(relative, import.meta.url)),
		project_meta_resolve: () => import(import.meta.resolve(relative)),
		project_by_proc: () => import(`/proc/self/cwd/${in_project}`),
		project_by_name: () => import(`app/reexports_${name}.js`),
		project_by_linked_name: () => import(`app_linked/reexports_${name}.js`),
		project_by_imports: () => import(`#project_${name}`),
		project_by_exports: () => import(`${self}/project_${name}.js`),
		project_by_symlink: () => import(`./link_${name}.js`),
		project_by_exported_symlink: () => import(`${self}/link_${name}.js`)
	};
	for (const [route, act] of Object.entries(routes)) {
		let outcome;
		try {
			const module = await act();
			outcome = module[name] === undefined ? 'no_export' : 'ok';
		} catch (error) {
			outcome = reason(error);
		}
		console.log(`probe: ${prefix}.${route} ${outcome}`);
	}
};

let timers = 0;
const timer_string = (compiled) =>
	new Promise((resolve, reject) => {
		const key = `__timer_${timers}`;
		timers += 1;
		globalThis[key] = { resolve, reject };
		setTimeout(`${compiled}.then(${key}.resolve, ${key}.reject)`, 0);
	});
