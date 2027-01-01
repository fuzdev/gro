# typescript

> How the runtime runs TypeScript: types stripped in process by tsv with every position preserved,
> erasable syntax only, and what's refused

> **status**: built. `gro run`, `gro eval`, and a command of Gro's load `.ts` and `.mts` this way.
> The Node gro strips only Svelte modules with tsv.
> It leaves any other `.ts`, `.mts`, or `.cts` file to Node's own stripper, which has its own set of refused syntax.

The runtime runs TypeScript by type stripping only.
[tsv](https://github.com/fuzdev/tsv) blanks the types in process, and the stripped text goes straight to V8 with no transpile step.
Every position in the output matches the source, so stack traces point at the TS file with no source maps.

Nothing is type-checked as it loads. `gro typecheck` runs tsc or svelte-check.

## Erasable syntax only

Like Node's stripper, Gro erases types and never transforms code.
The one exception is where removing a type would change how the code parses (an ASI hazard).
There it writes a single `;`, `(`, or `)` into the blanked space, which keeps every position.

Syntax with runtime semantics is refused with its position and a fix:

- `enum` (a `declare enum` erases)
- a namespace with runtime code (a types-only or `declare` namespace erases)
- parameter properties (`constructor(private x: number)`)
- `import =`, `import type x =`, `export import`, and `export =`
- angle-bracket assertions (`<T>x`)
- an unparenthesized `as` or `satisfies` whose removal would change the expression. Parenthesize it.
    - Removing it can regroup the expression: `a + b as T / c`, which Node 24's stripper silently reads as `a + b / c` and Node 26's refuses.
    - Removing it can leave the expression invalid: `-x as T ** 2`.

Some shapes that tsc rejects carry a value: `declare x = 1`, `abstract x = 1`, and `declare let a = 1`.
Each is blanked whole, so the value is dropped silently, as ts-blank-space does.

## Imports of types

Imports follow `verbatimModuleSyntax`:

- `import {type T}` keeps the import, so its side effects run.
- `import type` and `export type … from` drop entirely.
- `import {T}` that names only a type is kept as written, so V8 fails it at link time with a `SyntaxError`. Mark it `type`.

## Parse errors and limits

Every file parses as a module, with no retry as a script.
Each of these errors has its position:

- **A parse error** reads `cannot parse the TypeScript: …`.
- **A module nested past tsv's depth limit** fails with
  `cannot strip the TypeScript: Nesting exceeds tsv's depth limit of 256 wire levels`.
- **A module chained past tsv's length limit,** like a very long run of operators, member accesses, or calls, fails with
  `cannot strip the TypeScript: Chain of operators, member accesses, calls, assertions or type suffixes exceeds tsv's length limit`.

The same code as JS may run under V8's deeper limits.

## File types

- `.ts` and `.mts` always load as ES modules. `"type"` isn't read for them, where Node lets a `.ts` file be CommonJS.
- `.ts` inside `node_modules` is stripped like any other file, where Node refuses it.
- Each of these is refused with the reason:
  - `.cts`, which is CommonJS
  - `.tsx`, which is JSX
  - declaration files
  - Svelte modules, which need the Svelte compiler: `.svelte.ts`, `.svelte.test.ts`, and any name with `.svelte.` that ends in `.js` or `.ts`
