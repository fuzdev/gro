import { registerHooks } from 'node:module';

import { load, resolve } from './loader.ts';

registerHooks({ resolve, load });
