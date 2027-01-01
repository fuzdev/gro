# quickstart

> trying gro, the runtime: what it needs, building it, a confined run,
> a package's grant, and `gro check` in its kernel box

Gro is a task runner and toolkit for TypeScript and SvelteKit projects that is becoming its own JS runtime, `gro`, a Rust binary on V8.
A run's code can import only what it's granted, and by default the run and every program it starts sit in a Linux kernel box.

This page is the short path in. The [runtime](runtime.md) doc has the why and the roadmap,
[authority](authority.md) the security model, and [run](run.md) the reference for `gro run`.

## What it needs

- **Linux on x86_64.** The build links a pinned x86_64 V8 archive, and the crates don't compile for another OS.
- **Linux 6.12 or later with Landlock on**, since the kernel box needs Landlock's sixth ABI.
  Without it, `gro run` and a command like `gro check` are refused, exit 2.
  Under `GRO_FALLBACK=all`, `gro run` runs in no box and the command runs on the Node gro, each saying so ([box](box.md#how-it-goes-up)).
- **Unprivileged user namespaces**, for the box's own network, mounts, and process list.
  Ubuntu restricts them by default, through AppArmor.
  There the box still goes up, with its limits on what a run reads, writes, and starts, but it leaves more open and has no loopback
  ([below](#without-user-namespaces)).
  An AppArmor profile can allow them to gro's binary ([box](box.md#an-apparmor-profile-for-gro)).
- **glibc 2.36 or later.**
- **A real `node` first on `PATH`**, for a command that starts the project's Node tools, like `gro check`.
  A script there, like a version manager's shim, is refused before anything runs, exit 2, naming the fix.
  `--allow-run-in=` naming its directory lifts the refusal ([box](box.md#how-it-goes-up)).

### Without user namespaces

- No program in the box opens an internet socket, so a test that binds `127.0.0.1` fails.
- A run can change the mode and times of files it doesn't write.
- The programs a run starts can read the command line of every process you can see.
- `--allow-net=` is refused for a run that may start a program, exit 2.

A run that may start a program says so in a `note:` line.
One that starts none says nothing ([box](box.md#namespaces)).

## Get the binary

No release binary is attached yet, so build it from source.
The build needs:

- Rust through rustup, which installs the toolchain `rust-toolchain.toml` pins
- a C toolchain for linking (`build-essential` on Debian)
- Node 26.15 or later with npm, since the binary embeds a code cache of Gro's peer dependencies from `node_modules`
- `curl` and `sha256sum`
- the network on the first build, which downloads the crates and the pinned V8 archive, checking the archive's SHA-256

```bash
git clone https://github.com/fuzdev/gro.git
cd gro
npm ci
cargo xtask build --release   # makes target/gro_snapshot/release/fgro
install -D -m 755 target/gro_snapshot/release/fgro ~/.local/bin/gro   # a directory on your PATH
gro --version
```

The built file is `fgro`, so a development build never collides with a `gro` on `PATH`,
and it prints `gro`. Installed as `gro`, it runs what it can itself.
It hands some commands, like `dev` and `build`, to the project's [Node gro](glossary.md#the-node-gro), saying so ([below](#gro-check-in-its-box)).
[Install](runtime.md#install) has more, like pinning the binary by its hash.

## A confined run

`gro run` runs a JS or TypeScript module. In a project, the project's own modules can read its files and write to the terminal.
Writing a file, reading one outside the project, reading an environment variable, starting a program, or using the network
takes a flag for that run.

Make a project in a directory you own (the transcripts below show it at `/home/you/demo`):

```bash
mkdir -p demo/data demo/secret
cd demo
printf '{\n  "name": "demo",\n  "private": true,\n  "type": "module"\n}\n' > package.json
echo 'hello from data/' > data/notes.txt
echo 's3cr3t' > secret/key.txt
```

This script reads a file and a variable:

```ts
// hello.ts
import {env} from '@fuzdev/gro/env.ts';
import {fs} from '@fuzdev/gro/fs.ts';

const notes = await fs.project.read_text('data/notes.txt');
console.log(`${env.get('GREETING')}, ${notes.trim()}`);
```

Without a grant for `env`, the import is refused before any code runs:

```console
$ gro run hello.ts
error: cannot import '@fuzdev/gro/env.ts' from file:///home/you/demo/hello.ts: it needs the grant 'env', which this run doesn't grant
hint: add --allow-env naming each variable the run reads to grant the import of '@fuzdev/gro/env.ts'
hint: grant flags go right after the command word, before any path or other arg
$ GREETING=hello gro run --allow-env=GREETING hello.ts
hello, hello from data/
```

A program the run starts gets a narrower kernel box of its own, so a granted `cat` still can't read a file of yours outside the project, like `~/.bashrc`:

```ts
// boxed.ts
import {env} from '@fuzdev/gro/env.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';

const cat = spawn.program('cat');
const result = await cat.out([`${env.get('HOME')}/.bashrc`]);
console.log(result.kind === 'exited' ? `exited ${result.code}` : result.kind, result.stderr.trim());
```

```console
$ gro run --allow-env=HOME --allow-run=cat boxed.ts
exited 1 cat: /home/you/.bashrc: Permission denied
```

The flags are listed in [run](run.md#usage), and `-A` runs with every grant and no box.

## A package's grant

Some [host modules](glossary.md#host-modules), like `fs` and `stdout`, need a grant.
A dependency that imports one needs an entry in the project's policy file, `gro.policy.json`.
Here `reader` stands for an installed package whose module imports `fs` and reads a directory it's given.

The next section uses Gro and TypeScript, so install them first:
a later `npm i` would remove `reader`, which you write by hand and npm didn't install.
`<version>` is what `gro --version` prints:

```bash
npm i -D --save-exact @fuzdev/gro@<version> typescript@6
```

Then write `reader`'s three files by hand, starting with `node_modules/reader/package.json`:

```json
{
	"name": "reader",
	"version": "1.0.0",
	"type": "module",
	"exports": {".": {"types": "./index.d.ts", "default": "./index.js"}}
}
```

```ts
// node_modules/reader/index.d.ts
export declare const read_from: (name: string, file: string) => Promise<string>;
```

```js
// node_modules/reader/index.js
import {fs} from '@fuzdev/gro/fs.ts';
import {cwd} from '@fuzdev/gro/cwd.ts';

export const read_from = async (name, file) => {
	const dir = await fs.open_dir(`${cwd()}/${name}`);
	return dir.read_text(file);
};
```

```ts
// main.ts
import {read_from} from 'reader';

console.log((await read_from('data', 'notes.txt')).trim());
try {
	console.log(await read_from('secret', 'key.txt'));
} catch (error) {
	console.log('caught:', (error as Error).message);
}
```

With no policy file, the package's import of `fs` doesn't link:

```console
$ gro run main.ts
error: cannot import '@fuzdev/gro/fs.ts' from file:///home/you/demo/node_modules/reader/index.js: it needs the grant 'fs', which package 'reader' isn't granted: gro.policy.json doesn't accept it
hint: add packages["reader"].fs, naming the directories each reads and writes, in the project's gro.policy.json to grant what packages imported
```

Save this as `gro.policy.json`, which accepts `reader`'s reads of `data/` and nothing else:

```json
{
	"packages": {
		"reader": {"fs": {"read": ["data"]}}
	}
}
```

The read of `data/` goes through, and the read of `secret/` is refused.
The script catches the refusal, and the run still fails:

```console
$ gro run main.ts
hello from data/
caught: not_granted: /home/you/demo/secret
error: fs refused package 'reader' a read: not_granted: /home/you/demo/secret
error: a refusal fails the run, whether or not the program caught it
hint: add the directory to packages["reader"].fs.read in the project's gro.policy.json to grant what fs refused package 'reader'
```

So far the file can accept a package `args`, `exit`, `stdin`, `stdout`, `stderr`, `fs`, and `net`, by the hosts it reaches.
It can't accept `env` or `spawn` yet, so a package that imports either fails to link on gro, short of `gro run -A`.
The refusal names the ways through: the project's code can hand the package what it needs, or the project can use a version that doesn't import it
([the policy file](authority.md#the-policy-file)).

## `gro check` in its box

Gro's check commands, like `gro check`, `test`, `typecheck`, `gen`, and `format`, run from Gro's code embedded in the binary,
in a kernel box with every tool they start.

In that box:

- **Writes:** the project is read-only but for the command's own [write roots](glossary.md#write-root).
- **Network:** there's none but the run's own loopback. `--allow-net=` gives the project's own modules the hosts it names, and the tools nothing.
- **Reads under your home directory:** the run reads only these ([box](box.md#what-a-commands-box-admits)):
  - the project's own trees, and the directories outside it that this machine trusts for it
  - the programs the run pins, like `node`
  - what git reads, and what cargo and rustup read when a flag grants them
  - what a grant flag names
  - the run's temp directory, where `TMPDIR` puts it there

A project whose `node_modules` links a directory outside it, like a sibling checkout, is refused until you trust that directory with `gro trust` ([box](box.md#machine-trust)).
[checks](checks.md) has the walls a project's own checks meet first, and the flag for each.

The project installs:

- the peers Gro's code imports, like `@fuzdev/fuz_util` and `@fuzdev/fuz_schema`, which npm installs beside `@fuzdev/gro`
- `@fuzdev/gro` at the binary's version, or not at all. Another version is refused, exit 2, unless `GRO_FALLBACK=all` ([task](task.md#commands-left-to-the-node-gro)).
- TypeScript, as above, since `gro check`'s typecheck runs `tsc` here

`tsc` also needs a `tsconfig.json`:

```json
{
	"compilerOptions": {
		"module": "nodenext",
		"strict": true,
		"noEmit": true,
		"allowImportingTsExtensions": true,
		"skipLibCheck": true
	}
}
```

Before any JS runs, `gro check` diffs the policy file against what packages import.
It looks at the packages that the project's config, its genfiles, and [the tasks the file lists](authority.md#its-tasks) reach, never at those only a `gro run` script reaches.
So give the project a genfile that imports `reader`, in `gro format`'s style, which `gro check` holds `src/` to:

```ts
// src/notes.gen.ts
import { read_from } from 'reader';

export const gen = async (): Promise<string> => {
	const notes = (await read_from('data', 'notes.txt')).trim();
	return `export const NOTES = ${JSON.stringify(notes)};\n`;
};
```

Generate its output, then check:

```console
$ gro gen
…
[gen] writing new ./src/notes.ts generated from ./src/notes.gen.ts
…
$ gro check
…
[check] ✓ check
```

Now say a bump of `reader` starts importing `stdout`, as if its `index.js` gained
`import {stdout} from '@fuzdev/gro/stdout.ts';` and a `stdout.write` call:

```console
$ gro check
needs acceptance:
  reader: stdout
    stdout: src/notes.gen.ts -> node_modules/reader/index.js
error: gro check fails because gro.policy.json doesn't accept what the packages above need (gro policy prints the whole diff)
```

`gro policy` prints the same diff, then lists the policy file against what every installed package's files import.
It writes nothing. To accept a need, edit the file by hand.

```console
$ gro policy
gro runs 1 genfile here
needs acceptance:
  reader: stdout
    stdout: src/notes.gen.ts -> node_modules/reader/index.js
every installed package's files, whether gro runs them or not:
accepted and named:
  reader: fs (reads data)
named, not accepted:
  reader: stdout
…
```

A need the file can't accept yet, like a package's `env` or `spawn`, prints without failing the check ([in `gro check`](authority.md#in-gro-check)).

Some commands run on the project's Node gro, which confines nothing, after a `note:` line that says why:
`dev`, `build`, `clean`, `check --build`, a command that installs, `task`'s listing, and a project task the policy file doesn't list
([task](task.md#commands-left-to-the-node-gro)).
Those are the command line's choice. For any other reason gro refuses to leave the box, exit 2, before anything runs:

- a project that installed another version of `@fuzdev/gro`
- a kernel below Landlock's sixth ABI
- a `gro run` without `-A` whose box can't go up

`GRO_FALLBACK=all` allows each, after a `note:` line.
Unset, the refusal for another version reads:

```console
$ gro check
error: gro refuses running the project's Node gro, which its files pick, unless GRO_FALLBACK=all: the project installed @fuzdev/gro <installed version>, and this is <version>, so the project's own runs. Install @fuzdev/gro@<version> to run this one, or run node_modules/.bin/gro check for the project's, unconfined
```

## What loads

Only ES modules: `.js` under `"type": "module"`, `.mjs`, `.ts`, and `.mts`, and a `.json` file imported `with {type: 'json'}`.
A package resolves through its `"exports"`, so one without `"exports"`, or one that's CommonJS, is refused naming the reason.
There's no Node compat, so a `node:` import is refused, and there's no `process` global and no global `fetch`.
TypeScript is stripped, not compiled, so only erasable syntax loads ([typescript](typescript.md)).
[resolver](resolver.md) has the rules, and [run](run.md#what-loads) what a run loads.

## What it doesn't hold

- The box reads the whole project, so `.env*` files and any other secret kept in the tree are readable to every process in a run
  ([box](box.md#open)).
  With `--allow-net=`, the project's code can send them to the hosts the flag names, with no other flag.
    So can a package accepted `net`, but only to those of the flag's hosts that its entry also names.
- The link check is a [boundary](glossary.md#boundary) for what a package obtains by importing a host module.
  The directories a package's `fs` reaches and the hosts its `net` reaches are each only a [guardrail](glossary.md#guardrail) until the intrinsics are frozen.
  Until then, a package granted nothing can patch a shared prototype and catch a handle the project passes through it.
  So against a dependency written to steal, the bound is the run's whole grant set and its box ([threat model](authority.md#threat-model)).
- `gro policy` and `gro check`'s diff are [review signals](glossary.md#review-signal): they see what files import by name,
  not what a module is handed, what a computed `import()` reaches, or a `gro run` script.
- Install runs outside any run, and so do the commands gro leaves to the Node gro
  ([what the first release is for](authority.md#what-the-first-release-is-for)).
