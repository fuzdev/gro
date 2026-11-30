// A case under `gro run`, on the builtin module: `gro run on_fgro.js <module> [args...]`.

import { args } from '@fuzdev/gro/args.ts';

import { run_case } from './run_case.js';

const [module, ...rest] = args;

await run_case(module, rest, (name) => import(`@fuzdev/gro/${name}.ts`));
