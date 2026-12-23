import type { ArgSchema } from '@fuzdev/fuz_util/args.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import { print_value, st } from '@fuzdev/fuz_util/print.ts';
import { plural } from '@fuzdev/fuz_util/string.ts';
import type { AnySchema, SchemaNode } from '@fuzdev/fuz_schema/schema.ts';
import {
	format_schema_type,
	get_schema_entries,
	get_schema_fields,
	unwrap_schema,
	type SchemaField
} from '@fuzdev/fuz_schema/introspect.ts';

import { is_task_path_input, TASK_VERB, to_task_command, type TaskModuleMeta } from './task.ts';
import { GRO_BUILTIN_TASK_SUMMARIES } from './gro_builtin_tasks.ts';
import { escape_controls } from './escape_controls.ts';
import { shell_quote } from './internal/shell_quote.ts';

/**
 * Logs the tasks found in a directory with their summaries, and how to run them.
 * @param log - the logger
 * @param modules - the loaded tasks, named by their paths relative to the project root
 * @param dir_label - the directory searched, as displayed
 */
export const log_tasks = (log: Logger, modules: Array<TaskModuleMeta>, dir_label: string): void => {
	if (!modules.length) {
		log.info(`No tasks found in ${dir_label}.`);
		return;
	}
	const logged: Array<string> = [
		`\n\n${modules.length} task${plural(modules.length)} in ${dir_label}:\n`
	];
	logged.push(
		...to_task_row_segments(modules.map((m) => [escape_controls(m.name), m.mod.task.summary ?? '']))
	);
	logged.push(
		`\n\n${st('gray', 'Run a task:')} gro task [path]`,
		`\n${st('gray', 'View help:')}  gro task [path] --help`
	);
	log.info(logged.join('') + '\n');
};

/**
 * Renders task rows as alternating log segments, names padded to the longest.
 * @param rows - each task's name and summary
 * @returns the segments to join into the listing
 */
const to_task_row_segments = (rows: Array<[string, string]>): Array<string> => {
	const longest_task_name = to_max_length(rows, ([name]) => name);
	return rows.flatMap(([name, summary]) => [
		'\n' + st('cyan', name.padEnd(longest_task_name)),
		'  ',
		summary
	]);
};

/**
 * Logs Gro's builtin tasks with their summaries and the CLI's usage,
 * from the generated summaries, so it imports no task module.
 * gro prints a bare `gro`'s listing natively, the same text, from the summaries
 * in `src/builtin_grants.json`, which the verb's differential holds to this one's.
 * @param log - the logger
 * @param cli_name - the name the CLI runs as, which the usage tells a user to type
 */
export const log_builtin_tasks = (log: Logger, cli_name: string): void => {
	const rows = Object.entries(GRO_BUILTIN_TASK_SUMMARIES);
	const logged: Array<string> = [`\n\n${rows.length} builtin tasks:\n`];
	logged.push(...to_task_row_segments(rows));
	logged.push(
		`\n\n${st('gray', 'Run a builtin:')}        ${cli_name} [name]`,
		`\n${st('gray', 'View its help:')}        ${cli_name} [name] --help`,
		`\n${st('gray', 'Run a project task:')}   ${cli_name} task [path/to/file.task.ts]`,
		`\n${st('gray', 'List project tasks:')}   ${cli_name} task [dir], defaults to src/`
	);
	log.info(logged.join('') + '\n');
};

/**
 * Logs each of `reasons` as an error, in red, the way failures are reported to the user.
 * @param log - the logger to report through
 * @param reasons - the messages, one logged per call
 */
export const log_error_reasons = (log: Logger, reasons: Array<string>): void => {
	for (const reason of reasons) {
		log.error(st('red', reason));
	}
};

const ARGS_PROPERTY_NAME = '[...args]';

/**
 * Logs a task's `--help`: its command, summary, and each arg of its `Args` schema
 * with the arg's type, default, and description.
 * @param log - the logger to print to
 * @param meta - the loaded task module
 */
export const log_task_help = (log: Logger, meta: TaskModuleMeta): void => {
	const {
		name,
		mod: { task }
	} = meta;
	// as typed, a path quoted for a shell
	const command = is_task_path_input(name)
		? `gro ${TASK_VERB} ${shell_quote(name)}`
		: to_task_command(name);
	const logged: Array<string> = [];
	logged.push(
		st('cyan', escape_controls(name)),
		'help',
		st('cyan', `\n\n${command}`) + `: ${task.summary ?? '(no summary available)'}\n`
	);
	if (task.Args) {
		const properties = to_arg_properties(task.Args, meta, log);
		// TODO hacky padding for some quick and dirty tables
		const longest_arg_name = Math.max(
			ARGS_PROPERTY_NAME.length,
			to_max_length(properties, (p) => p.name)
		);
		const longest_type = to_max_length(properties, (p) => p.schema.type);
		const longest_default = to_max_length(properties, (p) => print_value(p.schema.default));
		for (const property of properties) {
			const name = property.name === '_' ? ARGS_PROPERTY_NAME : property.name;
			logged.push(
				`\n${st('green', name.padEnd(longest_arg_name))} `,
				st('gray', property.schema.type.padEnd(longest_type)) + ' ',
				print_value(property.schema.default).padEnd(longest_default) + ' ',
				property.schema.description || '(no description available)'
			);
		}
		if (!properties.length) {
			logged.push('\n' + st('gray', 'this task has no args'));
		}
	}
	log.info(...logged, '\n');
};

interface ArgSchemaProperty {
	name: string;
	schema: ArgSchema;
}

// TODO overly restrictive, support optional objects and/or unions?
const to_arg_properties = (
	schema: AnySchema,
	meta: TaskModuleMeta,
	log: Logger
): Array<ArgSchemaProperty> => {
	if (!get_schema_entries(schema)) {
		log.error(
			`Expected Args for task "${escape_controls(meta.name)}" to be an object schema but got ${unwrap_schema(schema).kind}`
		);
		return [];
	}
	const fields = get_schema_fields(schema);
	const names = new Set(fields.map((f) => f.name));
	const properties: Array<ArgSchemaProperty> = [];
	for (const field of fields) {
		if (names.has('no-' + field.name)) continue;
		properties.push({
			name: field.name,
			schema: {
				type: format_schema_type(field.schema),
				description: field.description ?? '',
				default: to_field_default(field) as ArgSchema['default']
			}
		});
	}
	return properties;
};

// the default a field's help shows: a `with_default_fn`'s is made by calling its `make`,
// as each parse that fills the key in does, found by walking the layers `get_schema_fields`
// reads, whose first `optional` or default it is when `default_computed`
const to_field_default = (field: SchemaField): unknown => {
	if (!field.default_computed) return field.default;
	let layer: SchemaNode = field.schema;
	for (;;) {
		switch (layer.kind) {
			case 'with_default_fn':
				return layer.def.make();
			case 'optional':
			case 'nullable':
			case 'with_default':
				layer = layer.def.schema;
				break;
			case 'pipe':
				layer = layer.def[0]!;
				break;
			case 'lazy':
				layer = layer.def();
				break;
			default:
				return undefined;
		}
	}
};

const to_max_length = <T>(items: Array<T>, to_text: (item: T) => string): number =>
	items.reduce((max, item) => Math.max(to_text(item).length, max), 0);
