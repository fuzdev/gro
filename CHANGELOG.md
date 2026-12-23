# @fuzdev/gro

## 0.248.0

### Minor Changes

- Update dependencies (BREAKING CHANGES) ([19d6271](https://github.com/fuzdev/gro/commit/19d6271))
  
  Breaking dependency changes:
  - svelte-docinfo: 0.20.1 → 0.24.0 (minor)
  - @fuzdev/fuz_util: 0.88.0 → 0.89.0 (minor)
- deps: upgrade to `@fuzdev/tsv@0.13.0`, and gro's tsv crates with it; `gro format` matches Prettier in more member chain, callback, ternary, logical operand, and function composition layouts, so some files need formatting again, and settles in one pass on Svelte text after inline elements; the type strip and the import parse take more valid TypeScript; `gro eval`'s envelope names tsv 0.13.0's commit as `runtime.tsv_rev` ([ba55edc](https://github.com/fuzdev/gro/commit/ba55edc))

## 0.247.0

### Minor Changes

- fix: the Node loader, which `gro run`, tasks, genfiles, and `register.js` load through, gives a file the format Node gives it and follows its symlinks as Node does, where it ran every file imported by a relative or absolute path as an ES module at the path as written: ([360b812](https://github.com/fuzdev/gro/commit/360b812))
  
  - a `.json` file imported without `with {type: 'json'}` fails with `ERR_IMPORT_ATTRIBUTE_MISSING`, where its text ran as JS
  - a `.cjs`, `.wasm`, or CommonJS `.cts` file loads, and so does a `.js` file that's CommonJS by its `package.json` or its code, all of which failed before
  - ES module code fails in a `.cjs` or `.cts` file, however it's reached, and in a `.js` or extensionless file under `"type": "commonjs"`, in a linked workspace package too: name it `.mjs`, `.mts`, or `.ts`, or set `"type": "module"`
  - a script with neither kind of syntax runs as CommonJS where Node says so, so not in strict mode
  - an ES module `.js` file whose `package.json` has no `"type"` can print Node's `MODULE_TYPELESS_PACKAGE_JSON` warning: set `"type": "module"`
  - an extension Node doesn't know, like `.jsx`, `.tsx`, or `.txt`, fails
  - a file reached through a symlink is the file it leads to: its extension, its `import.meta.url`, its `package.json`, and what its relative, `#`, and package imports name are the real file's, and it's one module by either path; so a package it imports, `svelte` for a Svelte module included, has to be installed where the real file is
- feat: `FsDir.write` takes `atomic`, which replaces the file whole or not at all, by a fresh file beside it, flushed and renamed over it, then the directory flushed; without `mode` the new file keeps the old one's bits, and a final symlink is refused with `io_error` ([dbf5eef](https://github.com/fuzdev/gro/commit/dbf5eef))

### Patch Changes

- fix: `gro build` takes only a directory named `build` or `dist` as build output, where a file of that name failed the build, or was deleted when the workspace had uncommitted changes, and `gro clean --sveltekit` leaves such a file too ([f631e92](https://github.com/fuzdev/gro/commit/f631e92))
- fix: `update_changelog` leaves the entries it already rewrote, where a later `gro publish` took one beginning with a word like `refactor:` for a commit's and replaced the word with a broken link ([72d4f2d](https://github.com/fuzdev/gro/commit/72d4f2d))
- fix: `gro publish` and `changeset_has_pending` count the changesets Changesets does: a symlinked one counts, and a hidden file, a `readme.md` in any case, `AGENTS.md`, `CLAUDE.md`, and `GEMINI.md` don't ([72d4f2d](https://github.com/fuzdev/gro/commit/72d4f2d))
- fix: `map_child_process_output_cwd`, which `gro typecheck` prints svelte-check's output through, replaces `cwd` only where a path starts, so with a `cwd` of `/app` it leaves `/usr/src/app/a.ts`, `node_modules/app/a.ts`, and `file:///app/a.ts` alone, where it printed `/usr/src./a.ts` ([03d5294](https://github.com/fuzdev/gro/commit/03d5294))
- fix: `cook_gro_config` leaves the config it's given alone, where it deleted `build_cache_config` from it, so a frozen `gro.config.ts` export works, which failed every command, and a config cooked twice keeps its hash ([e0ac744](https://github.com/fuzdev/gro/commit/e0ac744))
- fix: on Node, `FsDir.copy` without `recursive` refuses what gro refuses before it touches the destination: ([089a2d6](https://github.com/fuzdev/gro/commit/089a2d6))
  
  - a directory onto an existing entry fails `is_a_directory`, where it removed the file there, or the file a symlink there leads to, and made a dangling symlink's target
  - a FIFO, a socket, or a device at either end fails `io_error`, where the copy waited on a FIFO and copied a device
  - the file it makes or writes over gets the source's permission bits less setuid, setgid, and sticky, where it kept them wherever the kernel did, as for an empty file or a sticky one
- fix: on gro, the run's box allows `rseq_slice_yield` and names `listns` among the calls it refuses: ([aa7f301](https://github.com/fuzdev/gro/commit/aa7f301))
  
  - `rseq_slice_yield`, which ends a time-slice extension that `prctl` and `rseq` set up and gives up only the caller's own time slice, is allowed, where it failed `ENOSYS` as a number past the box's table on a kernel that has it
  - `listns`, which lists namespaces, fails `ENOSYS` with the namespace and mount calls, as it did before as a number past the table
- fix: on gro, a refused write of a top-level dot-name itself in the run's box, new or a file already there, hints that the box keeps those read-only whether or not they exist, where a new one's said to create the entry before the run and a file's to add `--allow-write` ([68a9b4d](https://github.com/fuzdev/gro/commit/68a9b4d))
- fix: `load_from_env` reads only a key's own value, never `Object.prototype`'s, and `resolve_env_vars` says `Invalid value` for a validator that throws an error with no message ([1377d86](https://github.com/fuzdev/gro/commit/1377d86))
- fix: `format_error_detail` and `format_error_causes` end a chain of causes that have no message at `MAX_ERROR_CAUSES`, where one that makes a new cause on each read never ended ([1377d86](https://github.com/fuzdev/gro/commit/1377d86))
- fix: a task's path prints with its control characters and bidi controls escaped wherever a run, a failure, the timings, `--help`, and `gro task`'s listing name it, where they reached the terminal raw ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: `gro eval` prints its out-of-memory envelope when V8 runs out of memory on several threads at once, where the process could exit 1 with nothing on stdout ([534bddc](https://github.com/fuzdev/gro/commit/534bddc))
- fix: an error uncaught outside any task with no `exit_code` of its own exits `1`, where one with a `cause` exited with the cause's code ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: the hint to put a flag after a task's other args also prints for a boolean flag that took a number, as in `--check 2024`, and for one given by its alias ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: `format_directory` adds the root files when `dir` is the root's `src` in any spelling, where it needed the trailing slash, and takes a relative `root`, whose root files it couldn't match against the ignore file ([f631e92](https://github.com/fuzdev/gro/commit/f631e92))
- fix: `gro format` reports a file that isn't UTF-8 and leaves it as it is, where it wrote it back with each malformed byte replaced by U+FFFD; `gro format --check` and `gro check` now fail on such a file ([f631e92](https://github.com/fuzdev/gro/commit/f631e92))
- fix: a forwarded arg overrides the invoking task's in any spelling the task's `Args` gives it, so `-- gro foo -n b` replaces a direct `name`, where the direct arg won unless both were spelled alike; `merge_forwarded_args` takes the `Args` as an optional third argument ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: on gro, `FsDir.copy` names `to` for a failure on the way to it, as on Node: ([159bb69](https://github.com/fuzdev/gro/commit/159bb69))
  
  - a `to` whose way loops, holds a name too long, or passes a directory the run can't search failed naming `from`, so `copy('a.txt', 'loop/x')` with `loop` a symlink to itself failed `io_error` naming `a.txt`; it now names `loop/x`, with and without `recursive`
  - a failure once the way to `to` resolves, like a directory the run can't write, still names `from`, as on Node
- fix: on gro, `FsDir.copy` over a file empties it before giving it any permission bit of its source's that it lacked, as on Node ([766cd9c](https://github.com/fuzdev/gro/commit/766cd9c))
- fix: on gro, `FsDir`'s ops fail as on Node where the two differed: ([8f9ed71](https://github.com/fuzdev/gro/commit/8f9ed71))
  
  - `copy` with `recursive` to a path whose parent directory is already there copies into it, where it failed `already_exists`, so `copy('src', 'dist/src', {recursive: true})` failed whenever `dist` existed
  - `copy` with `recursive` of a dangling symlink fails `not_a_directory` when the parent of `to` is a file, or when `to` names a file with a trailing `/`, where it failed `already_exists`
  - `symlink` naming a handle's own directory fails as the handle's other ops do once that directory is gone, `not_found`, or replaced, `not_a_directory` for a file and `outside_root` for a symlink, where it returned `'exists'`
- fix: on gro, `FsDir.rename` from a directory the run can't search fails as on Node: ([3b3f68c](https://github.com/fuzdev/gro/commit/3b3f68c))
  
  - a source in a directory without search permission fails `permission_denied`, as the kernel's walk of the source's directory meets it first, where it failed `not_found` or `not_a_directory` when the destination's directory was missing or a file, so `rename('shut/x', 'missing/x')` with `shut` at mode 000 now names the refusal
  - a file reached through a symlink, or a non-directory before the destination's directory, still fails `not_a_directory`, as on Node
- fix: a directory that a recursive `FsDir.copy` makes has no permission bit for group or others that its source lacks, while the copy runs and when it fails too ([766cd9c](https://github.com/fuzdev/gro/commit/766cd9c))
- fix: `FsDir.copy` with `recursive` keeps the file at a destination whose source can't be read, and copies no tree into itself through a mount: ([1cfff4e](https://github.com/fuzdev/gro/commit/1cfff4e))
  
  - a file in the tree that can't be read leaves the file at its destination, which was removed first
  - a tree that would copy a directory it's filling, or fill one it's copying, as a bind mount can make it, fails `io_error` there, leaving what it copied until then, where it was copied into itself until the disk or a limit stopped it, or lost files of its own, removed or overwritten; on Node, `cp` refused it only where the parent of `to` was there beneath a mount of `from`, or a directory was mounted at its own destination
- fix: on Node, `FsDir.copy` reads and writes a file itself, as on gro, no longer by Node's `copyFile`: ([d77bf15](https://github.com/fuzdev/gro/commit/d77bf15))
  
  - a file it makes gets its owner and group as any new file does, and one it writes over keeps its own, where either took the source's when the process could set both
  - no copy is setuid, setgid, or sticky at any point, where one could be until the copy ended
  - a copy onto a mount that refuses permission bits, as a CIFS share can, fails `permission_denied`, as on gro, where Node ignored the refusal
  - under Node's `--permission`, which disables `fchmod`, a copy fails `io_error`
  - a copy that fails leaves the file at `to`, emptied or part written, or as it was when the process can't set its bits, where the file was removed
  - a file that reports no size, like those in `/proc`, is copied with its contents, where the copy was empty
  - a copy no longer shares its source's blocks on a filesystem that can (a reflink), so copying a large file there takes longer and its space
- fix: on Node, `FsDir.copy` with `recursive` copies entry by entry as on gro, no longer by Node's `cp`: ([4e19983](https://github.com/fuzdev/gro/commit/4e19983))
  
  - a file over a file is written in place, so a file held open sees it, where `cp` replaced it with a new one; so a file over a read-only file fails `permission_denied`, where `cp` replaced it, and a source that can't be read no longer removes the file at `to`
  - a file onto a dangling symlink writes where the link leads, as without `recursive`, where `cp` replaced the link, and a directory onto one fails `already_exists`, where it failed `io_error`
  - a dangling symlink is copied as the link over a symlink at `to`, where `cp` followed it and failed
  - a FIFO, a socket, or a device at `to` fails `io_error`, where `cp` replaced it
  - what the copy makes or writes over gets its source's permission bits less setuid, setgid, and sticky, a directory once its entries are in, where `cp` kept them on a directory, and on a file wherever the kernel did, as for an empty one
- fix: on Node, `FsDir`'s ops fail as on gro where the two differed: ([65b4871](https://github.com/fuzdev/gro/commit/65b4871))
  
  - `copy` and `rename` refused at both ends fail with the source's failure, in the OS's order: `copy` reads its source before the way to `to`, and `rename` takes the way to `from` before the way to `to`
  - `write` with `create_new` onto a symlink that loops or leaves the handle returns `'exists'`, where it followed the link and failed `io_error` or `outside_root`
  - `write`, and `open_write` but with `create: false`, of a name a `/` follows fail `is_a_directory` before a final symlink is followed, as the kernel's creating `open` does, where a link that loops or leaves the handle failed `io_error` or `outside_root`
  - an op through a handle whose directory, or a directory on the way to it, is now a symlink that loops or dangles fails `outside_root`, where it failed `io_error` or `not_found`, and `stat` returned `null` and `exists` `false`
  - an op on a handle's own directory with a file in its place fails `not_a_directory`, where `stat`, `exists`, `read`, `write`, `set_mode`, and `set_times` acted on the file
- fix: on Node, `FsDir` ops given a path a `/` follows, through a final symlink, fail as on gro: ([c8d0742](https://github.com/fuzdev/gro/commit/c8d0742))
  
  - `copy` without `recursive` to `link/` fails `is_a_directory` once the way to it resolves, as the kernel's creating open does, where it followed the link and failed `outside_root` or `io_error` for one that leaves the handle or loops
  - `copy` with `recursive` of a dangling symlink to `link/` follows the link, so one leaving the handle fails `outside_root`, where it failed `io_error`, `not_a_directory`, or `already_exists` by what was outside
  - `write` with `atomic` to a name a `/` follows, through a handle whose directory is gone, a file, or a symlink, fails as the handle's other ops do, `not_found`, `not_a_directory`, or `outside_root`, where it failed `is_a_directory`
  - `rename` from a name a `/` follows, through a symlink that leaves the handle, names the source when it fails `not_found` or `not_a_directory`, as on gro, where a directory outside made it name the destination, which told what was outside
- fix: on Node, calls on one open file run in the order they're made, awaited or not, as on gro: ([22d355d](https://github.com/fuzdev/gro/commit/22d355d))
  
  - `FsWriteFile.write` calls made without awaiting the one before interleaved past a write's first chunk, with `append` too, and `FsReadFile.read` calls could take the file out of order
  - `stat` and `sync` wait for the writes called before them, and `close` for every call before it, so `read_all` followed by `close` no longer fails `io_error`
- fix: on Node, `open_read` with `follow: false`, and `open_write` with it and `create: false`, of a symlink named with a trailing `/` that leads out of the handle fail `outside_root`, as on gro, where they followed it and failed by what was there, `is_a_directory`, `not_a_directory`, or `not_found` ([22d355d](https://github.com/fuzdev/gro/commit/22d355d))
- fix: `FsPaths.copy_path` reads a trailing `/`, `/.`, or `/..` on either path as `FsDir.copy` does, so `copy_path('a.txt', 'new/')` fails `is_a_directory` and `copy_path('a.txt/', 'new')` fails `not_a_directory`, where the ending was dropped and the file copied ([22d355d](https://github.com/fuzdev/gro/commit/22d355d))
- fix: `FsRemovablePaths.remove_path` of a path ending in `/.` or `/..` removes only a directory, as `FsDir.remove` does, so `remove_path('link/.')` with `link` a symlink fails `not_a_directory`, where it removed the link ([22d355d](https://github.com/fuzdev/gro/commit/22d355d))
- fix: `fs_search` with a `path` beneath a handle on `/` gives ids that start with one `/`, where they started with two ([22d355d](https://github.com/fuzdev/gro/commit/22d355d))
- fix: on Node, disposing of a `fs.temp_dir` that can't be removed rejects with an `FsError` naming the directory, as on gro, where it rejected with Node's own error ([22d355d](https://github.com/fuzdev/gro/commit/22d355d))
- fix: a genfile that returns a file whose `filename` isn't a string or `format` isn't a boolean fails with an error naming the genfile and the field, and so does a `filename` that names a directory, like `made/` or `..`, where a wrong `filename` failed with a bare `TypeError` or a filesystem error and a wrong `format` was taken as true or false; `filename: null`, which meant the default name, is refused too: leave it out ([e0ac744](https://github.com/fuzdev/gro/commit/e0ac744))
- fix: in `gro dev`, a genfile that fails to import is logged once, where it was logged again on every change to another file ([e0ac744](https://github.com/fuzdev/gro/commit/e0ac744))
- fix: `gro gen` reports a genfile that throws `undefined` or `null` beside the others, where the report failed with a `TypeError` ([c275f07](https://github.com/fuzdev/gro/commit/c275f07))
- fix: `git_checkout` never reads its branch as a path, where a name that was no branch but was a file or directory restored that path, losing its uncommitted edits, and returned as if it had switched ([999ace5](https://github.com/fuzdev/gro/commit/999ace5))
- fix: git reads that some repos and configs broke: `git_current_branch_name` returns `main`, not `heads/main`, when a tag is named `main` too; `git_head_subject` leaves out the signature status `log.showSignature` adds, so `gro publish` resumes; `git_current_branch_first_commit_hash` returns one of several roots, the last git lists, not all of them, and works beside a file named `HEAD`; and `git_check_setting_pull_rebase`, which `gro deploy` checks, accepts every spelling git reads as true, like `yes`, and a value from an included file ([999ace5](https://github.com/fuzdev/gro/commit/999ace5))
- fix: three gaps in how the Node loader loads Svelte and SvelteKit modules: ([e0ac744](https://github.com/fuzdev/gro/commit/e0ac744))
  
  - the `experimental` compiler options, like `async`, apply to `.svelte.ts` modules, not only components
  - an env var declared with a name SvelteKit reserves, like `delete`, is refused by name, where importing `$app/env/public` or `$app/env/private` failed with a `SyntaxError` in generated code
  - an error from a preprocessor or the Vite config whose `message` or `stack` isn't a string, or can't be read, is reported at once, where the load waited 60 seconds and blamed the preprocessor for never settling
- fix: the Node gro's module graph sees the files of a project whose path holds `.tmp.` ([1377d86](https://github.com/fuzdev/gro/commit/1377d86))
- fix: the `TypeError` by which `net.fetch` refuses a redirect whose `Location` holds credentials no longer prints them ([a178aa5](https://github.com/fuzdev/gro/commit/a178aa5))
- fix: `npm_install_check`, which `gro check` runs, checks links and nested installs, so run `npm i` where it newly fails: ([f8dd189](https://github.com/fuzdev/gro/commit/f8dd189))
  
  - a workspace member's or a `file:` dependency's link missing from `node_modules` fails, where it passed
  - a package in the own `node_modules` of a member, or of a `file:` dependency in the project, that's missing or differs from the lockfile fails, where it passed
  - an optional `file:` dependency that npm left out passes, where it failed
- fix: `npm_install_check`, which `gro check` runs, passes three installs npm accepts: a package in both `dependencies` and `optionalDependencies`, one whose own `version` has a leading `v` or `=`, spaces, or build metadata, and a `package.json` or lockfile with a byte-order mark, which `package_json_load` and `package_json_sync` read too ([72d4f2d](https://github.com/fuzdev/gro/commit/72d4f2d))
- fix: `npm_install_check`, which `gro check` runs, fails when a package that's `devOptional`, or has an `os` or `cpu`, isn't installed, which passed before: npm leaves out only one locked as `optional`, so run `npm i` ([72d4f2d](https://github.com/fuzdev/gro/commit/72d4f2d))
- fix: an install whose stderr can't be written to the terminal stops npm before it fails, where npm kept writing `node_modules` ([72d4f2d](https://github.com/fuzdev/gro/commit/72d4f2d))
- fix: `package_json_has_dependency` and `project_has_dependency` find a dependency whose version is empty, and none named like `constructor` that `package.json` doesn't list; `package_json_sync` and `package_json_update` type their `package_json` as never `null`, which it never was ([72d4f2d](https://github.com/fuzdev/gro/commit/72d4f2d))
- fix: `package_json_parse_repo_url` and `GITHUB_REPO_MATCHER` read the owner and repo of a GitHub url with a path or `#` after the repo, as in a monorepo's `/tree/main/packages/x`, and match only the hosts `github.com` and `www.github.com`, where `notgithub.com` matched too, and `www.github.com/o/r` with no scheme no longer does ([72d4f2d](https://github.com/fuzdev/gro/commit/72d4f2d))
- fix: `gro dev` starts with a `@fuzdev/fuz_util` that no longer exports `create_deferred` ([bbe2b74](https://github.com/fuzdev/gro/commit/bbe2b74))
- fix: `gro publish` reads the project after the checkout and the pull, and finds the `changeset` command after the install, not before, so a version bump that changes nothing is refused, a changelog the bump creates is always committed, and the project's own Changesets runs where the pull adds it; it resumes only a release commit whose tag is neither local nor on the remote, not one another machine finished; a project that isn't a library is refused after the checkout and the pull, and a missing `changeset` command after the install too ([c275f07](https://github.com/fuzdev/gro/commit/c275f07))
- fix: `gro reinstall` works where npm makes no lockfile, as with `package-lock=false`, or no `node_modules`, as in a project with no deps, where it failed after deleting the other one ([c275f07](https://github.com/fuzdev/gro/commit/c275f07))
- fix: `gro run` on gro matches the `development` condition unless `NODE_ENV` is `production`, as a command of Gro's and the Node gro's `gro run` do, where it matched none, so a package with a `development` target (like `esm-env`'s `DEV`) loads the same file on each ([399b875](https://github.com/fuzdev/gro/commit/399b875))
- fix: on Node, a `launch_failed` from a call whose `cwd` is gone or no longer a directory says so in its cause, `its working directory /p/gone can't be opened`, as on gro, where it read as the program missing ([03d5294](https://github.com/fuzdev/gro/commit/03d5294))
- fix: on Node, a `launch_failed` from a `#!` script run through a symlink names the path it was run at in its cause, as on gro, where it named the file the symlink leads to ([03d5294](https://github.com/fuzdev/gro/commit/03d5294))
- fix: on Node, `SpawnProgram.out` rejects with a `RangeError` for output longer than a string holds, about 512 MiB and past the default `max_bytes`, as on gro, where it rejected with Node's own `Error` ([03d5294](https://github.com/fuzdev/gro/commit/03d5294))
- fix: `gro build -- svelte-package -po out` rewrites the import specifiers in `out`, reading an `-o` grouped after boolean flags as `svelte-package` does, where it rewrote the configured or default directory ([c275f07](https://github.com/fuzdev/gro/commit/c275f07))
- fix: a project task's `--help` prints its command with the path quoted for a shell, as `gro task 'src/a b.task.ts'`, where it printed the path as it is, which a shell splits at the space ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: the help of `gro changeset`, `check`, `clean`, `commit`, `deploy`, `gen`, `release`, `run`, `test`, and `typecheck` says what their args do, like `gro deploy --force`, which allows another target branch and isn't what overwrites it, and `gro test --dir`, the directory searched for tests ([c275f07](https://github.com/fuzdev/gro/commit/c275f07))
- fix: `task_registry_find` searches a `dir` relative to the project, as its docs say, where it threw a `TypeError` ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: a task, genfile, or other module whose import throws `undefined`, `null`, a symbol, or an object with no prototype is reported, as `Unknown error: undefined` for `undefined`, beside the others that failed, where reporting it threw a `TypeError`, which also ended `gro task`'s listing ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: `gro` given a path it can't read, like one under a directory without permission, no longer says `Nothing is at` it, and prints the rule for task paths instead ([9d161fc](https://github.com/fuzdev/gro/commit/9d161fc))
- fix: on Node, `watch.dir` reports a file with a `\` in its name, like `a\b`, except beside a symlink `a`, and rejects with `io_error` for a directory whose path holds one, where it reported nothing ([1377d86](https://github.com/fuzdev/gro/commit/1377d86))
- fix: a watcher's `close`, or an abort, drops the events not yet read after its directory was removed too ([1377d86](https://github.com/fuzdev/gro/commit/1377d86))

## 0.246.0

### Minor Changes

- feat: on gro, `crypto.getRandomValues` and `crypto.randomUUID` come from the operating system's random source with no grant, as `Math.random` needs none; `gro eval` refuses both, as it refuses `Math.random` ([f540ed2](https://github.com/fuzdev/gro/commit/f540ed2))
- feat: `FsReadDir.open_read` and `FsDir.open_write` open a regular file to hold, an `FsReadFile` with `read(buffer)`, `read_all({max_bytes})`, and `stat()`, or an `FsWriteFile` with `write(data)`, `sync()`, and `stat()`, each closed by `close()` or `await using`; `open_write` takes `create` (`true`, `false`, or `'new'`), `append`, `mode`, and `follow` ([2ba6e6f](https://github.com/fuzdev/gro/commit/2ba6e6f))
- **breaking** feat: `FsDir.sync()` flushes a handle's directory to storage, `stat` reports `nlink`, and a full filesystem is the `FsError` kind `no_space` ([280b795](https://github.com/fuzdev/gro/commit/280b795))
  
  - `FileInfo` has a required `nlink`, so a `FileInfo` built by hand, like a fake `stat`'s, adds one
  - a full filesystem was `io_error`; a `switch` on `kind` that handled it there adds `no_space`, and a reached quota is still `io_error`
- feat: `FsDir.mkdir` takes a `mode` for each directory it makes, so a private directory is `0o700` from the start, with no window between `mkdir` and `set_mode` ([d125ce5](https://github.com/fuzdev/gro/commit/d125ce5))

### Patch Changes

- fix: `gro eval` pins its time zone to UTC itself, whatever the host's `TZ` or `/etc/localtime`, where it refused any other ([f605b89](https://github.com/fuzdev/gro/commit/f605b89))
- fix: on gro, a read whose buffer can't be allocated rejects with `io_error`, its cause Node's message, and a spawn result whose buffer can't be allocated rejects with `RangeError`, as does a started child's chunk, its stream then ending as when its reader leaves early; each ended the process ([ad2a0d7](https://github.com/fuzdev/gro/commit/ad2a0d7))

## 0.245.0

### Minor Changes

- **breaking** feat: an `FsPaths` removes nothing unless it's built to: `create_fs_paths(fs)` has no removals, and `create_fs_paths(fs, {cwd, home})` builds an `FsRemovablePaths`, which does ([35cf564](https://github.com/fuzdev/gro/commit/35cf564))
  
  - `remove_path` and `empty_dir_path` move from `FsPaths` to `FsRemovablePaths`; type what removes through one as `FsRemovablePaths`
  - a root that only opens, searches, or copies drops the options, like a genfile's `gen_task_registry(create_fs_paths(fs))`, and needs no `HOME`
  - a plugin's `host.fs_paths` has no removals; a plugin that removes builds its own
  - `clean_fs`, `load_build_cache_metadata`, `is_build_cache_valid`, and `invoke_task`'s `InvokeTaskDeps` take an `FsRemovablePaths`
  - `render_sveltekit_shim_app_env_vars` loses its `cwd_module_specifier`, and the `$app/env/*` modules it renders no longer import `cwd.ts`

## 0.244.0

### Minor Changes

- **breaking** fix: on gro, the hint for a misplaced grant flag, or for a flag before `gro task`'s path, keeps the grant flags already given after the command word, as the Node gro's does; `GroMainDeps` and `BinaryMainPlan` take a required `grant_flags`, `null` in `GroMainDeps` on the Node gro ([dc658a0](https://github.com/fuzdev/gro/commit/dc658a0))
- **breaking** fix: on Node, `gro` becomes the process of the command it runs, and `gro run` that of its script, so a script gets a signal once and can shut down cleanly on it, where `gro` died first ([5926ee3](https://github.com/fuzdev/gro/commit/5926ee3))
  - `gro run` no longer loads `gro.config.ts` or prints a line of its own, like `node`
  - a `gro` killed by a signal ends by it, where it exited with `128` plus the signal's number; a shell shows the same code
- **breaking** feat: on gro, a boxed run that would read a directory outside the project, like a linked package or another checkout's `node_modules`, is refused, exit 2, naming each, until this machine trusts it for the project ([a9d12c3](https://github.com/fuzdev/gro/commit/a9d12c3))
  - `gro trust` trusts them, `gro untrust` drops them, and `gro policy` lists them
  - they're kept in `$XDG_STATE_HOME/gro/trust.json` (else `~/.local/state/gro`), and a run whose write grants would reach that store is refused
- **breaking** fix: a `package.json` that isn't valid JSON or can't be read fails every task that reads it, naming the file; read as empty, it dropped a project's default plugins and had `gro typecheck`, `test`, and `lint` say to add a dependency it declares ([60b64f2](https://github.com/fuzdev/gro/commit/60b64f2))
  - `package_json_load` fails on one with `parse` `false` too, which skips only the schema; a missing file is still empty
  - `package_json_load`, `project_has_dependency`, and `project_has_sveltekit_app` lose their `log` parameter, and `TestDeps` its `log`
- feat: on gro, a run granted `cargo` or `git` needs fewer flags ([c611ab5](https://github.com/fuzdev/gro/commit/c611ab5))
  - `cargo`, rustup's included, needs only `--allow-run=cargo` and its writes (`--allow-run-write=cargo:target`): it reads its config files, registry, git checkouts, and toolchains, never `credentials.toml`, and runs what it builds
  - `pass_env` needs no `--allow-run-env=` for `GIT_*`, `XDG_CONFIG_HOME`, and `SUDO_UID` for `git`, `CARGO_HOME` and `CARGO_TARGET_DIR` for `cargo`, and `RUSTUP_HOME` and `RUSTUP_TOOLCHAIN` for a rustup program
  - a config, toolchain file, or cache of theirs that the box can't read, or that a link leads somewhere the project or its repository could choose, refuses the run, exit 2, naming it
- **breaking** refactor: remove what nothing used ([9ac6eaf](https://github.com/fuzdev/gro/commit/9ac6eaf))
  - `map_child_process_output`
  - the `api_version` of `github_fetch_commit_prs`
  - the `cwd` of `install_with_cache_healing` and its `NpmCommandRunner`
  - the directory check of `resolve_input_files`, whose `search` must return only files
  - the error for the old `gro/` prefix, so `gro gro/check` gets the one any path does
- **breaking** deps: upgrade to `@fuzdev/tsv@0.12.0`, and gro's tsv crates with it ([9df1013](https://github.com/fuzdev/gro/commit/9df1013))
  - `parse_imports_typescript` and `parse_imports_svelte` from `@fuzdev/gro/tsv.ts` return the requests under `records`, not `imports`
  - a `TsvError`'s `kind` is `'too_deep'` for a source past tsv's depth limits, which was `'parse'`
  - `gro format` and the type strip reject code tsc rejects that 0.10 took: a comma expression after `export default`, a bare `??` beside `||` or `&&`, a declaration as an `if`'s lone body, and a parenthesized pattern in a destructuring assignment, among others
  - `gro format` rejects a `//` in CSS, and in Svelte a space between `/` and `>` and an invalid component name, and settles in one pass on more layouts
  - `gro eval`'s envelope names tsv 0.12.0's commit as `runtime.tsv_rev`

### Patch Changes

- fix: `gro build`'s cache covers an output named `build.json`, which it skipped, so changing or deleting one no longer leaves the cache valid ([7f7bd0a](https://github.com/fuzdev/gro/commit/7f7bd0a))
- fix: `git_pull` and `git_fetch` name no branch when one called with none fails, as `gro upgrade`'s pull does, not `branch 'undefined'` ([0892e6d](https://github.com/fuzdev/gro/commit/0892e6d))
- fix: the Node loader hands a `type: 'json'` import to Node as JSON, where it ran the text as code, so a file that isn't JSON is refused by name, a `__proto__` key is the object's own, and the object is the one `require` gives ([96a1a45](https://github.com/fuzdev/gro/commit/96a1a45))
- fix: the order of generated task registries, of `gro task`'s listing, and of `find_test_files`' results no longer depends on the machine's locale, so `gro gen` may reorder a registry once ([569612b](https://github.com/fuzdev/gro/commit/569612b))
- fix: on gro, the `--allow-run-env` hint no longer offers a glob covering cargo's registry tokens, like the `CARGO_*` that 0.243.0 hinted, so a script that took it should name the variables instead; the refusal says which variables the glob covers pass with no flag ([de0e674](https://github.com/fuzdev/gro/commit/de0e674))
- fix: a task's unexpected error no longer suggests running `npm install` and `gro clean` ([6c4a36d](https://github.com/fuzdev/gro/commit/6c4a36d))
- fix: an unknown task name is always reported as one, where it gave a stack when `src` or `src/lib` is a file or the hinted path can't be read, and on gro, in a project that installs no Gro, named a missing peer of Gro's ([fa7e2e0](https://github.com/fuzdev/gro/commit/fa7e2e0))
- fix: `gro upgrade` keeps a dep declared by a tag, like `next`, on that tag, and reads a prerelease's tag from its words (`rc` in `19.0.0-rc-66855b96-20241106`); a hyphen range, a numeric prerelease, and a range whose prerelease isn't in its first version, like `^1 || ^2.0.0-rc.1`, go to `latest`, where it asked npm for a wrong version ([3a47a57](https://github.com/fuzdev/gro/commit/3a47a57))

## 0.243.0

### Minor Changes

- **breaking** feat: `binary_main`'s `BinaryMainDeps` takes the values gro reads or decides natively as one `plan: BinaryMainPlan` (`home`, `log_level`, `version`, `cli_name`, `command_line`, `node_command`, `vitest_module_cache`, `diffs_policy`, `listed_task`), which gro's generated entry writes as JSON, beside the host modules and `import_url`; an unset `home` or `log_level` is `null`, not `undefined` ([0499676](https://github.com/fuzdev/gro/commit/0499676))
- **breaking** feat: an `FsPaths` opens a directory it acts in by its own real path with `fs.open_dir`, inside the project too, the project directory itself still `project`, so on gro a directory a narrow flag grants, like `--allow-write=out`, is written through `open_dir_path`, `search_path`, `copy_path`, `empty_dir_path`, and `remove_path`; `open_dir_path` returns `Promise<FsDir | null>`, the directory's handle, in place of an `FsOpenedPath`, `null` for a missing directory inside the project too, and throws `not_a_directory` for a file or a path beneath one; `copy_path` runs beneath the nearest common directory wherever both paths are; `remove_path` opens the parent as `open_dir_path` does, throwing `not_found` for a missing parent unless `missing_ok`; `open_path` is unchanged ([ca88386](https://github.com/fuzdev/gro/commit/ca88386))
- deps: peer on `@fuzdev/fuz_schema` `>=0.8.0`, whose renames `changeset_helpers.ts` and the builtin tasks' gen take up (`literals`, `resolve_schema_meta`), and on `@fuzdev/fuz_util` `>=0.88.0`, the first that reads them ([c634f4a](https://github.com/fuzdev/gro/commit/c634f4a))
- **breaking** feat: a command of Gro's refuses an arg spelled as a grant flag (`-A` or starting `--allow-`) after the command word and before the first `--`, on the Node gro and gro alike, before the config loads: after a `gro task` path, where it was handed to the task as its own arg, and among a builtin's own args, which its `Args` refused without saying where the flag goes; the Node gro's `gro run` refuses one before its script path the same way; the refusal names the command with every grant flag right after the command word, like `` `--allow-env=HOME` is the command's own arg where it is, not a grant: grant flags go right after the command word, like `gro task --allow-env=HOME src/x.task.ts` ``; so before the first `--` the `--allow-` prefix is reserved for grant flags, and a task's own flag can't start with it (a snake_case `--allow_dirty` is the task's); `gro run`'s args after its script path, and everything from the first `--`, are unchanged ([d92984a](https://github.com/fuzdev/gro/commit/d92984a))
- **breaking** refactor: the per-run values a run hands its tasks are one `InvokeTaskDeps` (`GroHandles`' `fs_paths`, `import_module`, `env`, `spawn`, `stdout`, `stderr`, with `raw_rest_args`, `platform`, and `plan`), taken first by `invoke_task(deps, task_name, args, options)`, `run_task(deps, task_meta, args, options)`, and `invoke_cli(deps, task_args, config)`; `InvokeTaskOptions` and `RunTaskOptions` keep only what differs per invocation; `create_builtin_host(handles, grants)` takes one `GroHandles`; `BuiltinHostRoot` and `BuiltinHostInvocation` are removed; `GroPlatform` keeps what differs between runtimes, and `vitest_module_cache`, `diffs_policy`, and `listed_task` move to the new `CommandPlan`, `GroMainDeps.plan`; `GroMainDeps` extends `GroHandles` in place of its `host_root` ([a69726a](https://github.com/fuzdev/gro/commit/a69726a))
- **breaking** fix: the Node loader registers its hooks with `module.registerHooks` in place of the deprecated `module.register`, so Node's DEP0205 warning is gone: `register.js` and the `--import` that `gro run`, `gro_plugin_server`, and the Node gro pass import the loader's sync `resolve` and `load`, and a `require()` of a project file passes through them to Node untouched; `.svelte` and runes module compiles, Svelte's preprocessors, and the `$app/paths`, `$app/env`, and `$app/env/*` shims run on a worker thread the loader starts for the first module that needs the Svelte config, blocking until it answers, so a run that loads none never loads Vite or `svelte/compiler`; a Vite config whose imports reach `$app/paths`, `$app/env`, or `$app/env/*` is refused naming it, where it waited on itself; a program that registered Gro's loader itself with `module.register()` now registers its `resolve` and `load` with `module.registerHooks`, which covers only its own thread and not the loader's worker, or passes `--import @fuzdev/gro/register.js`, whose hooks the worker runs too; a `process.exit` in a preprocessor or the Vite config now fails the load in place of exiting the process, and a component imported by `src/env.ts` or by a preprocessor is refused, since it would compile inside the worker; the worker inherits the process's Node options but `--input-type`, so a program's own `--import` preload runs again in it ([2e06315](https://github.com/fuzdev/gro/commit/2e06315))
- feat: on gro, a fallback the project's files or the host decide is refused by default, exit 2, before anything runs: `GRO_FALLBACK` unset now means `command`, and `GRO_FALLBACK=all` takes every fallback, as unset did ([c145d90](https://github.com/fuzdev/gro/commit/c145d90))
  
  **breaking** in a project that installed another version of `@fuzdev/gro`, every command of Gro's, a bare `gro` and `gro -v` and those that otherwise run on the Node gro like `dev` included, is refused: `gro check` prints `error: gro refuses running the project's Node gro, which its files pick, unless GRO_FALLBACK=all: …` and names the ways through: install `@fuzdev/gro` at gro's version, run the project's own Node gro (`node_modules/.bin/gro check`), or set `GRO_FALLBACK=all`. On a kernel without Landlock's sixth ABI (below Linux 6.12, Landlock off, or a seccomp filter refusing its calls), a command of Gro's that would run on gro, a bare `gro` and `gro -v` included, prints `error: gro refuses running the project's Node gro, which confines nothing, in the kernel box's place, unless GRO_FALLBACK=all: …` (or, where the project installs none, the install it needs), and `gro run` prints `error: gro run refuses to run in no kernel box, where only the runtime's own checks hold its grants, unless GRO_FALLBACK=all: …`, as it does on a build with no snapshot; set `GRO_FALLBACK=all` to run them on the Node gro, or `gro run` in no box, as before. A fallback the command line decides, like `dev`, `build`, or a project task the policy file doesn't list, runs on the Node gro as before, below the floor too, unless the project installed another version of `@fuzdev/gro`; `gro run -A` is unchanged.
- deps: upgrade to `@fuzdev/tsv@0.10.0`, and gro's tsv crates with it; `gro format` and `format_file` follow Prettier 3.10 and prettier-plugin-svelte 4.2 (parens around instantiation operands and `a < b` under `>`, hung `yield` and sequence operands, a `;` after a `prettier-ignore`d statement, blank lines between dangling comments), keep more comments where they were written, and keep the gap around `+` and `-` as written in every CSS math function, so `gro format --check` can flag files formatted by 0.9; the parser accepts more valid Svelte; the type strip places a class body's redundant `;` as ts-blank-space 0.10 does, on gro, and in the Node loader's `.svelte.ts` strip; `gro eval`'s envelope names tsv 0.10.0's commit as `runtime.tsv_rev` ([23698a3](https://github.com/fuzdev/gro/commit/23698a3))

### Patch Changes

- fix: on gro, a command of Gro's whose project root, the working directory, is or holds the home directory is refused, exit 2, as `gro run`'s already was, since its box reads the root whole: a stray `~/package.json` no longer lets `gro check` from the home directory read all of it ([a3b34c8](https://github.com/fuzdev/gro/commit/a3b34c8))
- fix: on gro, the hint after an fs refusal the run grants says a handle keeps the grant it was opened with, as `fs.project` keeps the project's, and the hint after a symlink leaving its root says to keep the link relative within its root, or open its target's directory by its own path with `fs.open_dir`, under a flag naming it where no root already holds it; a package's says to accept the target's directory in the project and open it there ([ca88386](https://github.com/fuzdev/gro/commit/ca88386))
- fix: on gro, a grant flag's directory or program name that is `~` or starts with `~/` is refused, exit 2, naming `$HOME`, where it resolved to a directory named `~`; under a task `gro.policy.json` lists, a refusal whose fix is the Node gro says to drop the task's entry, so `gro task` falls back to it, when the project has a Node gro; a refused write that would make a new entry at the project's top level in the run's box hints the box's rule; the walls note says a tool's failure may be its own; `gro --help` says what `gro policy` shows ([897aa2b](https://github.com/fuzdev/gro/commit/897aa2b))
- feat: on gro, a run's hints end with `hint: grant flags go right after the command word, before any path or other arg`, once, when any of them names a grant flag to add ([68fbfc7](https://github.com/fuzdev/gro/commit/68fbfc7))
- feat: on gro, a boxed run that a signal ends while a tool it started runs, or whose tool ends by Ctrl-C (a watch mode quit), prints one note that a boxed tool that looked stuck may have been waiting on the network or an unreadable directory, in place of nothing or the full walls note; a tool's real failure still gets the walls note ([1991396](https://github.com/fuzdev/gro/commit/1991396))
- fix: on gro, a `queueMicrotask` callback's throw is the run's error, as on Node: an `import()` started in its drain no longer runs its handlers or evaluates its module, and the throw is no longer reported as `Uncaught (in promise) null`; a rejection no one handled from that drain, a timer due by the next turn, or a task's handler no longer runs before it or replaces it, and the first uncaught error dispatched stays the one reported ([90bd732](https://github.com/fuzdev/gro/commit/90bd732))
- fix: on gro, a package's import of a host module refused under a command of Gro's no longer ends with `. Fix: run this on the Node gro (…)`, which suggested dropping all confinement to get past one refusal: the message ends with what `gro.policy.json` would have to accept; where no entry can name the package, but for a `node_modules` that couldn't be read, with a fix: `. Fix: hand the package what it needs from the project's code`, or for a package that isn't in the project root's `node_modules` by the name it was imported by, `. Fix: install it in the project root's node_modules and import it by that name first, or hand it what it needs from the project's code`; or, for a grant it can't accept for a package yet, like `env` or `spawn`, under every command and `gro run` alike, `can't accept 'env' for a package yet. Fix: hand the package what it needs from the project's code, or use a version of '<name>' that doesn't import it` ([c85dbaa](https://github.com/fuzdev/gro/commit/c85dbaa))
- fix: on gro, a run-env refusal names every variable a program's `pass_env` asks that `--allow-run-env=` doesn't forward, not only the first, and its hint names a glob whose prefix holds a letter or digit and ends in `_` (`CARGO_*`), single-quoted for a shell ([4614023](https://github.com/fuzdev/gro/commit/4614023))
- feat: on gro, a `SIGINT` or `SIGHUP` a process sends a run, like a supervisor's `kill -INT` of gro alone, is passed on to the children in the run's own group, as a `SIGTERM` already was, so a tool like a watch mode no longer outlives it; the terminal's Ctrl-C or hangup, which reaches those children already, isn't passed on, so a tool never gets it twice; the Node gro, which can't tell the two apart, still passes neither on ([722cf5b](https://github.com/fuzdev/gro/commit/722cf5b))
- fix: `gro test` exits with Vitest's exit code when Vitest fails, like `130` for a watch mode quit with Ctrl-C, where it exited `1`, and for Vitest killed by a signal `128` plus its number, as `gro run` does for its script; `to_spawn_result_exit_code` in `cli.ts` is that code for a `SpawnResult` ([524827c](https://github.com/fuzdev/gro/commit/524827c))

## 0.242.0

### Minor Changes

- Update dependencies (BREAKING CHANGES) ([21db3d6](https://github.com/fuzdev/gro/commit/21db3d6))
  
  Breaking dependency changes:
  - @fuzdev/fuz_util: 0.85.0 → 0.87.0 (minor)
  - svelte-docinfo: 0.18.1 → 0.20.1 (minor)

### Patch Changes

- fix: `gro eval --timeout` stops JS that starts after the stop, like an uncaught error's getters its report reads, where a getter read after the stop ran unbounded ([149e62d](https://github.com/fuzdev/gro/commit/149e62d))
- fix: `gro eval --timeout` stops a run waiting with no JS running, as on a `WebAssembly.compileStreaming` whose source never settles under `--jit`, at the deadline as `timeout`, where it waited forever; the drain, a top-level `await`, and a driver's evaluation, call, and `after_drain` each race the deadline ([c054383](https://github.com/fuzdev/gro/commit/c054383))
- fix: on gro, a first `import()` of a builtin runs none of its caller's queued jobs inside the call, as Node orders it; a `.then` queued just before the call in a timer had run when the call returned ([a7b6bcc](https://github.com/fuzdev/gro/commit/a7b6bcc))
- fix: on gro, an `import.defer()` of a module whose async dependencies settle in a later turn resolves with the deferred namespace; it had aborted the process ([f29d426](https://github.com/fuzdev/gro/commit/f29d426))
- fix: `gro run` and `gro eval` report an event listener's throw where Node does, from a next tick: once the microtask queue is empty when the dispatch ran in a microtask or the evaluation of the entry's module graph, so the microtasks queued after it and the code after a later `await` run first, and before a timer callback's microtasks when it ran there; a module's own throw from the same drain is reported over it, except on `gro run` when a timer resumed the module's evaluation and another timer is due after it in that turn, where Node still reports the module's; a listener's throw is reported over the rejections no one handled; in a module an `import()` loads, the throw is still reported before the microtasks its evaluation queued, where Node runs them first, and over that module's own throw when the importer awaits the `import()`, where Node reports the module's ([c1db54b](https://github.com/fuzdev/gro/commit/c1db54b))
  
  fix: `gro eval` can now fail as `timeout` or `heap` rather than `module_threw` when its JS keeps running after a listener's throw, since the throw is reported only once the microtask queue drains
- fix: `gro run` and `gro eval` report a module's top-level throw over the rejections of the jobs that ran in the same drain, as Node does, where a job's rejection came first; and they report a drain's unhandled rejections before the next turn's timers and tasks run, so a rejection handled only in a later turn (a `.catch` attached in a 0 ms timer) now fails the run, as on Node ([ebc6eec](https://github.com/fuzdev/gro/commit/ebc6eec))
- fix: `gro policy`'s last line names a `gro run` script among what it doesn't see, because the diff walks none, so an acceptance only a `gro run` script needs prints as needed by nothing gro runs: `this lists what files import by name, a review signal; it doesn't see what a module is handed by a call or a re-export, what a computed import() or a patched intrinsic reaches, an unlisted task, a gro run script, or a file changed after it ran` ([5701478](https://github.com/fuzdev/gro/commit/5701478))
- fix: `gro.policy.json` takes a package key only in npm's ASCII form, of letters (either case), digits, `.`, `_`, `~`, and `-`, each part starting with a letter or a digit, scoped or not, so a bidi control, a non-ASCII lookalike, or a blank filler can't make a key read as another; a file with any other key is refused, exit 2, `error: <path>: packages["<key>"] names no package: a key is a package's whole name in npm's ASCII form, of letters, digits, '.', '_', '~', and '-', each part starting with a letter or a digit, scoped or not`, and a copy installed under such a name is one no entry can name, in `gro policy`, `gro check`'s diff, and a run's link check ([178ceac](https://github.com/fuzdev/gro/commit/178ceac))

## 0.241.0

### Minor Changes

- feat: `gro check` on gro diffs `gro.policy.json` against what gro runs from the project before anything else of it runs, failing (exit 1) when a package needs what an entry of the file could accept, with no file as with one, and printing apart, without failing, what no edit to the file accepts (`env`, `spawn`, a host module not on gro yet, a copy no entry can name) and what the file accepts that nothing needs; when packages may be accepted `env` or `spawn`, those rows start failing it too. `--no-policy_diff` skips the diff, saying so where the project has a file, and the Node gro's `check` says in one line that it didn't diff a file the project has. `gro policy` prints what no edit to the file accepts in its own section, `needs what gro.policy.json can't accept:`, and every chain marks its `import()`s, `import() ` before a module one imports and ` by import()` after an import that is one. `GroPlatform`, `BinaryMainDeps`, and a builtin's context gain `diffs_policy`, and `check`'s `CheckOptions` take it. ([cc464a1](https://github.com/fuzdev/gro/commit/cc464a1))
- feat: the CLI configures fuz_util 0.85's `Logger`, which reads no `process`, from its root on both gros: `gro_main` colors the `Logger` and `st` once, as `style_text_ansi`, only when both output streams' `colors` are, and sets every logger's level from `PUBLIC_LOG_LEVEL`, which `invoke.ts` reads as it reads `HOME` and gro reads natively, so no run is granted it; a non-empty value other than `off`, `error`, `warn`, `info`, or `debug` fails before the config loads, exit 1, with `` `PUBLIC_LOG_LEVEL` is 'x', not one of off, error, warn, info, debug ``. On gro the logger no longer colors into a pipe or under `NO_COLOR`, `PUBLIC_LOG_LEVEL` now applies, and with it set non-empty a bare `gro` and `gro -v` run Gro's CLI rather than answering natively. On the Node gro `st` follows the same rule in place of Node's `styleText`, so on a terminal `CLAUDECODE` now leaves it plain, `CI` or a low-color `TERM` no longer does, and a redirected stderr leaves both plain. `gro typecheck` strips svelte-check's colors where its output isn't colored. A `gro run` script, and a project's Vitest workers, run in processes of their own whose fuz_util `Logger` gro doesn't configure: each calls `configure_log_from_env` or `configure_log_level` itself. Upgrade fuz_util and Gro together: an older Gro with fuz_util 0.85 leaves its logger plain and ignores `PUBLIC_LOG_LEVEL` ([e3608a7](https://github.com/fuzdev/gro/commit/e3608a7))
  
  **breaking** the `@fuzdev/fuz_util` peer is `>=0.85.0`. `configure_colored_output_with_path_replacement` is renamed `map_child_process_output_cwd` and takes a required last argument, whether to keep the output's colors. `GroMainDeps` and `BinaryMainDeps` require `log_level`, `PUBLIC_LOG_LEVEL` as the root read it or `undefined`. `VITEST` no longer quiets anything: a Vitest setup that wants quiet logs calls `configure_log_level('off')`.
- feat: `ProcessOutput` gains `colors`, whether output to the stream is colored. On gro it's the console's own decision for the stream, fixed when the run starts. On the Node gro it's the same rule (`FORCE_COLOR`, then `NO_COLOR`, `NODE_DISABLE_COLORS`, `CLAUDECODE`, or `TERM=dumb`, then whether the stream is a terminal), its variables read once, on the first read of `colors`, and Node's own console can color differently. A `gro run` script can color its output as the console does without granting the color variables, and a hand-written `ProcessOutput`, like a test's mock, needs the member ([455a226](https://github.com/fuzdev/gro/commit/455a226))
- deps: upgrade to `@fuzdev/tsv@0.9.0`, and gro's tsv crates with it; `gro format` and `format_file` take its formatting fixes (it keeps more comments and blank lines and lays out some rare constructs differently, such as a long Svelte `{#each}` key or a nested conditional type's object), so `gro format --check` can flag files formatted by 0.8; a `// prettier-ignore` or `// format-ignore` at the end of a statement's line now keeps that statement as written, and repeated or reordered modifiers (`static public readonly`) parse and format in canonical order; sources tsv 0.9 newly rejects (see its changelog) now fail where they are parsed: an unknown pseudo-class's malformed argument and an invalid `<svelte:options>` fail Svelte and CSS formatting and a Svelte module's import parse, and `accessor` on a class method fails TypeScript formatting, the import parse, and the type strip (where the Node gro's import graph warns and keeps its last edges); `gro eval`'s envelope names tsv 0.9.0's commit as `runtime.tsv_rev` ([a3ffaff](https://github.com/fuzdev/gro/commit/a3ffaff))

### Patch Changes

- fix: when a task's boolean arg fails validation because the args parser took the arg after the flag as its value, as `gro format --check 'src/**/*.ts'` reads the pattern as `check`'s value, the issue adds `; a flag takes the arg after it as its value, so put --check after the task's other args` ([116afa5](https://github.com/fuzdev/gro/commit/116afa5))
- fix: on gro, the run's kernel box refuses to go up, exit 1, while the process holds a file above stderr open for writing, which Landlock, checking only an open, would leave writable past its walls; the refusal names each file and its descriptor, like `the process holds /tmp/x open for writing (descriptor 9), …`, and a correct run never prints it, since the box's first step closes every inherited descriptor and gro opens none for writing before the box ([981ee65](https://github.com/fuzdev/gro/commit/981ee65))
- fix: no boxed run writes the project's `gro.policy.json`: the run's kernel box gives it no rule under `gen`, `format`, `sync`, a task the policy file lists with `gen` or `format`, `--allow-write=.`, or `--allow-run-write=<program>:.`, finding it by its device and inode rather than its name, so a genfile, a listed task, or a tool can't change what the next run accepts or lists; the box's refusal says `(but .git, node_modules, the dot-entries, symlinks, hard-linked files, gro.policy.json)` of the entries it writes, and names `gro.policy.json` among what stays read-only where the project has one ([226ed64](https://github.com/fuzdev/gro/commit/226ed64))
- fix: on gro, no command's closure holds the install role (`npm_cli`), so a boxed `gro sync` can no longer start npm from its config or genfiles unless `--allow-run=npm` grants it; a command that installs, like `gro sync --install` or `gro check --install`, still runs on the Node gro, as before ([7d64f2d](https://github.com/fuzdev/gro/commit/7d64f2d))
- fix: on gro, a failed fs `copy` or `rename` the OS reports gives its error a cause naming both ends, `<from> -> <to>: ` before the OS's words, as the Node module's cause names them, so a refusal at the destination, whose error names `from`, says where it was going; the error's path is unchanged ([c0f3926](https://github.com/fuzdev/gro/commit/c0f3926))
- fix: `gro deploy` refuses a `--source` or `--target` that git would read as more than one name before any git call, where a bad `--target` was refused only after checking out and pulling the source; `git.ts` exports `assert_git_ref_name`, the check every function there runs on a branch or tag name. The refusals of a target needing `--force` or `--dangerous` now come before the deploy directory's checks, as they read only the args ([76096a1](https://github.com/fuzdev/gro/commit/76096a1))
- fix: in `gro eval`, the stand-ins for `Intl.DateTimeFormat.prototype.format`'s getter, the function it returns, and `formatToParts` have the originals' name, length, and constructibility: methods with no `prototype` that can't be constructed ([0df733d](https://github.com/fuzdev/gro/commit/0df733d))
- fix: in `gro eval`, a Node built-in's refusal no longer offers Gro's host module, which eval refuses, or the Node gro, which has no `eval`: a project's module is told `Fix: an eval's module imports neither a Node built-in nor a host module, so compute the value without 'node:fs'`, and a package's `Fix: use a version of '<pkg>' that doesn't import it`; the error's kind and exit code are unchanged ([96dd1a7](https://github.com/fuzdev/gro/commit/96dd1a7))
- fix: the kernel box's refusal of git's files says which of git's reads the file is in: the project's `.git`'s, the home config's, or a default home config (`~/.gitconfig`, `git/` in `~/.config` or `XDG_CONFIG_HOME`) that `GIT_CONFIG_GLOBAL` or `XDG_CONFIG_HOME` overrides, which a program reads when the variable doesn't reach it; a linked worktree's `commondir` that isn't a regular file is named as the file it is ([2dc299a](https://github.com/fuzdev/gro/commit/2dc299a))
- fix: on gro's runtime, the console hands a value's inspection method (`Symbol.for('Deno.customInspect')` or `Symbol.for('Deno.privateCustomInspect')`) an opaque token for the objects enclosing the value, never the objects, and the console's color tables are read-only; a `seen` option that isn't a live token is ignored, so a method that reads `seen` as an array fails, and a program's `Deno.cwd` is no longer called ([e4493a9](https://github.com/fuzdev/gro/commit/e4493a9))
- perf: `gro run`, `gro eval`, and a command of Gro's on the binary start without loading `URLPattern`, the streams, `Blob` and `File`, or the compression streams: each group is an accessor on the global object (and `URL.createObjectURL` and `URL.revokeObjectURL` on `URL`) until a program first gets or sets one, which loads the group's code from the binary's code cache and makes each the data property it was before, so a start runs fewer instructions and a program sees the accessor's descriptor before its first use; a use that first loads this code with too little stack left throws a `RangeError` and loads nothing ([891809a](https://github.com/fuzdev/gro/commit/891809a))
- fix: on gro, a throw in an event listener no longer stops the run inside `dispatchEvent` with an internal `TypeError` about `dispatchEvent` in place of the program's error: the dispatch finishes, the listeners after it running, and at the next microtask checkpoint `gro run` reports the program's own error as uncaught (`error: Uncaught Error: …`, exit 1) and `gro eval` fails `module_threw` with it; Node also reports it after the dispatch, once the microtask queue is empty where the dispatch ran in a microtask (an ES module's top level, or after an `await`), and before any queued microtask where it ran in a callback the event loop calls, such as a timer's, where gro reports it at the throw's place in the queue either way ([b62dc43](https://github.com/fuzdev/gro/commit/b62dc43))
- fix: a `package.json` that the config's `map_package_json` returns and that fails the schema is a `TaskError` saying the config's `map_package_json` returned it, followed by the issues, its `cause` the `SchemaError`, where it was a plain `Error` printed with its stack ([3573016](https://github.com/fuzdev/gro/commit/3573016))
- fix: on gro, the natively answered `gro` and `gro -v` color as the console decides for both streams, plain when piped or under `NO_COLOR` and colored under `FORCE_COLOR=1` or on a terminal, where they colored the logger's label always; colored, they print the bytes Gro's CLI prints, the builtins' names cyan and the usage headings gray ([b4ab2fd](https://github.com/fuzdev/gro/commit/b4ab2fd))
- fix: on the Node gro, `net.fetch` follows the caller's `signal`, from `init` or else the input `Request`, into a signal it derives, so an abort reaches the send, each redirect hop, and the response's body even when the caller's own earlier listener calls `stopImmediatePropagation`, where on Node 24 the fetch hung, as a read of the response's body did; the rejection is still the signal's reason ([8259dd7](https://github.com/fuzdev/gro/commit/8259dd7))
- fix: the Node-only builtins' printed styles (`build`, `deploy`, `publish`, `changeset`, the build cache, and `library_load`'s) go through fuz_util's `st`, so they color as the CLI decides rather than by Node's `styleText`, and what they printed dim (`\x1b[2m`) now prints gray (`\x1b[90m`), as fuz_util has no dim style ([b59779a](https://github.com/fuzdev/gro/commit/b59779a))
- feat: on gro, `gro policy` now diffs `gro.policy.json` against what gro runs in the project, before it lists the installed packages. ([dc6a91e](https://github.com/fuzdev/gro/commit/dc6a91e))
  
  What gro runs is `gro.config.ts`, the genfiles under `src`, the listed tasks, and Gro's own `binary_main`, which every command runs. Each is walked as a command resolves it, through Gro's embedded library into the packages it reaches.
  
  The diff tells what the project's own modules reach. It names each package and kind of grant that needs acceptance, with the chain of imports that reached it, and what the file accepts that nothing gro runs needs. It shows each entry that fails on gro, with the modules on the way printed as a tree and a short reason for each refusal, a missing or out-of-range peer of Gro's as one row. When nothing differs, one line says the file matches. What's refused only if an `import()` runs, and the `import()`s of a computed name, follow.
  
  In the listing, a package it couldn't look for reads `(not found, because <reason>)`. A project with no `gro.policy.json` now says so, instead of saying the file accepts no package. The last line now reads `this lists what files import by name, a review signal; it doesn't see what a module is handed by a call or a re-export, what a computed import() or a patched intrinsic reaches, an unlisted task, or a file changed after it ran`. A refused import's message now says why no entry can name its package with "because" where it said "since".
- fix: a `gro.policy.json` with more than one link is refused before anything runs, exit 2, by `gro run`, every command gro runs, and `gro policy`: `error: <path>: it has another name (a hard link), and a run that can write that name could change the policy`; one whose link count reads 0, as a file unlinked while gro reads it or one on a filesystem that counts no links, is refused the same way: `error: <path>: its link count reads 0, so gro can't tell whether it has another name` ([8bf58f7](https://github.com/fuzdev/gro/commit/8bf58f7))
- fix: `print_command_args`, the `[running command]` log line before a CLI runs, quotes each arg as a shell reads it back and escapes control characters, so `git commit -m 'a b'` prints as it would be typed, and it takes a `ReadonlyArray` ([f4d61e7](https://github.com/fuzdev/gro/commit/f4d61e7))
- fix: on the Node gro, `fs`'s `read_text_sync` refuses a file past `2 ** 31 - 1` bytes with `io_error` before reading it, as `read_text` and gro do, where it read the file into memory until Node refused the string or the process ran out of memory ([24ed542](https://github.com/fuzdev/gro/commit/24ed542))
- fix: on the Node gro, the hint for `gro run --x 3 -- a.js` is `gro run a.js --x 3`, dropping the `--` before the script's path, which the script would have received as an arg ([73b8ec9](https://github.com/fuzdev/gro/commit/73b8ec9))
- fix: on the Node gro, `gro run` with no file, or with only `--`, is a usage error, `a file to run is required: gro run <file> [<args...>]`, exit 2, as on gro, where it logged its usage and exited 0 ([74230c8](https://github.com/fuzdev/gro/commit/74230c8))
- fix: `spawn`'s refusal of a program name outside the project, absolute or climbing above it, names `spawn.program_in` as the way to run one beneath an fs handle's directory ([548271e](https://github.com/fuzdev/gro/commit/548271e))
- fix: on the Node gro, `spawn`'s `stdin` data and a started child's `stdin.write` refuse a view of a detached buffer with gro's `TypeError`, `stdin can't write a view of a detached buffer`, where V8's message came through, `write` refusing it after `close` too; a view a resize left out of its buffer's bounds sends nothing, where it threw, as on gro ([527613f](https://github.com/fuzdev/gro/commit/527613f))
- fix: `gro sync` counts an `exports` object of conditions with no subpath key, like `{"types": "./index.d.ts", "default": "./index.js"}`, as one export, the root's, logging `updated package.json exports with 1 total export` where it counted each condition ([084346b](https://github.com/fuzdev/gro/commit/084346b))
- fix: `WebAssembly.compileStreaming` and `WebAssembly.instantiateStreaming` on the binary, in `gro run`, a command of Gro's, and `gro eval --jit`, reject with a `TypeError` naming the fix (compile the module's bytes with `WebAssembly.compile` or `WebAssembly.instantiate`), since there is no `Response` global, where the process aborted (exit 134); a source that rejects rejects them with its own reason ([aad760e](https://github.com/fuzdev/gro/commit/aad760e))

## 0.240.0

### Minor Changes

- feat: on gro, a `.json` file imported `with {type: 'json'}` loads as a JSON module, its one export the `default` V8's JSON parse makes, through the same resolution, file identity, size cap, and box as any module, by a static import and `import()` alike, in `gro run`, a command of Gro's, and `gro eval`, and `import.meta.resolve('./data.json')` returns its URL. A `.json` file imported with no `type` is refused naming `with {type: 'json'}`, a `type` of `'json'` on any other file is refused, where Node loads a `.ts` file as a TypeScript module, ignoring the type, and a JSON module that fails to parse is a `SyntaxError` led by its path, as Node's is. An entry in no project imports one only from a directory `--allow-read=` names, and `gro policy`'s census parses no `.json` file ([what loads](https://github.com/fuzdev/gro/blob/main/src/docs/run.md#what-loads)) ([5dbe80d](https://github.com/fuzdev/gro/commit/5dbe80d))
  
  **breaking** `gro eval`'s graph dump is version 3: a module's `format` can be `json`, and `graph_version` is `3`. A reader refuses a version it doesn't know, so fuz_eval refuses the dump until it reads version 3. In eval, a `.json` file imported with no `type`, which failed as a `resolve`, now fails as a `link`.
- feat: on gro, `gro task <path>` runs a project task that `gro.policy.json` lists under its new `tasks` key, `{"tasks": {"src/routes/post.task.ts": {"invokes": {"gen": {}}}}}`, in the run's kernel box, holding the grants of the CLI's row and of each builtin its entry lists (`format`, `gen`, `lint`, `test`, and `typecheck`), writes included; a task matches its key by its path as the Node gro names it, so `./src/...` and its absolute path match too. Its `invoke_task`, and that of every project task it invokes by path, refuses a builtin the entry doesn't list with a `TaskError` naming the entry, which fails the run even when the task catches it; this guards against careless code, not a task that calls `invoke_task` with options of its own. A task the file doesn't list still runs on the Node gro, its `note:` line now saying where the file could list it, under `GRO_FALLBACK=command` too. The policy file is now read by the verb's pre-pass, so one it doesn't take is refused before the kernel's probe, and refuses `gro task <path>` of an unlisted task as well; `gro run` reads it before checking for a snapshot. `GroPlatform` gains `listed_task: ListedTask | null`, `null` on the Node gro, and `BinaryMainDeps` gains `listed_task` ([authority](https://github.com/fuzdev/gro/blob/main/src/docs/authority.md#its-tasks)) ([2c50cf2](https://github.com/fuzdev/gro/commit/2c50cf2))
  
  **breaking** a policy file holding only `{}` is refused with `it accepts nothing: name "packages" or "tasks", or remove the file`, and an unknown top-level key's refusal names both keys; a custom `GroPlatform` needs `listed_task`; on gro, a task's or genfile's caught refusal of the Svelte config or the module graph, which only the Node gro has, now fails the run, exit 1.
- feat: on gro, `gro` alone and `gro -v` alone are answered natively, running no JS: after the pre-pass, the kernel's Landlock probe, and the policy file's read, as for every command, gro prints the bytes Gro's CLI printed on gro, its logger's label still colored, with the builtins' summaries from `src/builtin_grants.json`, which the genfile now writes with them ([runtime](https://github.com/fuzdev/gro/blob/main/src/docs/runtime.md#gros-workflow-on-the-runtime)). So neither loads the config or imports Gro's peers, and neither runs in the box: a bare `gro` or `gro -v` no longer fails for a config that fails to load, a project that doesn't install Gro's peers, a socket on stdio, what the box's plan refuses, or a build with no snapshot, and no longer prints the box's `note:` line for a `node_modules` that's a symlink to another checkout's. A policy file that's refused still refuses both, exit 2, a kernel below the box's floor still falls back to the Node gro, and every other spelling, like `-vx`, `--v`, or `-v` with another argument, runs Gro's CLI as before. The Node gro is unchanged. ([ecf36cf](https://github.com/fuzdev/gro/commit/ecf36cf))
- feat: a function `build_cache_config` runs only during `gro build`, once per build, so loading the config no longer calls or hashes it: every other command, the listing and `--help` included, skips its reads, and on gro a function that reads outside the project or an ungranted variable no longer fails the command; a static object's expressions still evaluate when the config loads, and the stored hash is unchanged, so existing `.gro/build.json` caches stay valid ([4728f04](https://github.com/fuzdev/gro/commit/4728f04))
  
  **breaking** `GroConfig.build_cache_config_hash: string` is replaced by `GroConfig.load_build_cache_config_hash: () => Promise<string>`, which resolves and hashes the value on its first call and returns that one promise on every call, so read it with `await config.load_build_cache_config_hash()`; a hand-built `GroConfig` sets it, like `() => Promise.resolve(EMPTY_BUILD_CACHE_CONFIG_HASH)`. `cook_gro_config` is synchronous, returning the `GroConfig` rather than a promise of it. `compute_build_cache_key`, `is_build_cache_valid`, and `create_build_cache_metadata` no longer take the config: each takes its deps and its options, and `BuildCacheKeyOptions` requires `build_cache_config_hash`, the loaded hash. A `build_cache_config` function that throws now fails `gro build` and the commands that invoke it (`check --build`, `publish`, `deploy`), inside the build, rather than every command as the config loads, with the reason `` `build_cache_config` in `gro.config.ts` failed: `` followed by the error's message and its causes, after its stack unless gro already reports it (a `TaskError`). Its exit code moves with it: where every command exited with the thrown error's own `exit_code` as the config loaded, `gro build` run directly now exits with a `TaskError`'s `exit_code` only, any other error exiting 1, and a nested build (`check --build`, `publish`, `deploy`) exits 1, as any nested task's failure does. When the config's hash fails together with a git read or the cache inputs, all settle first and print as one report: the reason `` `gro build` failed before building: `` followed by a line for each but one gro already reported, after the stacks of the unexpected ones, and `gro build` run directly exits with the config's `exit_code`, as when it fails alone. When several of the others fail without the config, the first in the build's order (the workspace check, the commit read, the cache inputs) is reported as when it fails alone, after the rest as gro reports each alone: an unexpected error's stack, a `TaskError`'s message, and nothing for one already reported.
- fix: `gro publish --no-sync` with an install warns that it ignores the sync option, as `gro build` and `gro dev` do, where it said it ran sync for install only ([ced25fc](https://github.com/fuzdev/gro/commit/ced25fc))
  
  **breaking** `BuildCacheMetadataOptions`, whose `build_dirs` no caller passed, is removed, and `create_build_cache_metadata` takes `BuildCacheKeyOptions` and always discovers the output directories
- feat: `test`, `lint`, `typecheck`, and `sync` take their handles from their `host`, their bodies `run_test`, `run_lint`, `run_typecheck`, and `run_sync`; a builtin's program grant, a `BuiltinProgramGrant`, is keyed by role, its tool's name with `_cli` (`eslint_cli`, `svelte_check_cli`, `typescript_cli`, `npm_cli`, `vitest_cli`, `sveltekit_cli`, `git_cli`), with the program's `name`, the only program the role runs, `local` for the project's own install in `node_modules/.bin`, never one on `PATH`, and `pass_env`, `omit_env`, and `env` for its environment; the `stdout` and `stderr` grants give the `host` the root's streams, and every task's `TaskContext` has `implicit_rest_args`, the forwarded section it reads as its own without naming a tool: the CLI's first section after `--` for the task the CLI invoked (none when it starts with `gro`), so `gro test -- --watch` and a project task run as `gro task <path> -- x` read theirs from the context rather than the process's args, and for a task another invokes none unless the invoking task's `invoke_task` passes one in its new `implicit_rest_args` option, as a wrapper forwarding its section to `test` does; every task's `TaskContext` also has `raw_rest_args`, a frozen copy of the CLI args from the first `--` on, the sections a task finds its tools' in with `to_forwarded_argv` ([1e86ffa](https://github.com/fuzdev/gro/commit/1e86ffa))
  
  **breaking** A builtin runs only its own tools, so the args and options that chose another program are removed: `gro lint --eslint_cli`, `gro typecheck --svelte_check_cli` and `--typescript_cli`, and `gro changeset --changeset_cli` and `gro publish --changeset_cli` are refused as unknown args; `GroConfig.pm_cli` is removed, npm being the package manager every task runs (the constant `PM_CLI_DEFAULT` is now `NPM_CLI`); `gro_plugin_sveltekit_app` takes no options, its `vite_cli` and the `GroPluginSveltekitAppOptions` type removed; and `gro_plugin_sveltekit_library`'s `svelte_package_cli` and `run_svelte_package`'s `svelte_package_cli` and `pm_cli` are removed. A different tool is a project task that wraps the builtin or replaces it. For oxlint, `src/lib/lint.task.ts` runs it, `const oxlint = find_cli(spawn, 'oxlint', {pass_env: 'all'}); if (!oxlint) throw new TaskError('oxlint is not installed'); if (!spawn_result_is_ok(await spawn_cli(oxlint, [], log))) throw new TaskError('oxlint found some problems');` (`find_cli`, `spawn_cli`, and `spawn_result_is_ok` from `@fuzdev/gro/cli.ts`, `spawn` from `@fuzdev/gro/spawn.ts`), and since `gro check` invokes the builtin `lint`, a project `src/lib/check.task.ts` with the builtin's `Args` runs `await invoke_task('check', {...task_args, lint: false}); if (task_args.lint) await invoke_task('src/lib/lint.task.ts');`, the scripts and CI running `gro task src/lib/check.task.ts`; the same shape swaps the type checker or the changeset CLI. A `BuiltinProgramGrant` requires `name`, and `host.programs.program` and `find` take the role alone. `GenContext.invoke_task` is removed, so a genfile generates and runs no task: work that invoked a task from a genfile moves to a project task that invokes it and then `gen`. `BuiltinHostRoot` requires `stdout` and `stderr`, `TaskContext` requires `implicit_rest_args` and `raw_rest_args`, so a hand-built context needs both, a `PluginContext` too, `RunTaskOptions` requires it, and `InvokeTaskOptions` and `InvokeTaskContextOptions` take it, `invoke_cli` setting it for the task it invokes. `to_implicit_forwarded_argv(task_name, cli_args, root, command?)` is removed: a task reads its section from its context, and `to_implicit_rest_args(raw_rest_args)` is how a root computes it, none when it starts with `gro`, a task dropping one starting with its own tool's name, as `test` drops `vitest`. `sveltekit_sync(finder)` and `sveltekit_sync_if_obviously_needed(fs_paths, finder, log)` take a `CliFinder` (`to_cli_finder(spawn, SVELTEKIT_PROGRAM_OPTIONS)` at a root), which finds the CLI only in the project's `node_modules/.bin`, in place of a `Spawn`, and no longer take the CLI's name or the install hint's package manager, `SveltekitSyncOptions` removed; `sveltekit_sync_if_obviously_needed` takes the logger it warns a skipped sync through. `install_with_cache_healing(programs, options)` and `install_with_cache_healing_or_throw(programs, options)` take an `InstallPrograms` (`to_install_programs(spawn)` at a root), whose `program()` builds npm, in place of a `Spawn` and the package manager's name; `to_install_program_options` is replaced by the data `NPM_CLI_PROGRAM_GRANT`. `to_git_program` takes a `Spawn` with its options, now required, or a builtin's `host.programs` with none, and `GitFinder` is the latter's `find` with the `git_cli` role, which a `Spawn` doesn't fit. `test.task.ts`, `lint.task.ts`, `typecheck.task.ts`, and `sync.task.ts` export `task` as a `BuiltinTask`, so run them by name or call their bodies with plain objects; by path they're refused. Importing `test.task.ts` or `typecheck.task.ts` no longer reads the working directory in its own module scope, their `dir` and `cwd` defaults made when the args are parsed.
- feat: `format`, `clean`, and `gen` take their handles from their `host`, their bodies `run_format`, `run_clean`, and `run_gen_task` over `FormatDeps`, `CleanDeps`, and `GenTaskDeps`; a builtin that loads the project's modules declares the `project_modules` grant, and its `host` holds the run's project loader as `import_module`, so `gro gen` loads genfiles through the loader every task loads through ([83f2a2f](https://github.com/fuzdev/gro/commit/83f2a2f))
  
  **breaking** `format.task.ts`, `clean.task.ts`, and `gen.task.ts` export `task` as a `BuiltinTask`, whose `run` needs the `host`, so call their bodies with plain objects or invoke the builtin with `invoke_task`. `create_builtin_host` takes `(root, grants, invocation)`, the invocation a `BuiltinHostInvocation` of `fs_paths` and `import_module`. `run_gen` takes `(gen_modules, base, root, format_file?)`, `base` the `GenContextBase` every genfile shares, which now includes `load_svelte_config`, called when a genfile reads `svelte_config`, so `gen.ts` no longer loads the Svelte config itself. `discover_dist_dirs` moved from `build_cache.ts` to `clean_fs.ts`. Each of the three now runs only by its name, so `gro task src/lib/format.task.ts`, `gro task src/lib/clean.task.ts`, or `gro task src/lib/gen.task.ts`, or a project file re-exporting its `task`, fails with a `TaskError` naming the builtin to run instead. Importing `format.task.ts` no longer reads the working directory, as `format` takes its source directory from its `host`'s `fs_paths`; `gen.task.ts` no longer reads it in its own module scope, its `root_dirs` default calling `cwd()` when the args are parsed, though it still imports the grant-free `cwd` host module, whose Node file checks the working directory when it loads.
- feat: a builtin task declares what it needs as its `task.grants` (`BuiltinTaskGrants` in `@fuzdev/gro/builtin_host.ts`: the fs paths, env names, and programs it reaches and the builtins it invokes), which the summaries genfile emits as `GRO_BUILTIN_TASK_GRANTS`, deep-frozen with null-prototype objects, and takes its handles from the `host` of its `BuiltinTaskContext`, cut by them from the root's `BuiltinHostRoot`, so it imports no host module: `env` narrowed and `programs` with `program` and `find` for the granted programs; `check` and `release` do, their bodies `run_check` and `run_release` over `CheckDeps` and `ReleaseDeps`, and a project task's context has no `host` ([759c04b](https://github.com/fuzdev/gro/commit/759c04b))
  
  **breaking** `InvokeTaskOptions` takes a required `host_root`, the root's `env` and `spawn` (the CLI's from the host modules), passed to nested tasks as `fs_paths` is, and `invoke_cli` takes it. `RunTaskOptions` takes `host_root` and `grants`, `null` for a project task. `BuiltinTaskEntry` has `grants`, and `task_registry_render_builtins` writes the table beside the summaries. `check.task.ts` and `release.task.ts` export `task` as a `BuiltinTask`, whose `run` needs the `host`, so call `run_check` or `run_release` with plain objects rather than `task.run` with a `TaskContext`, or invoke the builtin with `invoke_task`. A builtin runs only by its name: a task with `grants` run by path, like `gro task src/lib/check.task.ts`, or re-exported from a project task file, fails with a `TaskError` naming the builtin to run instead. `gro check` reads the forwarded args it checks for a `gro test` or `vitest` section from what `invoke_task` was given, where it re-read the process's args, and importing `check.task.ts` no longer reads the working directory.
- feat: make `gro check`'s lint step opt-in with `--lint` ([dca39f3](https://github.com/fuzdev/gro/commit/dca39f3))
  
  **breaking** `gro check` no longer lints by default: pass `--lint` to run the lint step, as CI's `gro check --workspace --build --lint` should, and `gro publish` now passes it to its check. The `no-lint` arg is gone from `check`'s `Args` (`--no-lint` still parses, as `lint: false`), so a wrapper that invoked `check` with `'no-lint': true` passes nothing or `lint: false`. Args forwarded to the linter, a `-- gro lint` section or a nonempty `-- eslint` one, fail without `--lint` rather than being dropped, and a plain `check`'s command closure no longer holds `lint` or ESLint's grants.
- feat: a `BuiltinInvokeGrant` marks an invoke `check: true`, run in check mode, writing no source, so a runtime holding a command to its closure grants the invoked builtin, and the builtins it invokes in turn, without their writes to the project: `check`'s `gen` and `format` are marked, run with `check: true` as before. The mark is data for that runtime; nothing enforces it on Node. ([ca7c787](https://github.com/fuzdev/gro/commit/ca7c787))
- feat: `gro check` verifies the install and `package.json` and writes neither. It no longer runs `gro sync` first, which wrote `package.json`'s exports and ran a second full `svelte-kit sync`, so its `package.json` check now fails a drifted file naming `gro sync` where it passed after rewriting it, and a forwarded `-- gro sync …` section is ignored unless `--install`. A new step checks the npm install against `package.json` and `package-lock.json` with `npm_install_check` (`@fuzdev/gro/npm_install_check.ts`), reading only those, npm's hidden lockfile `node_modules/.package-lock.json`, and the installed packages' `package.json` files, no npm run: `package.json`'s dependency specs against the lockfile's root entry, each locked package's `version`, `resolved`, `integrity`, and `link` against the hidden lockfile with packages installed but not locked, and each installed package's version, an optional or platform-limited package allowed to be absent, as is the hidden lockfile when nothing is locked to install. A mismatch fails with "the install doesn't match package.json and package-lock.json: run `npm i`, or pass `--no-lockfile` to skip this check", naming at most ten. With no `package-lock.json` it says at info level that the install wasn't checked, and the same when `node_modules` is itself a symlink, which isn't followed, like a worktree sharing a checkout's install; a package installed as a symlink, or beneath a scope directory linked from outside the project, is skipped with an info note. It's a review signal against mistakes like pulling without installing, not a boundary. `gro check --install` still installs first, through `gro sync --install --no-gen --no-package_json`, so it writes no `package.json` either, and `check`'s grants invoke `sync` only `{when: 'install'}`. ([21fbaf6](https://github.com/fuzdev/gro/commit/21fbaf6))
  
  **breaking** `gro check`'s `sync` and `no-sync` args are removed, as it syncs nothing but under `--install`; `--no-lockfile` skips the new install check. `NPM_HIDDEN_LOCKFILE_PATH` moved from `build_cache_dependencies.ts` to `constants.ts`.
- fix: `gro check --workspace` fails when git isn't found on `PATH` or the directory isn't in a git repo, where it warned or passed silently, as a workspace check that was asked for and can't run doesn't pass ([9486821](https://github.com/fuzdev/gro/commit/9486821))
  
  **breaking** `git_check_workspace` resolves to `null` for a directory that isn't in a git repo, where it resolved to a clean status, so a caller decides what no repo means; `git_check_clean_workspace` and `git_check_fully_staged_workspace` still read no repo as clean. `git_parse_workspace_status` takes the output as a `string`, no longer `null`. A dirty workspace fails with `--workspace checks the git workspace, and git has …`, naming removing the untracked files as a fix when there are any, where the message named `git_check_clean_workspace`.
- feat: the CLI's own steps before any task have a grants row, `GRO_CLI_GRANTS`, which the summaries genfile declares and emits in `gro_builtin_tasks.ts` beside `GRO_BUILTIN_TASK_GRANTS`: reading the project and loading its config (`project_modules`, the config being the project's code). `gro_main` cuts the root's handles by that row with `create_builtin_host`, as `run_task` cuts a builtin's, and loads the config through it, so a runtime that holds a command to its closure's grants holds the config load to the row. ([e1e8898](https://github.com/fuzdev/gro/commit/e1e8898))
  
  **breaking** `task_registry_render_builtins(entries, cli_grants, output_dir, origin_path)` takes the CLI's grants.
- feat: the CLI's body is `gro_main(deps: GroMainDeps)` in `@fuzdev/gro/gro_main.ts`, a module a root of the CLI calls with what it opened, `{args, fs_paths, host_root, import_module, platform}`, with `log_cli_error(error, label)` and `to_exit_code(error)` for what it throws; `invoke.ts` is the Node root that calls it. Builtins load by name from the literal imports of the generated `GRO_BUILTIN_TASK_IMPORTS` (`@fuzdev/gro/gro_builtin_task_imports.ts`, typed `BuiltinTaskImports`), which `invoke_task` imports, and the root hands every task's run a `GroPlatform` (`invoke_task.ts`), what differs between the Node gro and gro: the module graph's factory (`CreateModuleGraph`, `ModuleGraphOptions` in `module_graph.ts`), the Svelte config's loader, and the running Gro, a `GroPackage` (`package_json.ts`: `version` and package `dir`), which every task's context has as `gro`, and `cli_name`, the name the CLI runs as, which the builtins' listing's usage lines name. Gro's genfiles and the modules the check commands reach import no `node:` builtin: paths are text through fuz_util's `posix_*` (`@fuzdev/fuz_util/path.ts`, with `to_file_url`, `pathToFileURL`'s reading), globs go through Gro's own matcher, and the build cache config is hashed through the blake3 host module. ([5736f51](https://github.com/fuzdev/gro/commit/5736f51))
  
  **breaking** `InvokeTaskOptions`, `RunTaskOptions`, and `invoke_cli` require the root's `platform`, and `TaskContext` requires `gro`, so a hand-built context or a test calling `invoke_task` passes it. `GroPlatform` requires `vitest_module_cache`, where `gro test` points Vitest's module cache, `null` on the Node gro, which turns the cache off; gro's generated entry passes it in `BinaryMainDeps`, a builtin's `BuiltinTaskContext` requires it, and `run_test`'s `TestOptions` requires it. `log_builtin_tasks(log, cli_name)` takes the name its usage lines give. `to_builtin_task_id` is removed: a builtin's `resolve_task` result and its `TaskModuleMeta` have `id: null`, loaded with `load_builtin_task(name, builtin_tasks)`. `gro_paths`, `is_gro_id`, and `to_gro_package_dir` are removed from `paths.ts`, and `to_root_path` and `print_path` read every path against the given root, Gro's own files included. `package_json_load_for_gro` is removed: read `TaskContext`'s `gro.version`. `load_build_cache_dependencies(fs_paths, gro_version, runtime_version)` takes the running Gro's version, `gro_package_versions_load(fs_paths, gro_dir, names)` requires `gro_dir`, as does `install_with_cache_healing_or_throw` with `throw_if_gro_packages_changed`, `run_sync`'s options take `gro_dir`, and `task_registry_find_builtins(src_lib, import_module, root)` the root its failures are named against. `to_forwarded_args_by_command(raw_rest_args, fs_paths)` and `to_forwarded_args(command, raw_rest_args, fs_paths)` are async and take an `FsPaths` in place of the root, as do the task-path hints, which stat through it. `gro format`'s patterns, `format_directory`'s `patterns` and `root`, resolve against the project of the `FsPaths` (the CLI's working directory) rather than the process's, and a glob using an extended glob (`+(a|b)`), a brace sequence (`{1..3}`), a brace group inside another (`{a,{b,c}}`), unbalanced braces (`{a,b` or `a}`), `${`, a POSIX class (`[[:alpha:]]`), or a `..` segment, written with a backslash, as `a\..\*`, or left by a brace expansion, as `src/{..,lib}/*.ts`, fails naming it rather than matching, so none matches less than Node's `matchesGlob` did; Gro's globs take only flat brace groups. Only a glob's segments after its leading literal directory are glob syntax, so braces or brackets in the project's path or that directory's name are never read as a glob, and a glob whose `..` climbs above that directory, as `src/*/../../x/*.ts` does, fails saying so, where it matched nothing before. `NodeModuleGraphOptions` is `ModuleGraphOptions` in `module_graph.ts`. `resolve_task(fs_paths, task_name)` takes no `root`, resolving against the project of `fs_paths`. A glob whose class range is out of order (`[z-a]`) fails naming it, as does one whose brace or `(` sits inside a character class, like `[{]a` or `[!(]a`, as "a brace or `(` inside a character class", and a refusal names the pattern as written. Globs match case-sensitively on every OS, as `matchesGlob` does on Linux: a name the filesystem resolves, a pattern naming a file or a glob's leading literal directories, still matches in any case the filesystem accepts, but a wildcard or a literal segment after one matches exactly, so on macOS a quoted wildcard that relied on another case, like `'src/**/*.TS'` for `a.ts`, is spelled as on disk.
- fix: a tool the project declares runs only from its own `node_modules/.bin`, so the tool that runs is the one `package.json` names: ESLint, Vitest, svelte-check, tsc, and `svelte-kit` ([418fe9a](https://github.com/fuzdev/gro/commit/418fe9a))
  
  **breaking** A declared ESLint, Vitest, svelte-check, or TypeScript missing from the project's `node_modules/.bin` fails with the install hint, where a copy on `PATH` ran. `svelte-kit` for a project that declares `@sveltejs/kit` is found the same way, by `gro typecheck`, `gro sync`, `gro publish`, and the builtins that sync SvelteKit first. `to_cli_finder` finds only in the project's `node_modules/.bin`, and `to_local_cli_path` in `cli.ts` names that path. Vite, the changeset CLI, and Gro itself are still found there first and then on `PATH`, through `find_cli`.
- feat: Gro parses env files itself, with `parse_env_file` in `@fuzdev/gro/env_files.ts`, which `load_env`, `load_from_env`, and `load_env_file` read through: it reads dotenv's grammar, that of its `parse` (`KEY=value` lines, `export `, comments, `'`, `"`, and `` ` `` quotes that may span lines, `\n` and `\r` in `"` quotes), expands no variable, and returns the vars or the first refusal and its line, for a quoted value the line its quote opened on. Vite 8 reads a SvelteKit app's env files with Node's `util.parseEnv` and dotenv-expand, so a value can differ between the app and Gro, `$` expansion most of all; `dotenv` is no longer a dependency ([90cdc7a](https://github.com/fuzdev/gro/commit/90cdc7a))
  
  **breaking** What dotenv reads silently in a way the file's author likely didn't mean is refused, and `load_env_file`, `load_env`, and `load_from_env` throw a `TaskError` naming the file and line, so `gro dev`'s server plugin, `gro publish`, and the `$app/env/*` shims fail on it: a line that isn't blank, a comment, or `KEY=value` (`KEY: value`, a bare `KEY`, a quoted value starting on the line after its key), an unquoted `#` not after whitespace (`URL=https://example.com/#a` read `https://example.com/`: quote the value), text after a closing quote but a comment, a quote with no closing one, a `\` right before a closing quote, the key `__proto__`, and U+2028 or U+2029 outside quotes.
- fix: a builtin's section after `--` that starts with a flag, which no builtin reads but `test` its first, is refused rather than dropped, so `gro publish -- --dry` no longer publishes and `gro build -- --no-install` no longer installs ([049f52b](https://github.com/fuzdev/gro/commit/049f52b))
  
  **breaking** the CLI refuses, before the builtin runs and exiting 1, any section after a `--` whose first arg starts with `-`, other than `gro test`'s first section, naming the section and the places its args are read: before the `--` (`gro check --watch`), in a section naming the task (`-- gro check --watch`), or, for a builtin whose run or plugins read a tool's section (build, check, dev, lint, test, typecheck, upgrade), in a section naming the tool that reads them (`-- vitest --watch`), which `gro build` and `gro dev`, whose plugins alone read one, offer on the condition that a plugin reads its section. Sections count by position, so `gro test -- --watch -- --bail 1` and `gro format -- -- --check` are refused too, and `--help` doesn't escape it: `gro check --help -- --watch` is refused rather than printing help. Commands that ran with such a section now fail, among them `gro check -- --watch`, which passed nothing to the `test` it invokes (`gro check -- vitest --watch` reaches it). A project's plugin or config that read a flag-first section under `gro dev` or `gro build` as its context's `implicit_rest_args` now sees the command refused, so it names its own section instead (`gro dev -- my_tool --port 4000`, read with `to_forwarded_argv`). A tool's section (`-- vite --host`), a Gro task's (`-- gro test --coverage`), `gro run`'s args (after its path every arg is the script's), and the sections of a project task run by `gro task <path>` are unchanged. `gro format` and `gro gen`, which read no section, also refuse a first section starting with a word, like `gro format -- src/a.ts`, rather than format or generate the whole project. `to_unread_flag_sections` in `forwarded_args.ts` returns the sections the CLI refuses.
- fix: the paths `gro format` lists print their control characters escaped, and both of its lists sort by code unit ([200a771](https://github.com/fuzdev/gro/commit/200a771))
  
  **breaking** `gro format` fails, naming each, when a file or glob it's given finds no file to format (a missing path, a directory, a file of a type it doesn't format, or a glob matching none), before formatting any, where it skipped each in silence and exited 0; with no patterns, `gro format` and `gro check` sweep as before
- feat: `@fuzdev/gro/forwarded_args.ts` holds the forwarded-args functions ([6d77ff5](https://github.com/fuzdev/gro/commit/6d77ff5))
  
  **breaking** the forwarded-args functions moved from `task_args.ts` to the new `forwarded_args.ts`: `to_forwarded_argv`, `to_implicit_rest_args`, `to_unread_flag_sections`, `has_forwarded_flag`, `to_forwarded_flag_value`, `to_forwarded_args`, `merge_forwarded_args`, and `to_forwarded_args_by_command`. Import them from `@fuzdev/gro/forwarded_args.ts`; `task_args.ts` keeps `RUN_TASK_NAME`, `to_grant_flags`, `to_task_args`, `to_raw_rest_args`, and their types.
- fix: a builtin refuses its tool's help and version flags in the section it forwards, where the tool printed them in place of running and the step passed, as `gro check -- eslint --help` did ([f5ede7e](https://github.com/fuzdev/gro/commit/f5ede7e))
  
  **breaking** `gro lint` refuses `--help`, `-h`, `--version`, and `-v` as whole args in its `-- eslint` section, `gro typecheck` in its `-- svelte-check` and `-- tsc` ones, and `gro build`'s SvelteKit library plugin in `-- svelte-package`; `gro test` (in its `-- vitest` section and its first one, `gro test -- --help`) and the SvelteKit app plugin (in `-- vite`, for `gro dev` and `gro build`) refuse only `--help` and `-h`, as Vitest and Vite ignore a version flag after the command Gro gives them. Each message names the flag, the tool, and running the tool directly. A forwarded `gro` section's `--help`, like `gro check -- gro lint --help`, is refused naming `gro lint --help`, where the task printed its help and passed. Other spellings, and sections only a project task reads, pass through unchanged.
- feat: Gro's `@fuzdev/fuz_util` peer floor is `>=0.84.0`, whose `posix_*` path functions and `to_file_url` the library now imports ([334be34](https://github.com/fuzdev/gro/commit/334be34))
  
  **breaking** a project upgrades fuz_util to 0.84.0 or later along with Gro. On the binary, the embedded library's import of `@fuzdev/fuz_util` is held to that range: a project on an older version is refused, naming the version it installs and `npm i -D '@fuzdev/fuz_util@>=0.84.0'`. On Node, an older fuz_util fails to load the library with a missing-export `SyntaxError`, and npm reports the peer conflict at install.
- feat: add `git_check_upstream` to `@fuzdev/gro/git.ts`, which reads whether `HEAD`'s commits are on its branch's upstream as the local tracking ref knows it, a `GitUpstreamStatus` of `detached`, `no_upstream`, `gone` (a configured upstream with no remote-tracking ref), `local_upstream` (another local branch, never on-upstream), or `tracking` with the count `ahead`, with `git_head_is_on_upstream` and `git_upstream_status_message` over it; `git_check_workspace` now passes `--untracked-files=normal`, so a `status.showUntrackedFiles=no` in the user's config no longer hides untracked files and lets the workspace read as clean, and `gro check --workspace` prints `git status --untracked-files=normal` on a dirty workspace ([ae0b5cc](https://github.com/fuzdev/gro/commit/ae0b5cc))
- perf: `package_json.ts` no longer imports `github.ts`, so of Gro's commands only `publish`, and `release` through it, loads it and fuz_util's `fetch.ts`, for the changelog; and loading the config loads fuz_util's `json.ts`, `bytes.ts`, and `hex.ts` only when `gro build` hashes a `build_cache_config` ([7fd8eee](https://github.com/fuzdev/gro/commit/7fd8eee))
  
  **breaking** `GITHUB_REPO_MATCHER` moved from `github.ts` to `package_json.ts`: import it from `@fuzdev/gro/package_json.ts`
- feat: the CLI takes gro's grant flags in a run right after the command word, `gro check --allow-run-env=X --watch` and `gro task --allow-read=. src/lib/x.task.ts`, split off by `to_grant_flags` (`task_args.ts`); the Node gro runs the command without them and warns once on stderr, "grant flags have no effect on the Node gro, which confines nothing:", naming each. A grant flag before the command word, one in the run spelled `--allow-*` that isn't a grant flag, a listing one with no list, `--allow-temp` with a value, and `gro run` given `--allow-run-env` with neither `--allow-run` nor `--allow-run-in` are usage errors; a `--help` in the run stays the command's and the run goes on past it, as `gro run` reads its flags, so `gro run --help --allow-read=. x.ts` splits off the grant and asks for `run`'s help; after the run, a flag spelled `--allow-*` is still the command's own arg, as is any flag after a path given where the command goes; a refusal's hint keeps the grant flags after the command word, `to_task_args(cli_args, grant_flags)` taking them. ([e7a1f33](https://github.com/fuzdev/gro/commit/e7a1f33))
- feat: `gro`, Gro's experimental JS runtime on V8, released for Linux x86_64 as the `gro` asset of this version's GitHub Release, with `SHA512SUMS` and a build provenance attestation; it needs glibc 2.36 or later, and Linux 6.12 or later with Landlock for its kernel box ([install](https://github.com/fuzdev/gro/blob/main/src/docs/runtime.md#install)) ([49c8c39](https://github.com/fuzdev/gro/commit/49c8c39))
  
  - `gro run <file>` runs a JS or TypeScript module with no ambient authority. It reaches the OS only through Gro's builtin host modules, imports under `@fuzdev/gro/*` that gro resolves ahead of any package: `args`, `stdout`, `stderr`, and `exit` granted to the project's own modules, `env` under `--allow-env=`, `fs` reading the project and what `--allow-read=` and `--allow-write=` name, a fresh temporary directory under `--allow-temp`, and `spawn` under `--allow-run=` or `--allow-run-in=`, a program passed the variables `--allow-run-env=` names; `cwd`, `pid`, `runtime_version`, `blake3`, `tsv`, and the error modules need no grant. A package's module is refused a granted one when the graph links. The run starts in a kernel box (Landlock and seccomp) derived from its flags, and each program it starts in a box of its own inside it, writing what `--allow-run-write=<program>:<dirs>` names for it. `-A` runs unconfined, in no box. A refusal fails the run even when caught, and stderr hints at the flag that would grant it. There's no `process` or `fetch` global and no `node:` specifier, `crypto` has `subtle.digest` alone (SHA-1, SHA-256, SHA-384, and SHA-512), resolution is strict, and TypeScript with runtime semantics, like an `enum`, is refused. `net`, `watch`, and `stdin` aren't on gro yet. ([run](https://github.com/fuzdev/gro/blob/main/src/docs/run.md))
  - `gro eval <module>` evaluates a project's module to JSON data in one envelope on stdout, jitless by default, with the clock, randomness, and timers denied, its heap, memory, time, and output capped, in a kernel box read-only to its project. It needs `TZ=UTC`. ([eval](https://github.com/fuzdev/gro/blob/main/src/docs/eval.md))
  - `gro <command>` runs a command of Gro's, like `gro check` or `gro gen`, from Gro's own code embedded in the binary, its grants read from the grants table it carries, in a kernel box with each tool it starts in a box of its own. A command gro leaves to Node, like `dev`, `build`, or a project task, any command in a project whose installed `@fuzdev/gro` isn't gro's exact version, and any command where the box can't go up, runs the project's Node gro after a `note:` line saying why; `GRO_FALLBACK=command` refuses a fallback the project's files or the host decide. ([Gro's workflow on the runtime](https://github.com/fuzdev/gro/blob/main/src/docs/runtime.md#gros-workflow-on-the-runtime), [box](https://github.com/fuzdev/gro/blob/main/src/docs/box.md))
  - `gro --version` prints its own line, `gro <version> (commit <sha>, V8 <version>, snapshot)`, and `gro --help` and `gro help` its own help.
- fix: a `gro.config.ts` whose default export isn't a config object or a function refuses as a `TaskError` naming the file, like `` ./gro.config.ts's default export is undefined, expected a config object or a function returning one ``, and a function that returns no config object refuses as `` ./gro.config.ts's default export returned undefined, expected a config object ``, where they failed with an unexpected error's stack (a `TypeError` from inside the config's loading for the function); an array, exported or returned, is refused too ([9d19f07](https://github.com/fuzdev/gro/commit/9d19f07))
  
  **breaking** `validate_gro_config_module` takes the project root as a third argument, `root`, and throws a `TaskError`
- feat: a builtin's grants name the builtins it `invokes` as a record of `BuiltinInvokeGrant`s (`builtin_host.ts`), each `{}` or marked, so a runtime reads from the table which builtins a command's closure holds: `when` names a boolean arg of the invoking task that the invoke runs only while it's on, its default and its `no-` dual applied. `check`'s `build` is `{when: 'build'}` and `sync` `{when: 'install'}`, so a plain `gro check`'s closure holds neither, and each step `check` can skip is marked by its own flag (`test: {when: 'test'}`), so `gro check --no-test`'s closure holds no `test`. `run_task` refuses an invoke marked `when` an arg the invoking task's parsed args leave off, as it refuses an invoke its grants don't name. `BuiltinTaskEntry` has `Args`, the schema its args are parsed by. ([85092c6](https://github.com/fuzdev/gro/commit/85092c6))
  
  **breaking** `BuiltinTaskGrants`'s `invokes` is a record by builtin name, `invokes: {gen: {}}` for `invokes: ['gen']`.
- feat: loading the library modules the CLI reaches reads nothing of the process: the project root is a parameter, the CLI's from the cwd host module, and the CLI's listeners on the global `process` live in a Node-only internal module ([0402b95](https://github.com/fuzdev/gro/commit/0402b95))
  
  **breaking** `paths.ts` no longer exports `paths`, `infer_paths`, or `IS_THIS_GRO`: build a project's `Paths` with `create_paths(cwd())` from the cwd host module, or `create_paths(fs_paths.project.path)`. These take the absolute project root as a new parameter: `print_path(path, root)` and `to_root_path(id, root)`, `cook_gro_config(raw, root)`, `load_task(id, name, root, import_module)`, `load_modules(files, validate, map, root, import_module, timings?)`, `load_genfiles(found, root, import_module, timings?)`, `run_gen(gen_modules, base, root, format_file?)`, `to_gen_result(origin_id, raw, root)`, `create_gen_context(base, origin_id, root)`, `should_trigger_gen(..., reported_invalid_inputs, root, import_module)`, and `normalize_gen_config` and `gen_inputs_match`, whose `root` had defaulted to the cwd. `create_empty_gro_config()` reads nothing of the process: its `watch.dir` is the relative `src/`, where it was absolute from the working directory, and `cook_gro_config` resolves it against the root, so a loaded config's is absolute as before.
- feat: the library modules the CLI loads, but for the exceptions `src/test/package_module_closure.test.ts` lists, read paths as `/`-separated text, through fuz_util's `posix_*` (`@fuzdev/fuz_util/path.ts`), and color through fuz_util's `st`, importing no `node:path`, `node:util`, `node:url`, or `node:module` ([5341a9f](https://github.com/fuzdev/gro/commit/5341a9f))
  
  **breaking** The modules that moved to fuz_util's `st` print uncolored until something calls `configure_print_colors`, as the CLI does. `to_search_filters_relative` takes an absolute `root` and `search_dir`, and every project root a path function takes is absolute, a relative one a `TypeError` where it read against the working directory: `to_task_path`, `to_input_path`, and the `forwarded_args.ts` functions that take a `root` among them.
- feat: `gro lint` runs ESLint only when `package.json` declares it, as `gro test` does Vitest, and `gro check` decides its lint step by the declaration, as it does its test step ([2f44b06](https://github.com/fuzdev/gro/commit/2f44b06))
  
  **breaking** `gro lint` fails with `no linter found, add eslint to devDependencies` when ESLint isn't in `dependencies` or `devDependencies`, so an undeclared one on `PATH` no longer runs; declared but not installed in the project's `node_modules/.bin`, it fails with the install hint `gro test` gives. `gro check --lint` without ESLint declared skips its lint step with a log line, unless the project's root has an ESLint config (`eslint.config.*` or a legacy `.eslintrc*`), and then fails naming it: add eslint to devDependencies, remove the config, or drop `--lint`. With `--lint`, a `-- gro lint` or nonempty `-- eslint` section forwarded to `gro check` runs the lint step, which decides. `project_has_vitest` in `vitest_helpers.ts` is replaced by `project_has_dependency(fs_paths, dep_name, log)` in `package_json.ts`, and `lint`'s grants read the project for `package.json`.
- fix: more of gro's messages escape what the user gave or git read, printing each control or format character as its `\u{…}` escape: a task name or path that resolves to nothing, a directory `gro task` can't read, a grant flag, a glob, a git branch, tag, or remote, a deploy target, origin, or build directory, and an `--only` name `gro upgrade` can't find; and more quote each arg of a command they print as a shell reads it back: a forwarded `--help`, a failed `gro run`, `git push`, `git remote prune`, `git clone`, `git remote get-url` and `set-url`, `git checkout --orphan`, and `npm install`, and the path `gro upgrade` refuses to delete ([56a8590](https://github.com/fuzdev/gro/commit/56a8590))
  
  **breaking** gro's git functions (`git_push`, `git_pull`, `git_fetch`, `git_checkout`, and the rest that take a branch or tag name) also refuse a name holding a C1 control, a line or paragraph separator, or a format character like U+202E, which git accepts and gro's printer escapes, the refusal naming the character class: `gro commit` and `gro changeset` commit but refuse to push from such a current branch, `gro publish` refuses such a `--branch`, and `gro deploy` such a `--source` or `--target`
- feat: on gro, an `import()` of a Node built-in, by a `node:` specifier, a bare name Node resolves as one like `fs`, or a `#` specifier the `"imports"` map to such a bare name, fails the run even when the program catches it, in the project's code or a package's, and is listed like any refusal by rule, so a run that probed for Node and branched on the refusal exits 1 where it exited 0; so does such an import in a module an `import()` loads, a genfile's or a config's included. `import.meta.resolve`, which imports nothing, still doesn't fail a run. It guards against careless code, not code that means to detect Node unrecorded, as `typeof process` does ([run](https://github.com/fuzdev/gro/blob/main/src/docs/run.md#errors-and-exit-codes)) ([254aaf9](https://github.com/fuzdev/gro/commit/254aaf9))
- perf: `@fuzdev/gro/package_json.ts` loads fuz_util's `PackageJson` schema only when it validates a `package.json`, so a command that validates none doesn't load the schema's module; `package_json_to_exports` no longer validates the exports it builds, which `package_json_sync` validates with the rest of the file ([a9f31bf](https://github.com/fuzdev/gro/commit/a9f31bf))
  
  **breaking** `package_json_serialize` returns a `Promise<string>`, rejecting where it threw when the object fails the schema
- fix: `gro check` no longer logs `updated package.json exports with … total exports` for a `package.json` it only compared, and fails a drift of the exports with `` package.json's exports are out of date, run `gro sync` to update them ``, any other drift (other fields, formatting) keeping `` package.json is out of date, run `gro sync` to update it ``; `gro sync` reports `package.json is up to date`, `updated package.json, its exports unchanged`, or `updated package.json exports with N total exports` by what it wrote. A `package.json` that isn't valid JSON or fails the schema refuses `gro sync` and `package_json_update` with a `TaskError` naming the file, `./package.json isn't valid JSON: …` or `./package.json fails the package.json schema:` and its issues, one per line, the `SyntaxError` or `SchemaError` as its `cause`, where it failed with an unexpected error's stack; `package_json_load` with `parse` refuses one failing the schema the same way, and its log of a file it can't load names the file relative to the project ([28df003](https://github.com/fuzdev/gro/commit/28df003))
  
  **breaking** `package_json_sync` takes no `log` (its parameters are now `fs_paths, map_package_json, write, dir, exports_dir`) and returns a `PackageJsonSyncResult`, whose `exports_changed` says whether the `exports` differ, for the caller to report; `package_json_update` validates the file against the schema before calling `update`, so a mapper is no longer handed a `package.json` that fails it, and passes `update` the file's JSON as read, before the schema, as a second argument
- feat: a plugin takes its handles from its context's `host`, a `PluginHost` (`plugin.ts`: `fs_paths`, `env`, `spawn`, `import_module`, and `loader_path`, the path of the Node loader of the Gro the task runs files with) that `gro dev` and `gro build` open for their plugins, so the default config and Gro's plugins import no host module and no `node:` builtin when they load, and loading the config, which every command does, reaches none through them. `gro_plugin_sveltekit_app` and `gro_plugin_sveltekit_library` read the forwarded args from the context's `raw_rest_args` rather than the `args` host module. ([48090a1](https://github.com/fuzdev/gro/commit/48090a1))
  
  **breaking** `to_plugin_context(ctx, host, dev, watch)` takes the `PluginHost`, and a hand-built `PluginContext` passes `host`.
- feat: `gro_plugin_server` imports no `node:` builtin when it loads, so a config that composes it loads where `node:` doesn't: it runs its entry with the host's `loader_path`, and `gro_helpers.ts` and `internal/server_restarts.ts` read paths as text ([7dfee7d](https://github.com/fuzdev/gro/commit/7dfee7d))
  
  **breaking** `resolve_gro_module_path` is no longer exported, moved from `gro_helpers.ts` to the Node-only `internal/node_gro_module_path.ts`: a plugin that ran a file with Gro's loader takes the path from its context's `host.loader_path`. A hand-built `PluginHost` passes `loader_path`. `spawn_with_loader_args` and `spawn_with_loader` throw a `TypeError` for a relative loader path, which they read against the working directory before.
- feat: on gro, a project's `gro.policy.json` accepts a package `fs`, an object naming the project's directories it reads and writes and whether it makes temporary directories (`{"packages": {"some_package": {"fs": {"read": ["src"], "write": ["src/generated"], "temp": true}}}}`), each write at or beneath a read; the package imports a namespace of its own whose handles reach only those directories, where the run reaches them, at what both allow, and act as the package wherever they go (a guardrail until the intrinsics are frozen), and a refusal names the package, with a hint naming the entry's JSON path, and the run's flag where the run lacks the grant too ([the policy file](https://github.com/fuzdev/gro/blob/main/src/docs/authority.md#the-policy-file)) ([30781f3](https://github.com/fuzdev/gro/commit/30781f3))
- feat: on gro, a project's `gro.policy.json` accepts a package in the project root's own `node_modules` the host modules it imports, so far `args`, `exit`, `stdout`, and `stderr` (`{"packages": {"some_package": {"stdout": true}}}`), each held to what the run grants, so the file widens no run; a file gro doesn't take refuses `gro run` and a command of Gro's that runs on gro, exit 2, and a run ends with a hint naming each package and kind the file could accept for an import it refused ([the policy file](https://github.com/fuzdev/gro/blob/main/src/docs/authority.md#the-policy-file)) ([d95f2e5](https://github.com/fuzdev/gro/commit/d95f2e5))
- feat: on gro, `gro policy` lists a project's `gro.policy.json` against the host modules its installed packages' files import: by package and kind, what's accepted and named, accepted and named by nothing read, named and not accepted, and named by a copy no entry can accept, then the packages with an `import()` of a computed name; a review signal that runs no JS and writes nothing, exit 0 whatever it finds ([listing it](https://github.com/fuzdev/gro/blob/main/src/docs/authority.md#listing-it)) ([66f98c7](https://github.com/fuzdev/gro/commit/66f98c7))
- feat: `print_path` escapes a path's control characters, line and paragraph separators, and format characters (Unicode's `Cc`, `Zl`, `Zp`, and `Cf`: the zero-width ones, the soft hyphen, the byte order mark, the bidirectional controls, the tags) as `\u{…}`, the set gro's printer escapes, so a file name can't move the cursor, recolor a terminal, or hide itself through `gro gen`'s lines or any other path printed through `print_path`; the escaper is exported as `escape_controls` from `@fuzdev/gro/escape_controls.ts` ([f031b30](https://github.com/fuzdev/gro/commit/f031b30))
- feat: a program's grant in a builtin's `task.grants` takes `write`, the tool directories it writes on its own (`BuiltinToolDir` in `@fuzdev/gro/builtin_host.ts`), which gro's box holds the program to and nothing reads on Node; `svelte-kit` names `.svelte-kit`, `node_modules/$app`, and `node_modules/.vite-temp`, svelte-check `.svelte-kit/generated/dev` and `node_modules/.vite-temp`, and Vitest those, `.svelte-kit/types`, and `node_modules/.vite/vitest`, and every builtin that syncs SvelteKit grants it by `SVELTEKIT_CLI_GRANT` from `@fuzdev/gro/sveltekit_helpers.ts` ([2bab318](https://github.com/fuzdev/gro/commit/2bab318))
  
  `gro test` now runs `svelte-kit sync` before Vitest in a SvelteKit project, as `gro typecheck` does, so Vitest finds SvelteKit's files in `node_modules/$app` current and writes nothing there; `gro test --no-sync` skips it, and `gro check` passes it to `test` once its typecheck has synced.
  
  **breaking** `run_test`'s `TestDeps.programs` finds `sveltekit_cli` beside `vitest_cli`, and its `Args` gain `sync`, which a caller passing args by hand sets, since left out no sync runs.
- feat: every project file Gro loads, its tasks, genfiles, and `gro.config.ts`, goes through an `ImportModule` (`modules.ts`) the composition root passes in, the Node roots passing `import_module_node`, `(id) => import(pathToFileURL(id).href)` ([a3a257f](https://github.com/fuzdev/gro/commit/a3a257f))
  
  **breaking** `InvokeTaskOptions` and `RunTaskOptions` take a required `import_module`, passed to nested tasks as `fs_paths` is. These take it as a new parameter: `load_module(id, import_module, validate?)`, `load_modules(files, validate, map, root, import_module, timings?)`, `load_genfiles(found, root, import_module, timings?)`, `load_task(id, name, root, import_module)`, `load_gro_config(fs_paths, import_module, dir?)`, `invoke_cli(fs_paths, task_args, config, raw_rest_args, import_module, host_root, platform)`, `task_registry_find_builtins(src_lib, import_module, root)`, and `should_trigger_gen(..., root, import_module)`.
- feat: the CLI takes `--allow-run-write=<program>:<dirs>` among gro's grant flags, split off by `to_grant_flags` like the rest and, like them, warned of and confining nothing on the Node gro; `gro run` given it with no `--allow-run` is a usage error, and a bare `--allow-run-write` names its own example, `--allow-run-write=vitest:src`. ([fe8c912](https://github.com/fuzdev/gro/commit/fe8c912))
- feat: a `SpawnResult` carries `signal_number` beside `signal`, the number of the signal that ended the child, so a shell's exit code for it is `128 + signal_number` with no `node:os` import, the same on the runtime's builtin; on a `timed_out` or `aborted` result it's `null` exactly when `signal` is ([572f94c](https://github.com/fuzdev/gro/commit/572f94c))
  
  **breaking** `to_signal_exit_code` in `@fuzdev/gro/gro_helpers.ts` is removed: use `128 + result.signal_number`. Code that builds a `signaled`, `timed_out`, or `aborted` result, like a test double, adds the field.
- feat: the `svelte-kit sync` Gro ran before every command, for a project declaring `@sveltejs/kit` whose `.svelte-kit` or `node_modules/$app/tsconfig.json` was missing, now runs only in the builtins that read SvelteKit's generated files, each through its own `sveltekit_cli` program grant: `gen` and `lint` first, and `check` before its `build` step, whose `svelte-package` reads them, which nothing in `check` has synced by then; `typecheck` still runs a full sync, as `dev`, `build`, and `sync` do. When `svelte-kit` isn't installed, each builtin that syncs warns once, under its own label, that SvelteKit's files weren't synced, so `check` running `gen` and `lint` warns from each. The `svelte-kit sync` a builtin runs first warns when it's skipped because a project declaring `@sveltejs/kit` has a `node_modules` without `svelte-kit` in its `.bin`: `@sveltejs/kit is declared but \`svelte-kit\` isn't in node_modules/.bin, so SvelteKit's files weren't synced - run \`npm i\``; a fresh clone with no `node_modules` still skips quietly, so `gro sync --install` installs first. On an unsynced project the listing, `--version`, a usage error, `format`, `clean`, `run`, `task`, and project tasks no longer sync, and no longer fail when the sync can't run. `run_gen_task`'s `GenTaskDeps` requires `programs`, as do `run_lint`'s and `run_check`'s, holding `sveltekit_cli`. ([0bd570a](https://github.com/fuzdev/gro/commit/0bd570a))
- feat: add the tsv host module, `@fuzdev/gro/tsv.ts`, grant-free: tsv's formatters (`format_typescript`, `format_svelte`, `format_css`), its import parse (`parse_imports_typescript`, `parse_imports_svelte`), and `create_ignore_stack`, a frozen ignore stack in place of the binding's `IgnoreStack` class, with types of its own (`TsvFormatResult`, `TsvImportsResult`, `TsvError`, `TsvIgnoreStack`, and the options); the Node implementation wraps `@fuzdev/tsv`, reading options as data, so a proxy or a getter is refused, and Gro's own modules import it, never `@fuzdev/tsv`, but for the Node loader's type strip ([8325ee1](https://github.com/fuzdev/gro/commit/8325ee1))
- feat: `gro typecheck` runs svelte-check or tsc only when `package.json` declares it, as `gro test` does Vitest, with the project's Svelte files as the evidence it needs svelte-check ([3e85d15](https://github.com/fuzdev/gro/commit/3e85d15))
  
  **breaking** svelte-check runs when it's in `dependencies` or `devDependencies`, where it ran whenever it was found, so an undeclared one on `PATH` no longer runs. With it declared, a nonempty forwarded `-- tsc` section fails, as tsc doesn't run. Without it declared, a nonempty forwarded `-- svelte-check` section, which asks for it, fails, and a project whose `src/` has `.svelte` files fails naming them: add svelte-check to devDependencies, remove the Svelte files, or pass --no-typecheck to gro check. Otherwise tsc runs when `typescript` is declared, and with neither declared `gro typecheck` fails with `no typechecker found, add typescript to devDependencies`, where it failed only when neither was found. A declared checker not installed in the project's `node_modules/.bin` fails with the install hint `gro test` gives. `find_svelte_files` in the new `svelte_helpers.ts` finds the files as svelte-check does with a tsconfig, skipping what TypeScript's wildcards skip, `.`-prefixed names among them, and following symlinks, a link that doesn't resolve skipped.
- feat: `gro test` turns Vitest's module cache off, passing `--fsModuleCache=false` unless a forwarded flag names `fsModuleCache` (like `gro test -- --fsModuleCache`, which turns it back on), since a test could plant code in the cache that a later Vitest run executes; on gro, where Vitest's box is the grants table's alone, it gives Vitest a module cache in Vitest's own tool directory instead ([c2677d2](https://github.com/fuzdev/gro/commit/c2677d2))
  
  **breaking** Gro's `vitest` peer and optional dependency ranges are `^5`, dropping vitest 3 and 4, so a project on either upgrades vitest with this Gro.

### Patch Changes

- perf: gro carries V8's code cache of Gro's own embedded modules, every function compiled when the binary is built from its own startup snapshot, so a command of Gro's and a `gro run` that imports `@fuzdev/gro` load those modules without parsing or compiling them; the binary grows by the cache, and no file, variable, or flag reads or writes one at a run ([242194f](https://github.com/fuzdev/gro/commit/242194f))
- perf: gro carries V8's code cache of the files of Gro's peers that its embedded modules load (`@fuzdev/fuz_util`, `@fuzdev/fuz_schema`, `esm-env`), pinned by BLAKE3 in `src/peer_cache.json`, so a command of Gro's and a `gro run` that imports `@fuzdev/gro` load them without parsing or compiling them when the project's installed files are those bytes, each one the run loads once it has loaded Gro's library (one loaded before that compiles from source); another version or a changed file compiles from source as before, and a run that never loads Gro's library reads none of it. The binary grows by the cache, and building it reads `node_modules`, so a fresh checkout runs `npm ci` before `cargo xtask build` ([b1cfe94](https://github.com/fuzdev/gro/commit/b1cfe94))
- fix: when `GIT_CONFIG_GLOBAL` or `XDG_CONFIG_HOME` is set, gro's box also reads git's default home config, `~/.gitconfig` and `config`, `ignore`, and `attributes` in `~/.config/git` and `$XDG_CONFIG_HOME/git`, and what they include, so git granted to a run reads them as it does with neither variable set, where git failed on reading one (with `GIT_CONFIG_GLOBAL`, every command on `~/.gitconfig`); a default config the box can't read now refuses a run that may start git with either variable set too ([91d7c4d](https://github.com/fuzdev/gro/commit/91d7c4d))
- fix: each builtin with no grants (`build`, `changeset`, `commit`, `deploy`, `dev`, `publish`, `reinstall`, `run`, `upgrade`) imports its body only when it runs, so importing its task module loads its `Args` and summary and no `node:` builtin or host module, and `@fuzdev/gro/deploy.task.ts` no longer reads the working directory when it loads; `deploy.task.ts` exports its default branches as `DEPLOY_SOURCE_BRANCH` and `DEPLOY_TARGET_BRANCH` ([34eb85a](https://github.com/fuzdev/gro/commit/34eb85a))
- fix: in Gro's own checkout, which installs no `@fuzdev/gro`, a command the binary leaves to Node (like `gro dev`, `gro publish`, or `gro task <path>`) runs the checkout's own build, `dist/invoke.js` with `dist/loader.js` registered, after a note naming it, instead of refusing with exit 2; with that build missing it's refused, exit 2, naming the missing file and `npm i` and `npm run bootstrap` ([878b168](https://github.com/fuzdev/gro/commit/878b168))
- fix: `gro commit` takes exactly one positional, the message, so with none or with an unquoted message of several words it fails its args validation instead of throwing a `TypeError` or committing only the first word ([718dc31](https://github.com/fuzdev/gro/commit/718dc31))
- fix: `gro commit`'s summary says what it does, "commit every tracked change and push the current branch, setting its upstream", where it said it pushed to a new branch ([273196b](https://github.com/fuzdev/gro/commit/273196b))
- perf: the default config loads the plugins only when `gro dev` or a build creates them, so every other command in a project whose config doesn't import them starts without loading them, and a plugin module that fails to load fails only those ([947d02c](https://github.com/fuzdev/gro/commit/947d02c))
- fix: `gro format` and `gro check` fail with `` cannot read ./src/locked to find the files to format: `` followed by the failure's kind and the OS's detail when a directory, a named file's path (a pattern with glob syntax among them, named as the path), or the ignore file can't be read while finding the files, a default sweep's included, before formatting any, where they failed with an `FsError`'s stack; `format_directory` throws it as a `TaskError` ([62fd88f](https://github.com/fuzdev/gro/commit/62fd88f))
- fix: `read` and `read_if_exists` on `@fuzdev/gro/fs.ts`'s directory handles are typed `Promise<Uint8Array<ArrayBuffer>>` and `Promise<Uint8Array<ArrayBuffer> | null>`, as both the Node module and gro's builtin return a view of a plain `ArrayBuffer`, so the bytes pass to APIs taking a `BufferSource`, like Node's `crypto.subtle.digest`, without a cast ([8333040](https://github.com/fuzdev/gro/commit/8333040))
- fix: `read` and `read_if_exists` on `@fuzdev/gro/fs.ts`'s directory handles return bytes spanning an `ArrayBuffer` of their own, copying when Node 24 reads bytes that don't fill their buffer: a file reporting size 0 (`/proc/self/status`, a FIFO, an empty file) or holding less than its reported size (a sysfs file), so a read's `buffer` no longer holds other bytes of the process ([a00c373](https://github.com/fuzdev/gro/commit/a00c373))
- fix: `write` on `@fuzdev/gro/fs.ts`'s directory handles refuses a view of a detached buffer with a `TypeError` before opening the file, where it emptied the file on Node 26 and failed with `FsError` `io_error` after emptying it on Node 24; a view is copied when `write` is called, so detaching or changing its buffer while the write runs no longer empties the file or changes what's written ([d9a42d7](https://github.com/fuzdev/gro/commit/d9a42d7))
- fix: `gen`'s builtin grants include the `HOME` environment variable, so on gro a genfile that builds its `FsPaths` with `env.get('HOME')`, as the `gen_task_registry` genfile does, no longer fails with `EnvError` `not_granted: HOME`; `check` and `sync`, which run `gen`, hold it too ([418afec](https://github.com/fuzdev/gro/commit/418afec))
- fix: `gro gen` passes in a project with no `src/`, as it does in one whose `src/` holds no genfiles ([34d702a](https://github.com/fuzdev/gro/commit/34d702a))
- fix: `gro gen` and `gro gen --check` fail when two genfiles write one output, naming the path and the genfiles, before reading or writing any output (`validate_gen_outputs` in `@fuzdev/gro/gen.ts`); an absolute `filename` is normalized, so its `..` segments resolve, and one naming its own genfile is refused as a relative one is ([acfb2ec](https://github.com/fuzdev/gro/commit/acfb2ec))
- fix: `gro gen` names a refused output by its path relative to the project, as it names the genfile, and escapes the control characters in it and in the real path it resolves to ([909c037](https://github.com/fuzdev/gro/commit/909c037))
- fix: in watch mode, `gro_plugin_gen` warns when it finds no `gro` to run, `` [gen] found no `gro` in `node_modules/.bin` or on `PATH`, so gen did not run for `` and the genfiles, and when the `gro gen` it spawns fails, `` [gen] `gro gen` for <genfiles> failed: code 1 ``, where a missing `gro` was silent and a failed run had no note of its own ([abb211e](https://github.com/fuzdev/gro/commit/abb211e))
- fix: on gro, fs `write` and spawn `out` and `out_bytes` refuse data in a view of a detached buffer with a `TypeError`, `fs can't write a view of a detached buffer` and `stdin can't write a view of a detached buffer`, before the target is opened or the program launches, where the write emptied the file and the program was sent nothing ([f1f3e2c](https://github.com/fuzdev/gro/commit/f1f3e2c))
- fix: the loader loads a `type: 'json'` import of a package's file, like `svelte-docinfo/package.json` or a package importing its own JSON, which it refused with `ERR_IMPORT_ATTRIBUTE_MISSING`; `library_load.ts` imports `svelte-docinfo/package.json` this way, so it needs this loader or none ([2f56b08](https://github.com/fuzdev/gro/commit/2f56b08))
- fix: on gro, a `#` specifier the `"imports"` map to a Node built-in's bare name, like `"#fs": "fs"`, is refused as the built-in is, its fix naming Gro's host module for it (`@fuzdev/gro/fs.ts`) where it named the built-in, which is refused too, and a failed command's hint names the Node gro after it; a `node:` specifier naming no built-in gro knows of, like `node:nonexistent`, is refused saying so, with no hint; and a caught `import()` of an `"exports"` or `"imports"` target that names nothing, like `"x.js"` in `"exports"` or `".x"` in `"imports"`, or isn't a target at all, like a number, which Node refuses too, no longer fails the run ([run](https://github.com/fuzdev/gro/blob/main/src/docs/run.md#errors-and-exit-codes)) ([f411dd1](https://github.com/fuzdev/gro/commit/f411dd1))
- fix: a refusal's fix names the Node gro as `node_modules/.bin/gro <args>` at the root of a project that installs `@fuzdev/gro`, where it named `npx @fuzdev/gro <args>`, which can download; under a command of Gro's outside Gro's own checkout, the refusal of a package's import of a host module ends with the same fix ([3c9e728](https://github.com/fuzdev/gro/commit/3c9e728))
- fix: a global Node gro run in a checkout of `@fuzdev/gro` whose `dist/` holds `gro.js` but not a file it runs (`invoke.js` or `loader.js`), a build cut short, fails naming the missing file and the rebuild instead of silently running the global Node gro's copy; a project not named `@fuzdev/gro` that installs no Gro runs the global one, never its own `dist/`, even with a `dist/gro.js` ([0df1583](https://github.com/fuzdev/gro/commit/0df1583))
- fix: `get_possible_paths` lists each id once, with the first root directory that gives it, where a repeated root directory or extension repeated its ids ([b1bf866](https://github.com/fuzdev/gro/commit/b1bf866))
- fix: a refusal that echoes the user's args (an unread section after `--`, the hint for a flag before `gro task`'s or `gro run`'s path, a malformed `gro` section, the hints for a task path given without `gro task` or without a task suffix) prints each arg as a shell reads it back, single-quoted when it's empty, starts with `=` or `%`, or holds anything but ASCII letters, digits, and `_ . / , : @ % + - =`, a `'` written `'\''` and a `\` written `'\\'`, and each control or format character as its `\u{…}` escape, so the printed fix is the command given, but for a control or format character, which prints as its escape's text, never the character, so it can't move the cursor or hide text; `gro format` and `gro gen` give one reason for refusing a section after `--`, that they read none but a `-- gro format …` or `-- gro gen …` one; `gro sync` counts a string `exports` as one export, not one per character; and a `TaskError` the CLI reports outside any task, like a refusal of `gro.config.ts`, prints under `[gro]`, not `[TaskError]` ([b5513dc](https://github.com/fuzdev/gro/commit/b5513dc))
- fix: on the Node gro, a `--` before `gro run`'s path ends Gro's flags and the arg after it is the path whatever it's named, as on gro: `gro run -- x.ts` runs `x.ts`, `gro run -- -a.js` runs the file `-a.js`, and `gro run -- a.js -- x` passes `-- x` to the script, where each printed the usage and exited 0; a flag before the `--` is refused with a hint that keeps the path after its `--`, like `` `gro run -- -a.js --x` `` ([47c64d6](https://github.com/fuzdev/gro/commit/47c64d6))
- fix: a failed `svelte-kit sync` says how it ended (`` `svelte-kit sync` failed: code 1 ``); `configure_colored_output_with_path_replacement`, which shortens the project's path in `gro typecheck`'s svelte-check output, maps whole lines, so a path split across two reads is shortened, replaces the path only where its last segment ends, so a sibling like `/a/proj2` is left alone, inserts the replacement as is, and shortens nothing for a project at `/`; `gro run`'s missing-file error and `gro clean`'s unlink warning print their paths' control characters escaped ([5c1068a](https://github.com/fuzdev/gro/commit/5c1068a))
- fix: `spawn`'s output bytes are typed `Uint8Array<ArrayBuffer>`, the plain copies they are, where they were `Uint8Array`: a byte-captured call's `stdout` and `stderr`, and the chunks of a started child's `stdout` and `stderr`, so they pass where a `BufferSource` is wanted; a fake child's streams yield `Uint8Array<ArrayBuffer>` too ([ba72ee4](https://github.com/fuzdev/gro/commit/ba72ee4))
- fix: `stdout.write` and `stderr.write` called on anything but their handle reject with a `TypeError`, where they threw it, so every failure of a write is a rejection; a view of a detached buffer is refused with the module's own message, and a fixed-length view a resize left out of its buffer's bounds writes as empty, where it was refused, as on gro ([7a19878](https://github.com/fuzdev/gro/commit/7a19878))
- fix: `gen`, `lint`, and `check` run `svelte-kit sync` first when `.svelte-kit/types/route_meta_data.json` is missing, a file the sync writes, where they checked for the `.svelte-kit` directory, so a `.svelte-kit` that exists unsynced, emptied or made by another tool, syncs where it was skipped; `SVELTEKIT_ROUTE_META_DATA_PATH` in `constants.ts` names the file ([752d1b5](https://github.com/fuzdev/gro/commit/752d1b5))
- fix: `gen_task_registry` escapes each task's import specifier in the module it renders, so a task path holding a quote, a backslash, or a line break renders a module that parses and imports that file ([ba72ee4](https://github.com/fuzdev/gro/commit/ba72ee4))
- fix: `gro upgrade` resolves `--node_modules_path` and `--lockfile_path` before it pulls or deletes anything, so a refusal leaves the checkout as it was, where it pulled and deleted first; it checks `--only` against `package.json` as the pull leaves it, before deleting anything, where it deleted first; `--only a --only a` upgrades `a`, where it failed with `Some deps to upgrade were not found: ` and no name ([30575d8](https://github.com/fuzdev/gro/commit/30575d8))
- fix: `gro upgrade` installs a dependency declared by a protocol, a path, or `user/repo` (`file:../x`, `link:`, `workspace:`, a git URL, `github:`, an `npm:` alias) as declared, where it installed `@latest` or a tag read from the text (`file:../fuz-util` as the tag `util`) ([ba72ee4](https://github.com/fuzdev/gro/commit/ba72ee4))

## 0.239.0

### Minor Changes

- **breaking** feat: rename `SilentError` to `ReportedError` and `is_silent_error` to `is_reported_error`, in `@fuzdev/gro/task_error.ts`: the name states what its thrower promises, that the failure is already reported, where "silent" named only what the CLI does with it. Rename the imports and uses; nothing else changes. A copy of Gro before this release throws a `SilentError` that `is_reported_error` doesn't match. ([7f4bc3a](https://github.com/fuzdev/gro/commit/7f4bc3a))

## 0.238.0

### Minor Changes

- Update dependencies (BREAKING CHANGES) ([e8b8998](https://github.com/fuzdev/gro/commit/e8b8998))
  
  Breaking dependency changes:
  - svelte-docinfo: 0.17.0 → 0.18.1 (minor)
  - @fuzdev/fuz_util: 0.81.0 → 0.83.0 (minor)
- feat: `create_fs_paths(fs, {cwd, home})` takes the working directory and `$HOME` its `remove_path` and `empty_dir_path` refuse, so `@fuzdev/gro/fs_paths.ts` and `@fuzdev/gro/git.ts` read nothing of the process when they load and import no `node:` module or host module, and load as a package on the runtime ([4648ca4](https://github.com/fuzdev/gro/commit/4648ca4))
  
  **breaking** `create_fs_paths(fs)` takes a second argument, `FsPathsOptions`: pass `create_fs_paths(fs, {cwd: cwd(), home: env.get('HOME')})`, with `cwd` from `@fuzdev/gro/cwd.ts` and `env` from `@fuzdev/gro/env.ts`, as a project's `gen_task_registry` genfile now does. `cwd` is an absolute real path, as `cwd()` returns, protected as given, and `create_fs_paths` throws `TypeError` for one that isn't absolute; `home` is required and may be `undefined`, which, like an empty or relative one, protects nothing. Before, the boundary read the working directory and `HOME` itself, when it loaded.
  
  **breaking** `RenderSveltekitShimAppEnvVarsOptions` in `@fuzdev/gro/sveltekit_shim_app_env_vars.ts` requires `cwd_module_specifier`, the cwd host module's URL, which the rendered `$app/env/*` modules import to build their `FsPaths`.
  
  fix: `remove_path` and `empty_dir_path` fail before they act when `$HOME`'s real path can't be read for any reason but a missing `$HOME`, where they went ahead protecting only `$HOME` as given. On `fgro`, that read takes `--allow-read` on `$HOME`, or on its nearest existing ancestor when it's missing (a `$HOME` outside every grant is refused, missing or not), and `env.get('HOME')`, which builds the `FsPaths`, takes `--allow-env=HOME`.
  
  `print_command_args` in `@fuzdev/gro/cli.ts` colors through fuz_util's `st`, which `configure_print_colors` sets and the Gro CLI configures unless `NO_COLOR` is set, so it's plain where nothing configured it, where it used Node's `styleText`.
- feat: `fs`'s `write` checks its data, a string or a `Uint8Array` (a `Buffer` among them), and `mkdir` reads `recursive` by truthiness, as the runtime's builtin does ([336076a](https://github.com/fuzdev/gro/commit/336076a))
  
  **breaking** `write` with any other data throws `TypeError` `fs write data is a string or a Uint8Array`, before anything is written, where a number, `null`, `undefined`, an `ArrayBuffer`, an array of numbers, or another object failed as `io_error`, and a `Uint16Array`, a `DataView`, another view, a boxed string, or an array of strings was written. Pass a string, or the bytes as a `Uint8Array` (`new Uint8Array(view.buffer, view.byteOffset, view.byteLength)` for another view).
  
  `mkdir(path, {recursive: 1})` makes the directory and its parents, where any `recursive` but a boolean failed as `io_error`; a falsy one is no `recursive`, as `exists_ok`, `remove`'s `recursive` and `missing_ok`, and `write`'s `create_new` already were.
- feat: a started child's output iterator has `throw`, which drops the rest of the stream, as leaving a `for await` early does, and rejects with what it's given, as the runtime's builtin does ([f3bf10e](https://github.com/fuzdev/gro/commit/f3bf10e))
- feat: `TaskError`, `TaskErrorOptions`, `SilentError`, `is_task_error`, and `is_silent_error` move from `@fuzdev/gro/task.ts` to `@fuzdev/gro/task_error.ts`, which imports nothing that reaches the process or the filesystem, so code that throws or matches a task's failure loads without the task runner ([a34b8b0](https://github.com/fuzdev/gro/commit/a34b8b0))
  
  **breaking** `@fuzdev/gro/task.ts` no longer exports them: import them from `@fuzdev/gro/task_error.ts`. `TaskError` stays on the bare `@fuzdev/gro` entry.

### Patch Changes

- deps: peer '@fuzdev/fuz_schema' `>=0.5.7`, admitting 0.6: the floor is the version whose named schema types (`ObjectSchema`, `StringSchema`, …) this package's declarations print when built against it, and 0.6.0's type changes compile here unchanged ([0820a2f](https://github.com/fuzdev/gro/commit/0820a2f))
- fix: a started child's `stdin.write` after `close()` resolves `false` without dropping the writes before it, where Node's write after the end destroyed the stream and lost what was still queued, the earlier write resolving `false` too ([f3bf10e](https://github.com/fuzdev/gro/commit/f3bf10e))

## 0.237.0

### Minor Changes

- feat: add the blake3 host module, `@fuzdev/gro/blake3.ts`: BLAKE3 over a `Uint8Array`, `hash` and the hashers `create_hasher`, `create_keyed_hasher`, and `create_derive_key_hasher` make, over `@fuzdev/blake3-wasm` on Node and the native `blake3` crate on `fgro`, where it needs no grant ([c38537c](https://github.com/fuzdev/gro/commit/c38537c))
- feat: add `fs.real_path`, an absolute path's real path with every symlink followed, on the fs root beside `open_dir` ([561725a](https://github.com/fuzdev/gro/commit/561725a))
  
  `FsPaths` resolves symlinks through the `Fs` it's built from, `fs.real_path` and a handle's `read_link`,
  never `node:fs` directly, so a hand-written `Fs` passed to `create_fs_paths` needs a `real_path`.
  
  **breaking** an `FsPaths` path holding a NUL byte or a lone surrogate is a `TypeError`, as for every fs op,
  where a NUL byte was an `io_error` and a lone surrogate could resolve as the U+FFFD name it encodes to.
- feat: hold the host modules to the runtime's contract: every error's `message` is exactly `kind: target`, the detail in its `cause`, which `format_error_detail` prints, the error classes take no message, `FsErrorKind` has `not_granted`, `list` and `fs_search` sort by the names' UTF-8 bytes, and the handles' methods are frozen ([01cc208](https://github.com/fuzdev/gro/commit/01cc208))
  
  **breaking** `FsError`, `SpawnError`, and `NetError` take no message: the constructors are
  `new FsError(kind, path, options?)`, `new SpawnError(kind, program, options?)`, and `new NetError(kind, target, options?)`.
  Drop the third argument where one was passed, putting any detail in `{cause}`; an options object passed fourth moves to third.
  
  **breaking** an error's `message` is exactly `kind: target`, like `not_found: /p/a.txt` or `not_granted: example.com:443`,
  where it carried the OS's text or the module's explanation after it.
  That detail is the `cause`, by one rule: where the module has an explanation of its own (`../x climbs above /p`,
  `tool at /p/tool can't be read`), the `cause` is a plain `Error` holding it, whose own `cause` is the error the failure came from,
  if any; where the module has nothing to add, the `cause` is that error, unchanged (an fs op's Node error, a stream's error);
  and an error with nothing more to say than its kind and target, like `env`'s `not_granted` or a walk's `not_found`, has no `cause`.
  So spawn's `launch_failed` reason, a stat's error, and the `FsError` a `program_in` lookup met are now its cause's `cause`, where they were its `cause`.
  Code that matched or printed `message` for the detail prints the chain instead, with `format_error_detail` below;
  gro prints it when a task fails, a task or genfile module fails to import, a genfile fails, a deploy's build fails, an error goes uncaught, a program can't be started, a path can't be read, and in its warnings, after the stack where it prints one.
  `watch`'s errors are `FsError`s, so the same holds for them.
  
  `format_error_detail(error)` in the new grant-free module `@fuzdev/gro/error_detail.ts` prints an error's message
  followed by its chain of causes, each in parentheses inside the one before, at most `MAX_ERROR_CAUSES`,
  control and bidirectional characters escaped, and never throws, and `format_error_causes(error)` prints the chain alone,
  for after a stack: what a program that shows a host module's failure to a person calls.
  
  **breaking** `FsErrorKind` gains `not_granted`, a reach outside what the run granted, which only the runtime's builtin module throws;
  the Node module checks no grant and never throws it. An exhaustive `switch` over the kinds needs a case for it.
  
  **breaking** `list` yields a directory's entries sorted by name, comparing the names' UTF-8 bytes (code point order),
  where the order was the filesystem's, and it reads the whole directory before yielding the first entry.
  A listing holding a name that isn't UTF-8 fails with `io_error` before any entry, where entries before it could be yielded first.
  Code that sorted a listing itself can drop the sort if byte order is the order it wants;
  JS's default sort compares UTF-16 code units, which puts an astral name before U+E000 to U+FFFF, and `localeCompare` follows a locale.
  
  **breaking** `fs_search` sorts its results by path segment by segment, each compared by code point, its UTF-8 byte order:
  `list`'s order taken depth-first, where it sorted whole paths with `localeCompare`, whose order changed with the process's locale
  (`B.ts` now comes before `a.ts`, and `a/z.ts` before `a-b.ts`).
  Pass `sort: false` and sort the results yourself for another order.
  
  **breaking** the methods of every `fs`, `spawn`, `net`, and `watch` handle, the functions of the `fs` and `watch` roots,
  and those of a spawned child's streams and iterators are frozen, as their prototypes already were,
  and so is a generator method's own `prototype` (`list`'s, which every listing inherits from),
  so writing a property on one (`fs.project.read.cache = …`) is a `TypeError` in strict code, where it was stored on the function every holder shares.
  Keep such a value beside the handle instead.
- fix: fs and spawn handles, their roots, `FsPaths` and its opened paths, and `spawn_restartable`'s result are null-prototype, so awaiting one adopts no polluted `Object.prototype.then` ([618f0a6](https://github.com/fuzdev/gro/commit/618f0a6))
  
  **breaking** these objects no longer inherit from `Object.prototype`, so coercing one to a string
  (`${handle}`, `String(handle)`) is a `TypeError` where it gave `[object Object]`, `handle instanceof Object`
  is false, and `hasOwnProperty` and `toString` are gone from them. An opened path no longer strictly equals a
  plain object literal with the same fields.
- feat: split the process host module into nine modules, one per kind of authority, each exporting a binding of its name: `env`, `args`, `exit` (`exit`, `set_exit_code`), `stdin`, `stdout`, `stderr`, `cwd`, `pid`, and `runtime_version`, with the errors in `env_error.ts` and `stdio_error.ts` ([8d8d194](https://github.com/fuzdev/gro/commit/8d8d194))
  
  **breaking** `@fuzdev/gro/process.ts` and `@fuzdev/gro/process_error.ts` are removed. Import each member from its own module:
  
  | was | now |
  | --- | --- |
  | `process.env` (`Env`) | `env` from `@fuzdev/gro/env.ts` (`Env` too) |
  | `process.args` | `args` from `@fuzdev/gro/args.ts` |
  | `process.exit(code?)` | `exit(code?)` from `@fuzdev/gro/exit.ts` |
  | `process.set_exit_code(code)` | `set_exit_code(code)` from `@fuzdev/gro/exit.ts` |
  | `process.stdin` (`ProcessInput`) | `stdin` from `@fuzdev/gro/stdin.ts` (`ProcessInput` too) |
  | `process.stdout` (`ProcessOutput`) | `stdout` from `@fuzdev/gro/stdout.ts` (`ProcessOutput` too) |
  | `process.stderr` | `stderr` from `@fuzdev/gro/stderr.ts` |
  | `process.cwd()` | `cwd()` from `@fuzdev/gro/cwd.ts` |
  | `process.pid` | `pid` from `@fuzdev/gro/pid.ts` |
  | `process.runtime_version` | `runtime_version` from `@fuzdev/gro/runtime_version.ts` |
  | `Process` | none: take the narrowest thing a function uses, a stream, a record, a string, or a function |
  | `ProcessError` `not_granted`, from `env` | `EnvError` from `@fuzdev/gro/env_error.ts`, whose message is exactly `not_granted: NAME`, the variable's name with no detail after it |
  | `ProcessError` `io_error`, from a stream | `StdioError` from `@fuzdev/gro/stdio_error.ts`, whose message is exactly `io_error: STREAM`, the stream's error its `cause` (print the chain with `format_error_detail`) |
  | `new ProcessError(kind, target, message?, options?)` | `new EnvError(kind, target, options?)` or `new StdioError(kind, target, options?)`, which take no message: the message is always `kind: target` |
  | `is_process_error(error, kind?)` | `is_env_error(error, kind?)` or `is_stdio_error(error, kind?)` |
  | `ProcessErrorKind` | `EnvErrorKind` or `StdioErrorKind` |
  
  The methods of `env`'s and the streams' handles are frozen, with their prototypes, so writing a property on one is a `TypeError`.
  
  A module that imported `{process}` from Gro now reads Node's global under that name, so remove every `process.` use of the old import, not only the import line. `exit`, `set_exit_code`, and `cwd` are frozen functions that take no receiver, where the old methods threw on one other than `process`. Only `cwd.ts` checks the working directory when it loads, so importing another of these modules no longer throws in a removed working directory.
  
  **breaking** `render_sveltekit_shim_app_env_vars` in `@fuzdev/gro/sveltekit_shim_app_env_vars.ts` takes `env_module_specifier` as the env host module's URL, where it took `process_module_specifier`; the env files module's URL, which `env_module_specifier` named before, is `env_files_module_specifier`.
- fix: a spawn call's `cwd` must be an fs handle from this copy of Gro, checked as `program_in` checks its `dir` ([ca32e89](https://github.com/fuzdev/gro/commit/ca32e89))
  
  **breaking** a forged object with an absolute `path`, or a handle from another copy of Gro's `fs`, passed as
  `cwd` to `run`, `out`, `out_bytes`, or `start` is a `TypeError`, where before the child started in the
  directory its `path` named.
- feat: rename the `args.ts` module to `task_args.ts` and the `env.ts` module to `env_files.ts`, freeing the names for host modules ([344af2b](https://github.com/fuzdev/gro/commit/344af2b))
  
  **breaking** import `@fuzdev/gro/task_args.ts` where you imported `@fuzdev/gro/args.ts` (`CliTaskArgs`, `to_task_args`, `to_raw_rest_args`, the forwarded-argv functions), and `@fuzdev/gro/env_files.ts` where you imported `@fuzdev/gro/env.ts` (`load_env`, `load_from_env`, `load_env_file`, `to_default_env_files`, `resolve_env_vars`). The exports keep their names.
  
  **breaking** `render_sveltekit_shim_app_env_vars` in `@fuzdev/gro/sveltekit_shim_app_env_vars.ts` takes `env_files_module_specifier` where it took `env_module_specifier`.
- feat: rename `TaskContext.args` to `task_args`, so a task's parsed args never shadow an imported `args` ([344af2b](https://github.com/fuzdev/gro/commit/344af2b))
  
  **breaking** every task's `run` reads `task_args` where it read `args`, like `run: async ({task_args, log}) => {...}`, and so does any `PluginContext` consumer and any code that builds a `TaskContext`. The task's `Args` schema export and `Task<TArgs>` are unchanged.
- fix: `watch.dir`'s `dir` must be an fs handle from this copy of Gro, checked as a spawn call's `cwd` is ([6d45406](https://github.com/fuzdev/gro/commit/6d45406))
  
  **breaking** a forged object with an absolute `path` and a `list`, or a handle from another copy of Gro's
  `fs`, passed to `watch.dir` is a `TypeError` naming `dir`, where before the watch was on the directory its
  `path` named.

### Patch Changes

- fix: a task that throws a host module's error (`FsError`, `SpawnError`, `NetError`, `EnvError`, `StdioError`) is reported as failing, with its stack, and no longer as an unexpected error with the hint to reinstall and run `gro clean` ([69e0954](https://github.com/fuzdev/gro/commit/69e0954))
- fix: Gro runs when its install path holds URL or JS string syntax, like `#`, `%20`, or `"`, since `spawn_with_loader_args` encodes its `data:` URL and registers the loader by its file URL ([771755a](https://github.com/fuzdev/gro/commit/771755a))
- fix: the module graph never reads a file whose path from the watched directory passes through a `node_modules` directory, so a `#` mapping to a package like `"#dep": "dep"` no longer resolves the package's own imports or logs an error for a missing optional peer ([d183557](https://github.com/fuzdev/gro/commit/d183557))
- fix: a `.css`, `.svg`, or `?raw` import through Gro's loader is exactly the file's text, never evaluated, so a `${…}` in the file no longer runs as JavaScript or fails the import, and its line endings are kept ([03992aa](https://github.com/fuzdev/gro/commit/03992aa))
- fix: `set_mode` takes `-0` as `0`, which aborted the process on Node 24, whose `chmod` binding asserts an int32 mode ([2ca6c8c](https://github.com/fuzdev/gro/commit/2ca6c8c))
- fix: `spawn` listens for the host's signals before it launches a child, so a signal that reaches the host while a child starts is handled as it is once the child runs (a `SIGTERM` sent on to an inheriting child, the group of a group-leading one killed), where the signal ended the host and left the child running; a launch that fails keeps the listeners and the event loop for two more turns, so a signal that came during it still ends the host ([3ca6e81](https://github.com/fuzdev/gro/commit/3ca6e81))

## 0.236.0

### Minor Changes

- feat: add `program_in` and `find_in` to the spawn host module, running a program beneath an fs handle ([4aacfe9](https://github.com/fuzdev/gro/commit/4aacfe9))
  
  `spawn.program_in(dir, name, options?)` resolves a relative `name` beneath the directory of `dir`, an fs
  handle, by the handle's own rules, and pins it as `program` pins a name containing `/`: an absolute name,
  a climb above `dir`, an absolute symlink, or a relative one that climbs out is `not_granted`, and a link
  that stays inside is followed. `find_in` returns `null` where `program_in` throws `not_found`, and a
  permission error resolving the name is `not_executable`, never a miss. `dir` must be a handle from this
  copy of `fs`, else a `TypeError`, and a narrowed root refuses both.
  
  **breaking** the `Spawn` interface grows these methods, so a hand-written implementation or fake of it
  no longer typechecks until it has them.
  
  **breaking** the spawn module's `PATH` walk skips every `node_modules/.bin` entry, like those `npm run`
  and `deno task` put ahead of the rest, so a dependency's bin can no longer shadow a bare name like
  `spawn.program('git')`. A project's tools are reached by a name containing `/`, as `find_cli` does, so a
  tool found before only through an ancestor's `node_modules/.bin` on `PATH`, as a workspace hoists one,
  is now `not_found` unless it's also installed elsewhere on `PATH`.

### Patch Changes

- fix: `set_times` stores an integer millisecond exactly on Node 24 ([8dde85b](https://github.com/fuzdev/gro/commit/8dde85b))
  
  Node's libuv truncates the seconds `utimes` takes to a microsecond on libuv 1.51 (Node 24.14) and to
  a nanosecond on 1.52.1 (Node 26.13). The Node implementation aimed half a nanosecond past the time, so on Node 24 a
  time whose seconds double fell short of it, like `1700000000123`, was stored a whole microsecond
  short and `stat` read it back as `1700000000122.999`. It now aims half the platform's step past the
  time and splits off whole seconds first, so on Node 24 every integer millisecond through 2242 is
  stored exactly and any other time within a microsecond. On Node 26 a time is stored within half the
  seconds double's spacing, as before, and `stat` shows an integer millisecond exactly outside the
  spans where that spacing is coarser than the milliseconds double's. Bun and Deno, which set times
  without libuv, keep the nanosecond aim.

## 0.235.0

### Minor Changes

- feat: add `read_link` to the fs host module's `FsReadDir`, and `set_times`, `set_mode`, and `symlink` to `FsDir` ([bdfe410](https://github.com/fuzdev/gro/commit/bdfe410))
  
  `symlink(path, target)` takes the path first and stores any target verbatim, returning `'created'` or
  `'exists'`; a link's target is data, and following it stays confined. `set_times` takes milliseconds,
  `set_mode` an integer from `0` to `0o777`, each else a `TypeError`.
  
  **breaking** `FsReadDir` and `FsDir` grow these ops, so a hand-written implementation or fake of either
  no longer typechecks until it has them.
  
  **breaking** `write`'s `mode` is masked to `0o777`, so a sticky bit it used to set on a new file is
  dropped, and a mode that isn't an integer from `0` to `0o7777`, like the string `'755'` Node parsed as
  octal, is a `TypeError`.
  
  `gro_plugin_sveltekit_library` makes a package's bins executable with `set_mode` rather than spawning
  `chmod +x`, adding the execute bits for everyone whatever the umask and dropping a setuid, setgid, or
  sticky bit.

## 0.234.0

### Minor Changes

- feat: add the `watch` host module, `watch.dir` over an fs handle, in `@fuzdev/gro/watch.ts` ([0ef2484](https://github.com/fuzdev/gro/commit/0ef2484))

### Patch Changes

- fix: declaration maps resolve to the shipped source, so go-to-definition lands in `src/lib` ([d6db0c6](https://github.com/fuzdev/gro/commit/d6db0c6))
- deps: peer '@fuzdev/fuz_schema' `^0.5.7`, whose named schema types (`ObjectSchema`, `StringSchema`, …) this package's declarations print when built against it ([94cfc10](https://github.com/fuzdev/gro/commit/94cfc10))

## 0.233.0

### Minor Changes

- feat: add `gro_plugin_server`, a dev server beside Vite restarted by the module graph ([b11aa59](https://github.com/fuzdev/gro/commit/b11aa59))
  
  `gro_plugin_server({entry})` in `@fuzdev/gro/gro_plugin_server.ts` runs a server entry during
  `gro dev` with Gro's loader, as `gro run` runs a file, and restarts it when the entry or anything it
  imports changes, per the task context's `graph`, a burst of changes restarting it once. A server that
  exits on its own is logged and comes back on the next change. Options are `entry`, `env_file`
  (default `.env.development`, its vars beneath the host's environment, `null` for none), `env` (over
  both, `NODE_ENV` defaulting to `development`), and `watch` (default `true`, `false` to start it
  with no restarts). `gro dev --no-watch` starts no server, since it tears down right after setup.
  `load_env_file` in `@fuzdev/gro/env.ts` loads one env file's vars, `null` for a missing file.
  
  **breaking** `gro_plugin_deno_server` is removed. A Deno server's project moves to a Node entry under
  `gro_plugin_server`: its `port` and `host` become `env: {PORT, HOST}` (or the env file's values),
  `permissions` and `flags` have no counterpart, and `entry` has no default. `env` takes only strings,
  an `undefined` value no longer unsetting a name.

## 0.232.0

### Minor Changes

- fix: a `#!` script spawned through a symlink runs at the path it was found at, so its `$0` is the name it was called through ([ded0d0f](https://github.com/fuzdev/gro/commit/ded0d0f))
  
  A script that dispatches on `$0`, like Debian's `psql` and `pg_isready` (links to the `pg_wrapper`
  Perl script), failed or exited 0 with no output, as it saw the pinned real path. A native binary
  still runs at its pinned real path with the granted name as `argv[0]`.
  
  **breaking** a script is pinned by identity, its device and inode: at each launch its found path
  must still lead to the same file, or the call throws `SpawnError` of kind `launch_failed` where it
  used to run the file at the pinned path. That refuses a link retargeted or removed and a file
  renamed over the script, linked or not, while the same file reached by a new real path still runs.
  A script behind a `node_modules/.bin` link sees the `.bin` path as `$0` (a Node script's
  `process.argv[1]`), as from a shell.
- fix: `gro check` skips its test step in a project that doesn't declare Vitest ([dde6f5f](https://github.com/fuzdev/gro/commit/dde6f5f))
  
  **breaking** only a `dependencies` or `devDependencies` entry for Vitest counts now, so `gro test` in
  a project only peered on Vitest throws where it used to run, and its message is now
  `no test runner found, add vitest to devDependencies`. `package_json_has_dependency` loses its
  `include_peer` param and never counts peer deps. `gro test` reads `package.json` without the schema,
  so one the schema refuses no longer fails it.
  
  `gro check` with no Vitest declared, no `-- gro test` section, and no nonempty `-- vitest` one
  skips the test step with a log line, or fails naming the test files `gro test` would run when
  there are any, so a repo that loses the dependency can't pass without its tests. `gro test` and
  `gro check` with Vitest declared but not installed still fail with the install hint.

## 0.231.0

### Minor Changes

- feat: `SpawnProgram.out` and `out_bytes` take a `Uint8Array` as `stdin`, sent to the child while its output is read ([757cd8f](https://github.com/fuzdev/gro/commit/757cd8f))
- fix: `gro sync` and `gro typecheck` run `svelte-kit sync` only for a project with SvelteKit in its dependencies ([e25287e](https://github.com/fuzdev/gro/commit/e25287e))
  
  **breaking** `sveltekit_sync_if_available` is removed: gate `sveltekit_sync` on the new `project_has_sveltekit_app`.
  A project declaring SvelteKit without it installed now fails `gro typecheck` with the install hint.
  The sync before every task reads `package.json` too, so a `svelte-kit` on `PATH` no longer runs in
  a project that doesn't declare it. A project only peered on SvelteKit isn't synced by any of them.

## 0.230.0

### Minor Changes

- feat: every function in `git.ts` taking a branch or tag name refuses one git would read as more ([3cd38b6](https://github.com/fuzdev/gro/commit/3cd38b6))
  
  **breaking** a refspec or pattern like `:deploy`, `a:b`, or `ma*`, a name beginning with `-` or `+` or
  `refs/`, `HEAD`, `@`, and anything else `git check-ref-format --branch` refuses throw a `TaskError`
  before git runs. `git_fetch` no longer takes a refspec: use `git_fetch_force(git, origin, branch)` for
  `+branch:branch`. On a detached `HEAD`, `git_push` and `git_push_to_create` refuse the current branch
  and `git_remote_branch_exists` without a branch name throws.
- feat: add the `net` host module, `net.fetch` and `net.narrow`, in `@fuzdev/gro/net.ts`, with `NetError` in `net_error.ts` ([5c2ebcf](https://github.com/fuzdev/gro/commit/5c2ebcf))
- fix: `SpawnProgram.out` and `out_bytes` hold each stream in one array, so many small writes cost only their bytes ([01ad35b](https://github.com/fuzdev/gro/commit/01ad35b))
- feat: add `SpawnProgram.out_bytes` and `SpawnOutOptions.stdin`, capturing bytes and keeping the terminal for commands that may prompt ([a2c030d](https://github.com/fuzdev/gro/commit/a2c030d))
  
  **breaking** `SpawnProgram` gains a required `out_bytes`, so a hand-written `SpawnProgram` needs one.
- fix: `spawn_restartable` copies its `args` and `options` at creation ([b23957d](https://github.com/fuzdev/gro/commit/b23957d))
  
  A caller changing its array, options object, or `stdio` tuple afterward no longer changes what a
  restart runs. `cwd` and `signal` stay the same handle and signal, so aborting still stops a child.
- feat: `git_current_branch_name` throws on an unborn branch ([50d6eae](https://github.com/fuzdev/gro/commit/50d6eae))
  
  **breaking** it used to return the literal `HEAD`, which read as a branch name. The `TaskError` names
  the case and the fix, and it now reaches what reads the branch first: `git_checkout` throws from an
  unborn branch instead of switching away from it, so `gro deploy` and `gro publish` fail from an unborn
  branch, as do `git_push`, `git_push_to_create`, and `git_remote_branch_exists` with no branch. A detached `HEAD` still returns `HEAD`. `gro deploy` still replaces a deploy clone left on
  an unborn branch, and `gro commit` still makes a repo's first commit.
- fix: a dry `gro upgrade` no longer runs `npm cache clean --force` on an ETARGET failure ([6ef66ec](https://github.com/fuzdev/gro/commit/6ef66ec))
  
  `install_with_cache_healing` takes `heal_cache`, `true` by default, and `gro upgrade` passes `false`
  when dry, so the failure surfaces and nothing outside the dry install runs.

## 0.229.0

### Minor Changes

- feat: `gro publish` reads `SECRET_GITHUB_API_TOKEN` from the parent directory's `.env` too ([d8c7885](https://github.com/fuzdev/gro/commit/d8c7885))
  
  One token in a workspace's `.env` serves its repos again, for this key only. `load_from_env` still
  reads only the project's `.env` by default.

## 0.228.0

### Minor Changes

- feat: `gro build` no longer runs `npm link -f` for a package with `bin` ([1a65f41](https://github.com/fuzdev/gro/commit/1a65f41))
  
  **breaking** a build never writes outside its project. Run `npm link` once to get a package's CLI on
  `PATH`, the link lasts across builds because the plugin still makes the binaries executable.
- fix: `gro build` verifies only builds that started clean, and `--allow_dirty` no longer caches a changed tree ([62015d7](https://github.com/fuzdev/gro/commit/62015d7))
  
  The post-build check compared a coarse status, so a dirty start hid most changes while still failing
  on some. It now applies only to a clean start. A clean start that changes under `--allow_dirty`
  passes without saving its build cache, which used to record that tree under the commit.
- Update dependencies (BREAKING CHANGES) ([d579c1b](https://github.com/fuzdev/gro/commit/d579c1b))
  
  Breaking dependency changes:
  - @fuzdev/fuz_util: 0.80.0 → 0.81.0 (minor)
- fix: `gro deploy --dry` keeps an existing local target branch, and `--origin` works on a fresh clone ([07d5076](https://github.com/fuzdev/gro/commit/07d5076))
  
  A dry deploy clones the local target branch as it is, where it used to overwrite it from the remote.
  The deploy clone now names its remote after `--origin`, so `git remote set-url` finds it.
- **breaking** feat: `rewrite_svelte_ts_imports` is no longer exported ([118edbc](https://github.com/fuzdev/gro/commit/118edbc))
  
  fix: the dist import rewrite leaves template strings and comments as written in `.js` and `.svelte` output, rewriting only the import requests tsv parses, so a generated-code template holding `from './x.ts'` ships intact; `require('./x.ts')` is no longer rewritten and `` import(`./x.ts`) `` now is; a type-position `import('./x.ts')` in a `.svelte` script, erased at compile time, is left as written; a file that doesn't parse falls back to the pattern with a warning; add `rewrite_dist_file_imports`
- **breaking** feat: `should_trigger_gen` takes the changed file's `dependents` set instead of the graph, and `normalize_gen_config` takes the genfile's id ([245e7c5](https://github.com/fuzdev/gro/commit/245e7c5))
  
  fix: `gro dev --no-watch` runs gen once, in-process through the gen plugin, so it no longer needs a `gro` on `PATH` or in `.bin`; a config without `gro_plugin_gen` no longer gets a gen there, as in watch mode
  
  fix: `gro gen` prints a genfile's `TaskError` as its message, with no stack
  
  fix: a genfile deleted after `gro dev` queued it no longer fails the batch
  
  fix: invalid gen `inputs` are refused naming the genfile, failing it in `gro gen` and logging once per genfile in `gro dev`: `inputs` that aren't `'all'` or an object, `files` or `patterns` that aren't arrays of strings, and a pattern starting `./` or `../` or holding the project root's absolute path (a leading `/` is still the root anchor)
  
  fix: `gro task <dir>` reports an unreadable subdirectory as an error with no stack
  
  fix: `gro` exits `128` plus the signal's number for a task killed by a signal, like a shell
- fix: `gro gen` fails for a named directory with no genfiles ([41bcad1](https://github.com/fuzdev/gro/commit/41bcad1))
  
  **breaking** `gro gen src/foo` used to pass doing nothing, with or without `--check`. The default
  scan of `src/` still passes for a project with no genfiles.
- add `git.ts`, git over a `SpawnProgram`, and move every git call in Gro onto it ([2915d1b](https://github.com/fuzdev/gro/commit/2915d1b))
  
  `git.ts` carries `GitOrigin`, `GitBranch`, and the `git_*` functions Gro uses, each taking the `git`
  program as its first argument and a `cwd` handle in its options, so `@fuzdev/fuz_util/git.ts` is no
  longer used here. A root builds the program, with `GIT_LOCAL_PASS_ENV` for a read of the local repo
  and `pass_env: 'all'` where git commits or reaches a remote.
  
  `library_load_from_repo` and `library_cache_key` take a `LibraryLoadDeps` of `{fs_paths, git}` in
  place of `fs_paths`. `BuildCacheDeps` gains `git`, and `compute_build_cache_key` takes
  `{git, log}` in place of `log`; `save_build_cache_metadata` takes the new narrower `BuildCacheSaveDeps`.
  
  A name passed to git now follows `--end-of-options`, and `git_pull` throws for an origin or branch
  beginning with `-`, closing a path where `--upload-pack=...` given as `--origin` ran that command.
  A local read stopped before it finished now throws instead of returning what it had read.
  Local reads capture with `out` under a cleared child environment.
  
  `git_current_commit_hash` takes no branch and reads `HEAD` through `rev-parse`, so a detached
  `HEAD` has a commit, a branch named like another can't shadow it, and a remote's `HEAD` no longer
  keys the cache. `gro build` in a directory that isn't a repo now builds, warning that the cache
  isn't reused, where it used to fail reading the branch.
  
  A failed `git status` no longer reads as clean: `gro build`, `gro deploy`, `gro publish`, and
  `gro check --workspace` throw on a repo git can't read, like a corrupt index or dubious ownership.
  A directory that isn't a repo still reports no changes, and the library cache key is `null` for an
  unreadable repo, so its analysis runs fresh. A local read whose output was truncated now throws.
  
  `gro commit` and `gro changeset` stop with a `TaskError` when `git commit` fails rather than
  pushing anyway. A task that needs git and can't find it says so as a `TaskError`, and
  `gro check --workspace` passes with a warning.
- **breaking** feat: `to_root_path` and `print_path` no longer take a `Paths` parameter ([4ad10fe](https://github.com/fuzdev/gro/commit/4ad10fe))
- add the process host module, `process.ts` and `process_error.ts` ([8f7752c](https://github.com/fuzdev/gro/commit/8f7752c))
  
  `process` is a frozen handle on the running process: `env` (`get`, `get_all`, `narrow`, a
  read-only snapshot taken at load, narrowing by exact names only), `args`, `cwd()`, `exit`,
  `set_exit_code`, `stdin`, `stdout`, `stderr`, `pid`, and `runtime_version`. `ProcessError` has
  kinds `not_granted`, a name outside a narrowed `Env`, and `io_error`, with `is_process_error`.
- move Gro's bare `process.*` onto the process host module, and keep the run's exit code on a broken pipe ([f74fbcd](https://github.com/fuzdev/gro/commit/f74fbcd))
  
  Roots (tasks, `invoke.ts`, `gro.ts`, plugin modules, the rendered `$app/env/*` shims) import `process`
  from the host module, and library code takes what it needs as parameters, with no `process.cwd()`
  or `process.argv` defaults:
  
  - `to_task_args`, `to_raw_rest_args`, `to_implicit_forwarded_argv`, `to_forwarded_argv`, `to_forwarded_args`,
    and `to_forwarded_args_by_command` take the CLI args after the CLI's own path (`process.args`) or
    the `raw_rest_args` derived from them, plus a `root` where a task path is normalized.
    `to_implicit_forwarded_argv`'s order is now `(task_name, cli_args, root, command?)`.
  - `invoke_task` and `run_task` take a `raw_rest_args` option, and `invoke_cli` a fourth `raw_rest_args`.
  - `to_task_path`, `to_input_path`, `to_input_paths`, and the `internal/task_hints` functions require a `root`.
  - `load_from_env(fs_paths, ambient_env, key, paths?)` takes a plain record of the ambient env,
    and `LoadEnvOptions.ambient_env` is required.
  - `configure_colored_output_with_path_replacement` and `map_child_process_output` take the output targets,
    `install_with_cache_healing` an `stderr` or an injected `run`, and writes are awaited.
  - `spawn_with_loader` and `spawn_with_loader_args` take `node_env`.
  - `run_svelte_package` takes `forwarded_argv`, `load_build_cache_dependencies` takes `runtime_version`,
    and the build cache's `node_version` becomes `runtime_version`, so an older `.gro/build.json` is a miss.
  
  A broken stdout or stderr pipe no longer crashes the CLI or changes its exit code: the run finishes
  with its own, so `gro foo | head` exits `0` only when `foo` passed, a failing task or a
  `process.exitCode` keeps its code, and a run that never ends on its own, like `gro dev | head`,
  runs until signalled. An uncaught error waits a few seconds at most for its output to be accepted
  before exiting with its code.
  
  `$app/env/*` read the ambient env through the process host module, so a task writing `process.env`
  and then importing `$app/env/*` sees the value from when that module loaded, in the CLI before any task runs.
- fix: `gro publish` commits the release before building, so its tag lands on the release commit ([8cc481e](https://github.com/fuzdev/gro/commit/8cc481e))
  
  `changeset publish` tags `HEAD`, and the release commit used to come after it, leaving every tag on
  the commit before the version bump. The build and the publish now run on the release commit. A
  failed commit stops before npm has the version, and a failed build or `changeset publish` leaves
  the release commit local, undone with `git reset --hard HEAD~1`.
- feat: `gro publish` resumes an untagged release commit, and `--optional` works on Changesets 3 ([8c75fbf](https://github.com/fuzdev/gro/commit/8c75fbf))
  
  A release commit with no tag is a publish that stopped at the build or `changeset publish`, and
  rerunning `gro publish` now picks up from it. Gro reads `.changeset` itself to decide whether there
  is anything to release, since `changeset version` exits `1` with no changesets on Changesets 3,
  which failed `gro publish --optional` and `gro release` for a package with nothing to publish.
  `gro publish` with no changesets now says so, `--dry` included.
- fix: a `SIGTERM` sent to `gro` alone now reaches the whole task tree ([9892023](https://github.com/fuzdev/gro/commit/9892023))
  
  The spawn host module sends a host's `SIGTERM` on to children with an inherited stream, so each
  layer of the CLI passes it down instead of leaving the rest running. `SIGINT` and `SIGHUP` still
  come from the terminal.
- move `cli.ts` onto the spawn host module ([7a61f36](https://github.com/fuzdev/gro/commit/7a61f36))
  
  `find_cli` is `find_cli(spawn, name, options?)`, synchronous, returning a `SpawnProgram` or `null`,
  and `find_local_cli` finds only the project's `node_modules/.bin`. `Cli`, `resolve_cli`, and `to_cli_name`
  are removed. `spawn_cli` and `spawn_cli_process` take a `SpawnProgram` and return a `SpawnResult` and a
  `SpawnChild`, with the new `spawn_result_is_ok` and `to_spawn_result_message` to check a result.
  `sveltekit_sync`, `sveltekit_sync_if_available`, `sveltekit_sync_if_obviously_needed`, and
  `run_svelte_package` take a `Spawn`, and their CLI options take a name only.
  `map_child_process_output` and `configure_colored_output_with_path_replacement` take a `SpawnChild`
  and return a promise that resolves once its output is written.
  
  A CLI found through `find_cli` or `find_local_cli` now fails for a file the kernel won't run, without
  execute permission or neither `#!` nor ELF, rather than being found by existence alone. A `--*_cli`
  naming an absolute path or one above the project is refused. These and a program that can't start
  are a `TaskError` with the message of the `SpawnError`, which is its `cause`, so a task fails with
  that message instead of an unexpected error. A CLI that isn't found is still `null` from `find_cli`.
  A program found on `PATH` gets its bare name as `argv[0]` rather than its full path, and a task's
  child gets the environment as of the handle's creation, not of the spawn.
- move every remaining spawn onto the spawn host module, off `@fuzdev/fuz_util/process.ts` ([c02f2c2](https://github.com/fuzdev/gro/commit/c02f2c2))
  
  `install_with_cache_healing` and `install_with_cache_healing_or_throw` take a `Spawn` first, and
  their `cwd` is an fs handle; `NpmCommandRunner` receives the pinned `SpawnProgram`. Its environment
  is every host variable but `NODE_ENV`, `npm_config_production`, and `npm_config_omit`, unset for
  the child as before. `to_install_program_options` returns the program's options, and
  `sanitize_install_env` and the helpers' `env` option are removed, no caller having used them.
  
  `SpawnProgramOptions` gains `omit_env`, exact case-sensitive names `pass_env: 'all'` leaves out,
  refused with any other `pass_env`.
  
  `spawn_with_loader` takes the `node` program first, the root deciding its environment, and returns
  the spawn host module's `SpawnResult`.
  
  New `spawn_restartable.ts`, `spawn_restartable(program, args, options)`, a restartable child over a
  `SpawnProgram` for what `spawn_restartable_process` did. `gro_plugin_deno_server` uses it, resolving
  `deno` once at setup with the host's environment plus its explicit values; a missing `deno` now
  fails `gro dev` with the host module's message instead of logging a started server that never ran.
  
  `chmod` for a package's bins and `<pm_cli> link -f` go through the host module, a missing `chmod` or
  package manager reported as the `SpawnError` message. `gro deploy` writes the initial `.gitkeep`
  through `fs`. An uncaught `TaskError` prints its message without a stack. `pm_cli` is a name on `PATH` or a
  project-relative path, and an absolute path is refused.
  
  A project still using `fuz_util`'s spawn for a long-lived child (a `gro.config` plugin) no longer has
  it killed by Gro on an uncaught exception. `spawn_restartable` is the replacement.
- fix: a `SpawnChild`'s output chunks no longer adopt a polluted `Object.prototype.then`, and `GIT_LOCAL_PASS_ENV` is frozen ([2ec8588](https://github.com/fuzdev/gro/commit/2ec8588))
- fix: dry runs no longer act, and failed commands no longer exit `0` ([acf5236](https://github.com/fuzdev/gro/commit/acf5236))
  
  `gro deploy --dry` keeps the local target branch where it used to delete it when the remote one is
  missing. `gro upgrade --dry` no longer pulls, deletes `node_modules` or the lockfile, or runs
  `gro sync`, and still passes `--dry-run` to the package manager and refuses paths outside the
  project. `gro publish --dry` now refuses a `package.json` with no version or no parseable
  `repository`, as a real publish does.
  
  A `TaskError` now fails `gro changeset` for a failed `changeset init`, `changeset add --empty`, the
  interactive `changeset`, or `git add`; `gro clean --git` for a failed
  `git remote prune`; `gro upgrade` for a failed `gro sync`; and `gro dev --no-watch` for a failed
  `gro gen` or genfiles with no `gro` to run them. Watch mode keeps running through a failed gen.
  
  `gro release --force_build` now reaches the build in `gro publish`, which gains `--force_build`.
  `gro publish` pushes with `git push --follow-tags --end-of-options <origin> <branch>`, honoring
  `--origin` and `--branch`, and its recovery messages name that command.
  
  `gro changeset` writes `--changelog` to the config whichever access is chosen, and logs when it
  skips the commit and push because the workspace isn't fully staged. `gro deploy`'s build-failure log
  says what happened to the remote branch rather than claiming no git changes. A `throw undefined` or
  `throw null` reaching the CLI's uncaught handler now exits `1` rather than crashing it.

## 0.227.0

### Minor Changes

- feat: add `@fuzdev/gro/fs.ts`, the fs host module, with its Node implementation: directory handles that confine relative paths beneath them (narrowed with `dir`, read-only with `readonly`), a typed `FsError` thrown by default with a no-error path for each op's expected failure, and `fs.project`, `fs.open_dir`, and `fs.temp_dir` (see `src/docs/host_modules.md`) ([cdb09c3](https://github.com/fuzdev/gro/commit/cdb09c3))
  
  feat: add `@fuzdev/gro/fs_search.ts`, a recursive search of a directory through an fs handle, and move Gro off `@fuzdev/fuz_util/fs.ts` onto the fs host module; a permission error, a path through a file, or a symlink loop now throws where Gro used to read it as a missing file, a directory removed while Gro searches it throws instead of the search finding nothing, and a build cache file Gro can't read is left in place rather than deleted
  
  **breaking** feat: `LIBRARY_CACHE_FILENAME` is no longer exported
  
  feat: move the rest of Gro's library and task code off `node:fs` onto the fs host module; an env file whose directory can't be read now throws where Gro skipped it, as an unreadable env file already did, and so does an unreadable ignore file, while a file `gro format` can't read fails the run
  
  feat: `gro format` and the `dist` import rewrite act on regular files only, as tsv's own walk does, skipping a symlink a sweep or glob finds; a path given to `gro format` that names an existing file is that file, its symlinks followed, even with glob syntax in its name like `src/routes/[slug]/+page.ts`, and a glob no longer follows a symlinked directory that its brace alternatives name; `.formatignore` shadows a sibling `.prettierignore`, which is read only without one
  
  feat: `gro deploy` copies a top-level symlink in the build as its target's contents, and the build's inner symlinks as written rather than made absolute
  
  feat: Gro writes a marker, `.gro/.gro_marker`, into a `.gro/` directory it creates, and `gro clean` keeps a `.gro/` symlinked to a directory outside the project that holds the marker and isn't inside a git work tree, like one on a tmpfs, and empties that directory, where it left a symlinked `.gro/` untouched; a `.gro/` linked anywhere else, to an existing directory Gro didn't create included, is unlinked with its target untouched and a warning saying why, as every other symlinked path it cleans is unlinked, so link `.gro/` to a path that doesn't exist yet for Gro to create and mark it; a dangling `.gro/` link is left alone, and Gro creates and marks its target on its next write
  
  **breaking** feat: `gro deploy` refuses, before any git op and with `--dry` too, a deploy dir that resolves to the project, `$HOME`, or an ancestor of either, one inside the project but not beneath `.gro/`, and an existing one that isn't a clone it made (a directory that's its own repo's top level with its own `.git` directory, the project's `origin`, and the local git config `gro.deploy-clone true`, which it now sets in each clone), leaving it in place for the user to remove; a clone without the tag is refused, and removing it lets `gro deploy` clone it again; a failed clone now fails the deploy before its remote is set
  
  **breaking** feat: `gro gen` and `gro gen --check` refuse an output that resolves outside the project or to the project directory itself, its symlinks followed, while a relative `filename` like `'../elsewhere/x.ts'` that stays inside it still works
  
  **breaking** feat: `gro upgrade` refuses a `--node_modules_path` or `--lockfile_path` that resolves outside the project, and `gro clean`, `gro deploy`, and Gro's other removals refuse `$HOME` and its ancestors as they refuse the project's
  
  feat: `gro format` skips a root file like `gro.config.ts` or `vite.config.ts` that's a symlink, as its sweep does
  
  feat: the fs host module refuses a symlink whose target isn't UTF-8, a real path that isn't, and a listing holding a name that isn't, with `io_error`, and a path holding a lone surrogate, with `TypeError`; `fs.temp_dir` throws `TypeError` for a prefix that isn't a string; `FsError` and its prototype are frozen
  
  **breaking** feat: `load_env` and `load_from_env` are async, and `LoadEnvOptions`, `EnvVarDeclarations`, `EnvVisibility`, and `env_var_has_visibility` move to `@fuzdev/gro/env_declarations.ts`
  
  feat: `fs_search` results carry the entry's `kind`
  
  **breaking** feat: `read_format_ignore` resolves to a matcher over absolute ids, reading the ignore file with gitignore semantics through tsv's `IgnoreStack`, so a directory pattern skips everything beneath it and `!` re-includes
  
  **breaking** feat: `BuildOutputEntry` drops `ctime` and its `mode` is the permission bits alone, and `BUILD_CACHE_VERSION` is `'3'`, so an existing build cache misses once
  
  feat: Gro refuses to load in a working directory whose path isn't UTF-8, which Node reports lossily as a different directory
  
  **breaking** feat: `FsError`, `FsErrorKind`, and `is_fs_error` move to `@fuzdev/gro/fs_error.ts`, a module that grants nothing, so code that only makes or matches an fs error doesn't import the host module
  
  feat: add `@fuzdev/gro/fs_paths.ts`, `FsPaths` and `create_fs_paths(fs)`, the boundary from paths that arrive from outside to fs handles (`open_path`, `open_dir_path`, `search_path`, `copy_path`, `empty_dir_path`, `remove_path`), resolving a relative path against `fs.project`, built at a composition root and passed down; its `remove_path` and `empty_dir_path` refuse the project, the working directory Gro loaded in, `$HOME`, and their ancestors, and `FsOpenedPath`, the handle and path it opens, is now public
  
  **breaking** feat: the build cache and `clean_fs` take an `FsPaths` and name their paths relative to its project: `load_build_cache_metadata(fs_paths)`, `validate_build_cache(fs_paths, metadata)`, `collect_build_outputs(fs_paths, build_dirs)`, `discover_build_output_dirs(fs_paths)`, `discover_dist_dirs(fs_paths)`, and `load_build_cache_dependencies(fs_paths)`, with `BUILD_CACHE_METADATA_PATH` the metadata's project-relative path; `save_build_cache_metadata`, `is_build_cache_valid`, and `create_build_cache_metadata` take `BuildCacheDeps` (`{fs_paths, log}`) first and their optional args as `BuildCacheKeyOptions` and `BuildCacheMetadataOptions`, whose `dependencies` is required; `compute_build_cache_key(log, config, options)`; `clean_fs(deps, options)` with `CleanFsDeps` (`{fs_paths, log?}`), `log` moving out of `CleanFsOptions`
  
  **breaking** feat: gen, input paths, the task registry, config loading, and task invocation take an `FsPaths` first, relative paths and default roots now the project's: `find_genfiles(fs_paths, input_paths, root_dirs, config, timings?, root?)`, `analyze_gen_results(fs_paths, gen_results)`, `analyze_gen_result(fs_paths, file)`, `write_gen_results(fs_paths, gen_results, analyzed, log)`, `get_possible_paths(fs_paths, ...)`, `resolve_input_paths(fs_paths, ...)`, `resolve_input_files`' `search` is required, `task_registry_find(fs_paths, dir, search_filters, root?)`, `task_registry_find_builtins(src_lib)` with an `FsReadDir`, `load_gro_config(fs_paths, dir?)`, `resolve_task(fs_paths, task_name, root?)`, and `invoke_cli(fs_paths, task_args, config)`; `InvokeTaskOptions` and `RunTaskOptions` require `fs_paths`, passed to nested tasks but not on `TaskContext`; `gen_task_registry` is a factory, so a genfile exports `gen_task_registry(create_fs_paths(fs))`
  
  fix: a genfile whose result isn't a `RawGenResult`, like a file whose `content` isn't a string (a stale `export const gen = gen_task_registry;`), fails naming the genfile and what it returned, and a genfile whose output fails to format fails rather than writing its outputs unformatted
  
  **breaking** feat: `package_json.ts`, `sveltekit_helpers.ts`, and the install helpers take an `FsPaths` first, relative paths and default directories now the project's: `package_json_load(fs_paths, dir?, cache?, parse?, log?)`, `package_json_sync(fs_paths, map_package_json, log, write?, dir?, exports_dir?)`, `package_json_update(fs_paths, update, dir?, write?)`, `package_json_write(fs_paths, serialized, dir?)`, `has_sveltekit_library(fs_paths, package_json)`, `sveltekit_tsconfig_is_unsynced(fs_paths, dir)`, `sveltekit_sync_if_obviously_needed(fs_paths, sveltekit_cli?)`, `run_svelte_package(fs_paths, options)`, and `gro_package_versions_load(fs_paths, gro_dir?, names?)`; `InstallOrThrowOptions` requires `fs_paths` with `throw_if_gro_packages_changed`; `package_json_load_for_gro()` is sync, reading Gro's `package.json` through the module system; the default config and `gro_plugin_sveltekit_library` build their own, so configs that name a plugin don't change
  
  fix: `package_json_update` and `package_json_sync` write the `package.json` in the `dir` they read, where they wrote the project's
  
  **breaking** feat: the remaining library functions that read or write files take an `FsPaths` (relative paths the project's, except `format_directory` and `read_format_ignore`, whose patterns and root still resolve against the cwd): `library_load_from_repo(fs_paths, repo_dir, options?)`, `library_cache_read(fs_paths, cache_path, key, log?)`, `library_cache_write(fs_paths, cache_path, key, result, log?)`, `update_changelog(owner, repo, fetch, fs_paths, path?, token?, log?, cache?)`, `load_env(fs_paths, options)`, `load_from_env(fs_paths, key, paths?)`, `rewrite_dist_imports(fs_paths, dist_dir?, log?)`, `format_directory(fs_paths, options)`, and `read_format_ignore(fs_paths, root)`; `RenderSveltekitShimAppEnvVarsOptions` requires `fs_module_specifier` and `fs_paths_module_specifier`, and the rendered `$app/env/*` modules import the fs host module to read the `.env` files

## 0.226.0

### Minor Changes

- Update dependencies (BREAKING CHANGES) ([913a246](https://github.com/fuzdev/gro/commit/913a246))
  
  Breaking dependency changes:
  - @fuzdev/fuz_util: 0.79.1 → 0.80.0 (minor)

## 0.225.1

### Patch Changes

- deps: the `@fuzdev/fuz_schema` peer is `^0.5.6`, whose empty object schemas infer `Record<string, never>` ([6912868](https://github.com/fuzdev/gro/commit/6912868))

## 0.225.0

### Minor Changes

- **breaking** feat: `update_changelog` and `github_fetch_commit_prs` take a required `fetch`, handed to fuz_util's `fetch_value`, which no longer defaults to `globalThis.fetch` ([a199a74](https://github.com/fuzdev/gro/commit/a199a74))
- deps: upgrade to `chokidar@6`, which requires Node `>=22.22` (Gro requires `>=24.14`) ([f123efe](https://github.com/fuzdev/gro/commit/f123efe))
- **breaking** refactor: remove unused API: `path_id_to_base_path` from `paths.ts`; `possible_paths_by_input_path` from `resolve_input_paths`'s result; `resolved_input_files_by_root_dir` from `resolve_input_files`'s and `find_genfiles`'s results; and `print_command_args` moves from `args.ts` to `cli.ts` ([0236016](https://github.com/fuzdev/gro/commit/0236016))
- **breaking** feat: `load_env` takes a `LoadEnvOptions` object (`{dev, env_dir?, env_files?, ambient_env?}`) instead of positional args, and the `$app/env` shims call it that way; the `gro` bin and the loader's spawned Node no longer pass `--experimental-strip-types` (unflagged in the supported Node `>=24.14`) or `--disable-warning=ExperimentalWarning`, so experimental warnings from task code now print ([2252ac8](https://github.com/fuzdev/gro/commit/2252ac8))
- **breaking** fix: `load_from_env` no longer reads `../.env` by default (`paths` defaults to `['.env']`), so `gro publish` takes `SECRET_GITHUB_API_TOKEN` only from the env or the project's `.env`; and `gro deploy` stages the build with `git add .` instead of `git add . -f`, so files the deploy clone's ignore rules match (a `.gitignore` in the build output, the user's global excludes) are no longer deployed, and `gro deploy` warns with the list ([e9cd178](https://github.com/fuzdev/gro/commit/e9cd178))
- **breaking** feat: `run_svelte_package`, `sveltekit_sync`, and `format_directory` take an options object (`RunSveltePackageOptions`, `SveltekitSyncOptions`, `FormatDirectoryOptions`) instead of positional args; `run_svelte_package`'s `options` and `cli` are named `svelte_package_options` and `svelte_package_cli`, like `gro_plugin_sveltekit_library`'s options ([d48e619](https://github.com/fuzdev/gro/commit/d48e619))
- **breaking** feat: remove `gro_plugin_server` and esbuild, which only it used; the default config no longer adds a Node server plugin for `src/lib/server/server.ts`, and esbuild is no longer a peer dependency. Removed with it: ([f123efe](https://github.com/fuzdev/gro/commit/f123efe))
  
  - the rest of `gro_plugin_server.ts`: `has_server`, `SERVER_SOURCE_PATH`, `to_server_source_id`, `GroPluginServerOptions`, `Outpaths`, `CreateOutpaths`, and `to_default_outpaths`
  - the esbuild plugins and helpers: `esbuild_plugin_svelte`, `esbuild_plugin_sveltekit_local_imports`, `esbuild_plugin_sveltekit_shim_app`, `esbuild_plugin_sveltekit_shim_app_env_vars`, and `esbuild_helpers.ts` (`print_build_result`, `to_define_import_meta_env`, `TS_TRANSFORM_OPTIONS_DEFAULT`)
  - the task and plugin context's `watcher`, which only the server plugin used: `Watcher`, `create_node_watcher`, `NodeWatcherOptions`, and `RunTaskOptions.watcher`; `invoke_task`'s `watching` option becomes `graph`
  - the `.gro/dev` output directory: `paths.build_dev`, `GRO_DEV_DIRNAME`, `GRO_DEV_DIR`, and `gro clean --build_dev`; `gro dev` no longer cleans it
  - `clean_fs` takes independent `CleanFsOptions` (`gro_dir`, `dist_dirs`, `sveltekit`, `nodemodules`) instead of `build`, `build_dev`, and `build_dist`, where `build` also deleted the `dist_*` dirs, and drops its `rm_options` param; `discover_dist_dirs` in `build_cache.ts` finds the `dist_*` dirs for both
  - `ParsedSvelteConfig.svelte_compile_module_options` keeps only `generate`, `rootDir`, and `warningFilter` of the compile options, since the loader sets `dev` and `filename` per module
  - `SERVER_DIST_PATH`, so the default `search_filters` no longer skip `dist_server`
  - `EVERYTHING_MATCHER`, `ResolvedSpecifier.namespace`, and the exports `PATH_SPECIFIER_MATCHER`, `strip_raw_query`, `SVELTE_COMPILE_OPTIONS_DEFAULT`, and `to_default_compile_module_options`
  - the unused `tslib` and `esm-env` dependencies
  - other unused API: `DevTaskContext`, `module.ts` (`is_external_module`, `MODULE_PATH_SRC_PREFIX`, `MODULE_PATH_LIB_PREFIX`), `Paths.config`, `base_path_to_path_id`, `plugin_replace` (filter the base plugins by name instead), and `ParsedSvelteConfig.assets_path`
  - `SVELTEKIT_SHIM_APP_PATHS_MATCHER` and `SVELTEKIT_SHIM_APP_ENV_MATCHER`; `SVELTEKIT_SHIM_APP_SPECIFIERS` maps to shim module names instead of `@fuzdev/gro/*` specifiers; `ResolvedSpecifier.specifier`, which echoed the input; and the `has_vite_config` export
  - `gro_plugin_deno_server`'s `watch` defaults to the task's `watch` instead of `dev`, so `gro dev --no-watch` no longer starts `deno run --watch`
  - `GroConfig.js_cli` and `JS_CLI_DEFAULT`, which nothing read; `spawn_with_loader` drops its `js_cli` param and always spawns `node`
  - `load_sveltekit_env_declarations` drops its `fresh` param; `resolve_sveltekit_env_entry` drops its `dir` param and resolves against the cwd; `RenderSveltekitShimAppEnvVarsOptions` drops `env_files` and `ambient_env`, takes one `entry: SveltekitEnvEntry | null` (`{id, variables}`, the path and its declarations) instead of `variables` and `entry_specifier`, and requires `env_module_specifier`
- **breaking** refactor: `resolve_specifier` and `to_sibling_hint` in `resolve_specifier.ts` are synchronous, returning `ResolvedSpecifier` and `SiblingHint | null` instead of promises, and throw where they rejected, with the same errors ([57aea5f](https://github.com/fuzdev/gro/commit/57aea5f))
- feat: a `TaskError` or `SilentError` subclass is recognized as one, so a task throwing a `TaskError` subclass reports its message instead of an unexpected error with a stack; add `is_task_error` and `is_silent_error` to `task.ts`, which recognize the classes and their subclasses from any copy of Gro ([000d237](https://github.com/fuzdev/gro/commit/000d237))
- deps: upgrade to `@fuzdev/tsv@0.8.1` and drop `oxc-parser`; `gro format` and `format_file` take its formatting fixes, so `gro format --check` can flag files formatted by 0.7, and sources tsv 0.8 newly rejects (see its changelog) now fail `gro format` and the loader's `.svelte.ts` type strip. The Filer's import graph reads imports with tsv's `parse_imports_typescript` / `parse_imports_svelte`: `import x = require()` is an edge, `export {type X} from` is skipped as type-only, and a file that doesn't parse (a Svelte component's markup included) warns with its location and keeps the edges it last parsed with, where oxc recovered a partial list ([e0ba3ee](https://github.com/fuzdev/gro/commit/e0ba3ee))

### Patch Changes

- fix: a search of a directory outside the project root tests `search_filters` with paths relative to that directory, so `gro task ~/.cache/other/src`, `gro gen` of such a directory, and `gro format` of it or a glob into it find files under a `.`-prefixed directory instead of nothing; `to_search_filters_relative` takes an optional `search_dir` ([8f05ff1](https://github.com/fuzdev/gro/commit/8f05ff1))

## 0.224.0

### Minor Changes

- **breaking** feat: relative and absolute imports resolve to exactly the file they name in the loader, the Filer's import graph, and server builds, with no extensionless probing and no `.js`-to-`.ts` mapping (`./foo.ts`, not `./foo` or `./foo.js`); a `.js` specifier with a `.ts` sibling now loads the `.js`; in the loader and server builds an unresolvable import fails with the specifier, the importer, and the fix (the Filer records the edge to the named path so a file created later links), and in the loader a `#lib/x.js` naming a `.ts` file gets the fix appended to Node's error; in the loader and the module graph, `#lib/*` and other subpath imports resolve only through Node, with no `.js`-to-`.ts` retry (server builds resolve them through esbuild); `resolve_specifier` takes the importer's path instead of its directory and throws for a specifier naming no file, and `ResolvedSpecifier.path_id_with_querystring` is removed (`raw` says whether to append `?raw`); `to_missing_module_id` is removed and `to_specifier_path_id` added ([26a0bc8](https://github.com/fuzdev/gro/commit/26a0bc8))

  **breaking** feat: `esbuild_plugin_external_worker` and `EsbuildPluginExternalWorkerOptions` are removed, and server builds no longer build a `.worker.ts` or `.worker.js` import separately and externalize it, so it gets no special handling; `ResolvedSpecifier.mapped_specifier`, which only that plugin read, is removed

  **breaking** feat: `TaskContext` and `PluginContext` replace `filer` with `graph` (a `ModuleGraph`: `modules`, transitive `dependents`, content-based change events through `watch`, and `close`) and `watcher` (a `Watcher`: a plain file watch reporting changes from when it starts), both always present and loaded on first use, so a task that never uses them no longer loads the Filer, chokidar, or the import parser; the interfaces are types only in `module_graph.ts`, with the Node implementations `create_node_module_graph` and `create_node_watcher` in `module_graph_node.ts` (with `NodeModuleGraphOptions` and `NodeWatcherOptions`; `FileChange`, `FileChangeCallback`, and `FileChangeType` in `module_graph.ts`); `GenContext` and `GenContextBase` lose `filer`; `GroConfig.filer_options` is replaced by `watch: {dir, filter}` (`WatchOptions`, default `src/` and no filter); `invoke_task` and `run_task` take their trailing params as one options object, `invoke_task(task_name, args, {config, watching, timings, parent_log})` (`InvokeTaskOptions`, with `watching` as `{graph, watcher}` in place of a `Filer`) and `run_task(task_meta, args, {invoke_task, config, graph, watcher, log, timings})` (`RunTaskOptions`, `graph` and `watcher` in place of `filer`), and a task's `invoke_task` takes `{config}` (`InvokeTaskContextOptions`) in place of its positional `config`; `run_gen` drops its `filer` param, and `should_trigger_gen` takes a `ModuleGraph`; the server plugin watches with its own `watcher` instead of the graph, so it no longer rebuilds once per existing file at startup, and a save that leaves a file's contents unchanged now rebuilds and restarts the server; `FilerOptions.package_json_cache`, which nothing read, is removed

  **breaking** feat: `GenConfig.dependencies` is replaced by static `inputs`, `'all'` or `{files, patterns}`, plain data the gen plugin reads from the genfile's `gen` export, and a leftover `dependencies` key is ignored: `patterns` are gitignore-syntax strings anchored at the project root like a root `.gitignore` (`*.json` at any depth, `/package.json` at the root, `!` to exclude), matched by tsv's `IgnoreStack` and only for files inside the root, replacing `RegExp`s tested against absolute paths; `files` are exact paths, relative to the project root or absolute; the resolver function form, `GenDependenciesResolver`, and `GenContext.changed_file_id` are removed, `GenDependencies` becomes `GenInputs`, `GenDependenciesConfig` is removed with its shape inlined in `GenInputs`, and `create_gen_context` drops its third param; `should_trigger_gen` takes `(gen_file_id, changed_file_id, graph, log)`, returns true for the genfile's own changes and its imports' before importing it, and no longer busts the module cache, so an edit to a genfile's `inputs` applies when `gro dev` restarts; `gen_inputs_match` is added; `gen_task_registry` and Gro's own genfiles declare gitignore patterns

  **breaking** feat: the Filer family leaves the public exports: `filer.ts`, `disknode.ts`, `watch_dir.ts`, and `parse_imports.ts` move under `internal/`, which the package exports block with `"./internal/*": null`, so `@fuzdev/gro/filer.ts` and the others no longer resolve; use the `graph` and `watcher` on the task and plugin contexts, or `module_graph_node.ts`

  **breaking** feat: a name means only a builtin and project tasks run by path: `gro task <path>` runs a task file, its path relative to the cwd (the project root) or absolute, `./` optional, the `.task.ts` or `.task.js` suffix required (`gro task src/lib/foo.task.ts`, not `gro foo`); `gro <name>` runs only the builtin of that name, so a project task never shadows a builtin and builtin-to-builtin calls like `check` to `format` always reach the builtin; an unknown name errors with "No builtin `foo`", the builtin list, and the hint `gro task src/lib/foo.task.ts`, saying whether that file exists; a path without `gro task` (`gro src/lib/foo.task.ts`, `gro some/dir`) errors with the `gro task` form; the `gro/` prefix is removed, and `gro gro/x` errors naming the plain builtin `x`; `invoke_task` takes a builtin name or a task path by the same rule and base, with no search; listing is explicit: `gro` prints the builtins and usage from generated summaries, importing no task module, `gro task` lists the project's tasks under `src/`, and `gro task some/dir/` lists that directory; tasks are displayed and keyed by their builtin name or normalized root-relative path, so forwarded args reach a project task as `gro check -- gro task src/lib/foo.task.ts --a`

  **breaking** feat: task resolution's search is removed: `GroConfig.task_root_dirs` is removed with no replacement, as are the `resolve` task, `find_tasks`, `load_tasks` (now `load_task(id, name)`), `to_task_name`, `FoundTask`, `FoundTasks`, `FindTasksResult`, `FindModulesFailure`, `LoadedTasks`, `LoadTasksResult`, `LoadTasksFailure`, `GRO_PACKAGE_DIR`, and `GRO_DIST_DIR` (with `print_path`'s `gro` label for it); `load_module` drops its `bust_cache` param; `to_input_path` no longer maps a `gro/` prefix and `get_possible_paths` no longer special-cases Gro's dist; `TaskRegistry` is `GroBuiltinTasks & ProjectTasks`, with no `gro/` keys and no shadowing, and `gen_task_registry` keys `ProjectTasks` by each task's root-relative path under `src/` (`'src/lib/foo.task.ts'`); `InvokeTask` accepts a literal task path not in the registry with loose `Args` and refuses a literal name that's no builtin; `task_registry_find` takes `(dir, search_filters, root)` and names entries by path; `GRO_BUILTIN_TASK_SUMMARIES` is generated beside `GroBuiltinTasks`; `to_task_args` returns `{task_name, task_path, args}` with `task_name` `'task'` for the verb; `invoke_cli` is added for the CLI's forms, with `resolve_task`, `is_task_path_input`, `to_task_path`, `to_task_command`, `is_builtin_task_name`, and `to_builtin_task_id`; `log_tasks` takes `(log, modules, dir_label)` and `log_builtin_tasks` is added; `task_registry_render_builtins` takes `BuiltinTaskEntry` (with `summary`), found by the new `task_registry_find_builtins`; `invoke_task`'s first parameter is a `string` task name or path; `InvokeTask` strips a leading `./` from a literal path before checking its args against the registry; `TASK_VERB`, `CliTaskArgs`, `TaskPathLiteral`, `TaskPathNormalized`, `ResolveTaskResult`, and `LoadTaskResult` are added

  **breaking** feat: `search_filters` test each path relative to the project root, not its absolute id, whichever directory a search starts in (a path outside the root keeps its absolute id), through the new `to_search_filters_relative` in `paths.ts`, for gen, task listing, `gen_task_registry`, and `gro format`, including its glob patterns; `find_genfiles` and `format_directory` take an optional `root` param, defaulting to `paths.root`; `SEARCH_EXCLUDER_DEFAULT` drops its carve-outs for Gro's `dist/` (`gro/dist`, `node_modules/@*/gro/dist`), excluding every `node_modules/` and `dist/`

  **breaking** feat: `GroPluginGenOptions` drops `input_paths` and `root_dirs`, which only `gro dev --no-watch` read, so that run always finds genfiles under `src/`; `TaskArgs` in `gro_plugin_gen.ts` and `GEN_NO_PROD_MESSAGE` in `run_gen.ts`, which nothing read, are removed

  **breaking** feat: `default_ts_transform_options` is renamed `TS_TRANSFORM_OPTIONS_DEFAULT`, and `sveltekit_shim_app_specifiers` is renamed `SVELTEKIT_SHIM_APP_SPECIFIERS`

  **breaking** fix: a task that fails is reported once: `invoke_task` logs its error (with the stack for an unexpected one) and rejects with a `SilentError` with the original error as its `cause`, where it rejected with the original, so an invoking task says only that it failed and the CLI prints no duplicate error and stack; a task's invalid args fail the same way, with the failure line under the task, where `run_task` threw a `TaskError` (it now returns `{ok: false}` with the `TaskError` as `error`)

  **breaking** fix: args forwarded to outside tools pass verbatim, where parsing and reserializing them dropped `--no-cache`, reordered `--max-warnings -1`, split `--grep -foo` into `-f -o`, and rewrote `0123`, `1.10`, `1e3`, and `--x=`: `eslint`, `svelte-check`, `tsc`, `vite`, `svelte-package`, the package manager in `gro upgrade`, and `vitest` get their section's text as written, and only `-- gro <task>` sections are parsed; empty-string args are forwarded as-is; a task's own flag (`lint`'s `--max-warnings 0`, `tsc`'s `--noEmit`, matched case-insensitively, and configured `svelte-package` options by spelling) is dropped when the forwarded text names it as `--x`, `--x=…`, or `--no-x`, with the forwarded text after Gro's args (`--noEmit` after it, so `tsc --build` stays first), a configured `svelte-package` option of `false` passes as `--no-x` (`w` and `t` as `--no-watch` and `--no-types`) where it was dropped, and a forwarded `-- svelte-package --output x` also sets the directory the library plugin rewrites imports in; an `-- eslint` section's positionals add to `lint`'s paths where they replaced them; `gro run <path> ...rest` passes everything after the path to the script verbatim, including `--help` and any `--`, so `gro run x.ts -- --help` now passes the `--` too, and a flag before the path other than `--help` is a usage error saying to put it after the path (`invoke_task('run', args)` still serializes its named args); implicit forwarding (`gro test -- --watch`) reads only the first section and only for the task the CLI invoked, so `gro check -- --watch` and `gro check -- gro test --coverage` give `vitest` nothing implicit, while a `-- vitest` section reaches it at any depth; a forwarded `-- gro <path>` or `-- gro gro/x` errors with the CLI's hint instead of being ignored; a literal `--` still can't be forwarded except to `gro run`'s script; `to_implicit_forwarded_args` and `to_forwarded_args`' `cache` param are removed, `to_forwarded_args` and `to_forwarded_args_by_command` cover only `gro` sections, and `to_forwarded_argv`, `to_implicit_forwarded_argv`, `has_forwarded_flag`, and `to_forwarded_flag_value` are added

  **breaking** fix: an import specifier is a path only when it starts with `./`, `../`, or `/`, or is exactly `.` or `..`, as in Node, in the loader, server builds, and the module graph, through the new `is_path_specifier` and `PATH_SPECIFIER_MATCHER` in `resolve_specifier.ts`; a specifier like `'.hidden.ts'` is bare, so it's refused as Node refuses it, where it resolved as a relative path

  **breaking** fix: `gro task` refuses a flag before the path, like `gro task --a src/lib/foo.task.ts`, a usage error naming `gro task src/lib/foo.task.ts --a`, where the flag took the path as its value and `gro task` listed `src/`; with no path it takes only `--help`; `gro gen`'s generated task registry imports a task under a `.`-prefixed directory with `./`

  **breaking** fix: `gro run` exits with the script's own exit code, or for a script killed by a signal `128` plus the signal's number like a shell (`143` for `SIGTERM`), where it exited with `1`

  **breaking** fix: a server build refuses esbuild's `.js`→`.ts` rewrite of a subpath import, like `#lib/x.js` with only `x.ts`, naming the fix as the loader does, where it built the `.ts` file that Node never loads; a mapping that targets another extension on purpose, like `"#x.js": "./src/lib/x.ts"`, still builds, except one overlapped by a catch-all, like `"#lib/*.js": "./src/lib/*.ts"` beside `"#lib/*": "./src/lib/*"`, which is refused as a known limitation

  **breaking** chore: peer '@fuzdev/fuz_util' `>=0.79.1`, whose `throttle` fix means `gro dev` no longer drops a server rebuild requested while one is running and never overlaps two rebuilds; the gen plugin drops its own re-run workaround, which the fix makes unnecessary

  feat: `TaskError` takes an optional `exit_code` (`new TaskError(message, {exit_code})`, `TaskErrorOptions`), which the CLI exits with when the error fails the task it invoked and the code is an integer 1–255

  fix: a task whose nested `invoke_task` fails, like one invoking a name that's no builtin, reports that it failed instead of an unexpected error suggesting `npm install` and `gro clean`

  fix: the module graph no longer fails to load on an import naming a directory (`import '../../'`), which rejected with `EISDIR` and left unhandled rejections; the directory, or a path through a file (`ENOTDIR`), is a contentless node like a missing file

  fix: the module graph no longer records the raw source text of a dynamic import of a template literal with a substitution or a string concatenation (`` `./locales/${lang}.ts` ``, `'./x' + 'y'`) as a dependency, and static import specifiers are read decoded, so escapes resolve exactly

  fix: a flag that replaces the positional args, like `gro run --no-_` or `gro test --_`, is a usage error instead of a crash on `args._.shift is not a function`, in the CLI's args and in forwarded `gro` sections

  fix: a project under a `.`-prefixed directory, like a checkout in `~/.cache/` or `.claude/worktrees/`, finds its genfiles, tasks, and files to format, where the default `search_filters` excluded every path and `gro gen --check` passed with nothing checked

  fix: a malformed forwarded `gro` command, like `gro check -- gro` or `-- gro task` with no path, is a usage error instead of an unhandled one

  fix: `is_gen_path` tests the file name only, so a project under a directory like `my.gen.x/` no longer treats every file as a genfile

  fix: a failed `svelte-package` fails the library plugin with a `TaskError`, where its exit was ignored and the plugin went on to rewrite imports in a stale output directory

  fix: a server build compiles a Svelte runes module imported by a relative path, like `./state.svelte.ts`, where its own imports failed to resolve (`Could not resolve "svelte/internal/server"`)

  fix: the loader and server builds compile Svelte runes in any module with `.svelte.` in its file name followed by `.js` or `.ts`, like `state.svelte.test.ts`, vite-plugin-svelte's default rule, where `SVELTE_RUNES_MATCHER` matched only a `.svelte.js` or `.svelte.ts` suffix

  fix: an import specifier starting with `//` (`//home/x/a.ts`) is refused naming the fix, a single `/`, where the loader and server builds loaded `/home/x/a.ts` and Node refuses it as a URL host

  fix: `gro publish` fails with a `TaskError` when its release `git commit` or final `git push --follow-tags` fails, saying the version is already published to the registry and naming the manual recovery, where it reported success

  fix: the top-level task prints its timings and total time on success, where only each nested `invoke_task` printed the shared timings and the top-level task printed none, except `gro run`, which prints none, like `node`; a task that fails still closes the module graph and watcher its `invoke_task` created

  fix: the module graph records `export * from` and `export * as ns from` re-exports, and dynamic imports anywhere in a module are read decoded from the parser, so an escaped quote no longer drops one

  fix: a path without a task suffix where a task goes, like `gro src/test/fixtures/update`, `gro task src/test/fixtures/update`, or `invoke_task('src/test/fixtures/update')`, errors naming what's there: the task file with `.task.ts` or `.task.js` added (`.ts` or `.js` for a path ending in `.task`), which `gro task` runs, the directory, which it lists, or that nothing is at any of them, where `gro` hinted listing a directory that may not exist; a forwarded `-- gro <path>` names only the task file, as a forwarded section can't list; `gro task <dir>` listing no tasks beside a task file of its name hints running it

  fix: `gro task` refuses a directory named like a task file (`x.task.ts/`) as not a task file, where it tried to import it

  fix: the loader's refusal of a path that doesn't load carries Node's `code` and the path's `url`, with `ERR_UNSUPPORTED_DIR_IMPORT` for a directory, so `import.meta.resolve` returns the URL as it does without the loader, while importing it still fails with the fix; `?raw` is a real URL query, so `import.meta.resolve('./a.svg?raw')` returns the file's URL ending in `?raw` as Node does, where the loader returned it encoded as `%3Fraw`, and the refusal's sibling hint and `url` keep `?raw`; `RAW_QUERY` and `strip_raw_query` are added to `resolve_specifier.ts`; a relative import from a non-`file:` parent, like a `data:` URL, goes to Node's resolution

  fix: the module graph notifies every delete in a burst, like chokidar's synchronous unlinks for several files, where it notified only the first and left the rest queued until the next change; it drops a deleted file from its dependencies' dependents, where the gen plugin kept rerunning on changes to what a deleted genfile imported; a chokidar error, like `EACCES` reading a directory, warns through the graph's and the watcher's log (`console` with none) instead of crashing; a directory or special file like a FIFO is a contentless node, never read, where a FIFO hung the graph's load; an unexpected read error is logged instead of an unhandled rejection or a failed load, and the changes queued behind it still process; a change whose read finds no file reaches `graph.watch` as one `delete`, and deleting a file that had no contents notifies nothing

  fix: the gen plugin's change checks in flight when the module graph closes end quietly, where each rejected unhandled, and a check that fails otherwise logs its error

  fix: `load_module` and `load_gro_config` import a path as a file URL, so a `#`, `?`, or `%` in it no longer breaks the import

  fix: `gro publish` fails with a `TaskError` when `changeset version` fails, where it threw a plain error with a stack trace

  fix: `gro deploy` fails with a `TaskError` naming the failed git command and the recovery when creating the target branch, `git add`, `git commit`, or `git push` fails, where it ignored their results and logged "deployed" after a failed push; a redeploy of an identical build commits nothing and still pushes, where its `git commit` failed, and logs that there were no changes; a deploy directory whose `git reset --hard` fails is recreated; `gro deploy --dry` pushes nothing, where `--dry --reset` force pushed the reset target branch and a first dry deploy pushed to create it, as `--reset` now resets locally and the final force push publishes it

  fix: closing the module graph stops its in-flight processing, so an awaited `close` means no node is added and nothing is notified or logged afterward, where reads of imported files kept rebuilding the graph after `close` resolved

  fix: Gro finds its own package directory by its `paths` module's location in the package, so a checkout or worktree under any directory name works, where one not named `gro` was misread

  fix: the module graph no longer reads a file reached by a bare specifier, like `'svelte'` or a linked `'@scope/x'`, so its imports aren't edges: the import is an edge to a contentless node, which makes the graph's load several times faster on a typical project, while a file a path or `#` subpath import reaches is read

## 0.223.0

### Minor Changes

- Update dependencies (BREAKING CHANGES) ([f0ada58](https://github.com/fuzdev/gro/commit/f0ada58))

  Breaking dependency changes:

  - svelte-docinfo: 0.16.0 → 0.17.0 (minor)
  - @fuzdev/fuz_util: 0.78.0 → 0.79.0 (minor)

### Patch Changes

- the loader strips types from `.svelte.ts` modules with tsv's `strip_typescript` instead of `ts-blank-space`, removing the `ts-blank-space` dependency; TypeScript that can't be blanked away (an `enum`, parameter properties, and the like) now fails with the file path and an excerpt ([d757d16](https://github.com/fuzdev/gro/commit/d757d16))

## 0.222.0

### Minor Changes

- chore: upgrade fuz_util 0.78.0 and svelte-docinfo 0.16.0 ([eba4a9f](https://github.com/fuzdev/gro/commit/eba4a9f))

### Patch Changes

- fix: `@fuzdev/tsv` is a runtime dependency again, since `format_file` imports it; 0.221.0 listed it only as a dev dependency, so `gro gen` and `gro format` failed in a project that doesn't install it ([268cec4](https://github.com/fuzdev/gro/commit/268cec4))

## 0.221.0

### Minor Changes

- deps: upgrade to `@fuzdev/tsv@0.7.0`; `format_file` still throws on a source that doesn't format, with the same message, now always a plain `Error` (a parse failure was a `SyntaxError` with `start`/`loc`) carrying tsv's error as `cause`; sources tsv 0.7.0 newly rejects (see its changelog) now fail `gro format` ([7e8ead4](https://github.com/fuzdev/gro/commit/7e8ead4))

### Patch Changes

- fix: the build cache key folds in the Gro version, `process.version`, and a BLAKE3 hash of `node_modules/.package-lock.json` (`null` when missing), so an upgrade or a re-resolved install rebuilds; adds `build_cache_dependencies.ts` and an optional `dependencies` param to `compute_build_cache_key`, `is_build_cache_valid`, and `create_build_cache_metadata`; `BUILD_CACHE_VERSION` moves to `'2'`, so existing caches rebuild once; the docs no longer say secrets in `build_cache_config` are safe, since its unkeyed hash hides only high-entropy values; the `Filer` hashes each file's raw bytes, so binary files that decode alike no longer share a `content_hash` ([57e24f1](https://github.com/fuzdev/gro/commit/57e24f1))
- fix: `gro sync --install` (and so `gro build`, `gro deploy`, and `gro publish`) and `gro changeset` throw a `TaskError` asking to re-run when their install changed the installed version of Gro or its dependencies, instead of continuing with a mix of old and new modules ([de6a515](https://github.com/fuzdev/gro/commit/de6a515))

## 0.220.0

### Minor Changes

- **breaking** chore: peer '@fuzdev/fuz_schema' `^0.5.0`, which caps a parse at a hundred issues (a `SchemaError` lists the first ten and `and N more`), labels every issue beneath a `message`, and refuses a `pipe` action narrower than the step before it ([c715f4e](https://github.com/fuzdev/gro/commit/c715f4e))
- chore: upgrade fuz_util 0.77.0 ([733bd87](https://github.com/fuzdev/gro/commit/733bd87))

## 0.219.0

### Minor Changes

- **breaking** chore: peer '@fuzdev/fuz_schema' `^0.4.0` and '@fuzdev/fuz_util' `>=0.76.0`, the first fuz_util on that fuz_schema ([8d6cf9c](https://github.com/fuzdev/gro/commit/8d6cf9c))

### Patch Changes

- fix: `invoke_task` merges forwarded args with the new `merge_forwarded_args` of `args.ts`, which puts each forwarded key after the direct args, so a forwarded flag wins a `no-x` pair (the pair resolves this way with `@fuzdev/fuz_util` >=0.75.1): `gro x --color -C -- gro x --color`, with `C` an alias of `no-color`, gives `color` where the forwarded `--color` lost to the direct `-C`; a forwarded key's value overrides the direct one as before; `run_svelte_package` serializes its forwarded `svelte-package` args the same way, after the configured options, so a forwarded flag is the last typed ([2bed8b4](https://github.com/fuzdev/gro/commit/2bed8b4))

## 0.218.0

### Minor Changes

- **breaking** feat: Gro no longer uses zod - `BuildCacheMetadata`, `BuildOutputEntry`, and `GithubPullRequest` are `@fuzdev/fuz_schema` schemas, and Gro reads package.json with the fuz_schema `PackageJson` of `@fuzdev/fuz_util` `0.74.0` ([0011c07](https://github.com/fuzdev/gro/commit/0011c07))

  To upgrade:

  - install `@fuzdev/fuz_util` `>=0.74.0` and `@fuzdev/fuz_schema` `^0.2.2`, the new peer floors - Gro 0.217 and earlier don't start with fuz_util 0.74
  - `zod` is no longer a peer dep: add it to your own dependencies if your code imports it
  - call `s.parse_or_throw(BuildCacheMetadata, value)` where you called a zod method like `BuildCacheMetadata.parse(value)`, and `s.parse` for `.safeParse`, likewise for `BuildOutputEntry` and `GithubPullRequest`

  Changed:

  - a package.json that fails to parse lists each issue as fuz_schema's `format_issue` text, like `dependencies.x: expected string, received number`, instead of zod's, like `"dependencies,x" Invalid input: expected string, received number`
  - an issue inside a union nested in a union names the outer key and the member kinds, like `author: expected string | union, received object` for a bad `author.email` or `author.url`, where zod named the inner key, like `"author,url" Invalid URL`
  - package.json writes (`gro sync`, `package_json_update`, `package_json_serialize`) keep the key order of nested objects like `repository`, `bugs`, `author`, and each `contributors` entry, and no longer trim the whitespace around a URL, where zod reordered and trimmed them; the other differences of fuz_util 0.74's `PackageJson` from zod's are in fuz_util's changelog
  - `library_load_from_repo` returns the repo's `package_json` with its keys in the file's order, nested ones too, as is the `repository` in its `library_json`'s `pkg_json`, where zod put them in the schema's order - a result read from its cache keeps the old order until the repo's commit changes
  - `library_load_from_repo` and `github_fetch_commit_prs` throw fuz_schema's `SchemaError` for invalid data, in place of a `ZodError`
  - `gro run`, given args by `invoke_task` (the CLI's argv makes no bad forwarded arg), reports every forwarded arg that isn't a string, number, boolean, or array of those, after any bad `_` items, where it reported only the bad `_` items, or else only the first bad arg

## 0.217.0

### Minor Changes

- **breaking** feat: task `Args` are `@fuzdev/fuz_schema` schemas instead of zod - Gro parses task args with `args_parse` from `@fuzdev/fuz_util` `0.73.0`, which takes fuz_schema schemas, and builds `--help` with fuz_schema's `introspect.ts` ([bbb3f3e](https://github.com/fuzdev/gro/commit/bbb3f3e))

  To upgrade:

  - install `@fuzdev/fuz_schema` `^0.2.0`, a new peer dep, and `@fuzdev/fuz_util` `>=0.73.0`, the new peer floor
  - write each task's `Args` with fuz_schema, importing `* as s` from `@fuzdev/fuz_schema/schema.ts` and `meta` from `@fuzdev/fuz_schema/meta.ts`: `z.strictObject({...})` becomes `s.object({...})`, `z.boolean().meta({description}).default(false)` becomes `s.with_default(meta(s.boolean, {description}), false)`, `.optional()` becomes `s.optional(...)`, `z.enum([...])` becomes `s.one_of([...])`, and `z.infer` becomes `s.Infer`
  - give an array or object arg its default with `s.with_default_fn(schema, () => [])`, because a `with_default` value is the same object on every parse, where zod copied it
  - write zod's `.default(x).optional()` as `s.with_default(schema, x)`, because an `s.optional` outside a default leaves a missing key out and the default never applies, where zod applied it
  - call `s.parse_or_throw(Args, value)` where a test called a zod method like `Args.parse(value)`

  Changed:

  - `--help` quotes string literals as JSON, so `"public"` where it printed `'public'`
  - `--help` takes each arg's type from fuz_schema's `format_schema_type` for every kind, so a union or array arg shows its real type where it showed `string | Array<string>` or `Array<string>`
  - a `pipe` stops at its first failing step, so an arg that fails an earlier step no longer also reports a later one, like a `max_length`
  - a task args validation error lists each issue as fuz_schema's `format_issue` text, like `sync: expected boolean, received string`, instead of zod's `prettifyError` text
  - `gro run` checks its named args once its `_` passes, and its error names the first bad arg only
  - `ChangesetAccess`, `ChangesetBump`, `InputPath`, and `RawInputPath` are fuz_schema schemas, and `Task`'s `TArgsSchema` extends `Schema<Args, Args>` from fuz_schema
  - `invoke_task` types a task's args as its fuz_schema input, and as `Record<string, never>` for an `Args` with no keys, so an arg-less task still refuses every arg

## 0.216.0

### Minor Changes

- **breaking** feat: `invoke_task` type-checks task names and args - a literal name must be a known task, and args are checked against the input type of the task module's exported `Args` schema, so defaulted args are optional and required args are required; Gro's builtins, including `gro/`-prefixed names, are typed out of the box ([#624](https://github.com/fuzdev/gro/pull/624))

  To upgrade:

  - type your project's tasks with a genfile like `src/gro_tasks.gen.ts` that imports `gen_task_registry` from `@fuzdev/gro/task_registry.ts` and exports it with `export const gen = gen_task_registry;`, then run `gro gen` - it writes `src/gro_tasks.ts` augmenting `ProjectTasks`, and a project task shadows the builtin with the same name, like runtime resolution
  - widen a name that isn't a known literal to `string`, which opts out of checking - dynamic names, `./` and absolute paths, directories, and alternate path forms like `src/lib/foo` for `foo`
  - an override that passes its untyped `args` through to a builtin, like `invoke_task('gro/check', args)`, can fail with "no properties in common" - type it with the builtin's schema, `Task<Args>` with `Args` from `@fuzdev/gro/check.task.ts`

  Added:

  - `task_registry.ts` with `ProjectTasks`, `TaskRegistry`, `TaskName`, `TaskArgsInput`, `TaskRegistryEntry`, `task_registry_find`, `task_registry_render_project`, `task_registry_render_builtins`, and `gen_task_registry`
  - `gro_builtin_tasks.ts` with the generated `GroBuiltinTasks`
  - `InvokeTaskName`, `InvokeTaskArgs`, and `InvokeTaskRest` in `task.ts`

## 0.215.1

### Patch Changes

- fix: `gro publish` re-runs `svelte-kit sync` after its post-version-bump install and before `gro gen`, because the install removes the generated `node_modules/$app`, leaving a tsconfig that extends `$app/tsconfig` unresolved while genfiles run - a genfile that analyzes types (like one calling svelte-docinfo's `analyzeFromFiles`) read external types as `any`, or now fails with svelte-docinfo's unresolved-`extends` error ([02f3c1e](https://github.com/fuzdev/gro/commit/02f3c1e))

## 0.215.0

### Minor Changes

- **breaking** fix: `library_load_from_repo` throws instead of analyzing a repo whose `tsconfig.json` extends `$app/tsconfig` while `node_modules/$app/tsconfig.json` is missing - its external types analyzed as `any`, and the `.gro/library.json` cache kept serving that at the commit after a `gro sync`; the error names the repo and the fix (`npm install` if needed, then `gro sync` in it), and a cache hit is still served without the check ([0f4ce67](https://github.com/fuzdev/gro/commit/0f4ce67))

  - `svelte-docinfo` now logs its diagnostics to a child of the `log` option labelled with the repo dir's name, and its progress at debug level
  - added: `sveltekit_tsconfig_is_unsynced` in `sveltekit_helpers.ts` and `SVELTEKIT_TSCONFIG_SPECIFIER` in `constants.ts`

## 0.214.0

### Minor Changes

- **breaking** feat: support SvelteKit 3 only ([0bb4691](https://github.com/fuzdev/gro/commit/0bb4691))

  - peer deps: `@sveltejs/kit` `^3` and `typescript` `^6`
  - the Svelte config is read from the flat options SvelteKit 3's `sveltekit()` Vite plugin validates (no `kit` key, no `svelte.config.js`)
  - `ParsedSvelteConfig` drops `alias`, `lib_path`, `private_prefix`, and `public_prefix`, and adds `src_path` and `version_name`; the lib directory is always `LIB_PATH` since SvelteKit removed `files.lib`
  - SvelteKit's deprecated `alias` option is not supported (Gro warns when it's set, since Vite still applies it - replace package self-aliases like `'@fuzdev/foo': 'src/lib'` and `$routes` with `#lib/*` and `#routes/*`), and the loader and esbuild plugins no longer inject a `$lib` alias - use package.json subpath imports (`#lib/*`), which Node and esbuild resolve natively; the loader no longer resolves the Vite config at startup
  - env shims follow SvelteKit 3's explicit env vars: `$app/env/public` and `$app/env/private` export the vars declared in `src/env.ts` (or `.js`, or `src/env/index.*`) via `defineEnvVars`, validated against their schemas; an `env.ts` that imports the `$app/env/*` it declares fails with an error instead of hanging
  - the `$env/*` shims and the `PUBLIC_` prefix filtering are removed (SvelteKit 3 still serves `$env/*` deprecated, Gro doesn't)
  - `load_env(dev, env_dir?, env_files?, ambient_env?)` drops its `visibility`, `public_prefix`, and `private_prefix` params and returns all vars unfiltered; the new `resolve_env_vars` picks out and validates the declared ones; the default env files are now Vite's (`.env`, `.env.local`, `.env.[mode]`, `.env.[mode].local`)
  - `gro_plugin_server` bundles no longer inline static env vars: a bundled server reads them from its env files and ambient env at startup, and imports `@sveltejs/kit/env` (via the declarations) and `@fuzdev/gro/env.js` at runtime, so deploys need those installed
  - the `$app/environment` shim is replaced by `$app/env`, whose `version` is now the config's `version.name` (SvelteKit 3 still serves `$app/environment` deprecated, Gro doesn't)
  - the loader and filer resolve `#` subpath imports in the Vite convention too, `#lib/foo.js` naming `src/lib/foo.ts`
  - the `$app/paths` shim matches SvelteKit 3 (`resolve`, `asset`, `match`) and now honors `paths.base` and `paths.assets` - its loader matchers had never matched
  - `$app/navigation` and `$app/state` shims gain SvelteKit 3's `refreshAll`, `onNavigate`, `snapshot`, `pushState`, `replaceState`, and `page.shallow`
  - the loader resolves its `$app` shims to its own modules rather than `@fuzdev/gro/*`, so they work under a global Gro
  - `sveltekit_sync_if_obviously_needed` also syncs when `node_modules/$app/tsconfig.json` is missing
  - `is_external_module` treats `#` subpath imports as internal instead of `$lib`
  - renamed: `sveltekit_shim_env.ts` → `sveltekit_shim_app_env_vars.ts`, `sveltekit_shim_app_environment.ts` → `sveltekit_shim_app_env.ts`, `esbuild_plugin_sveltekit_shim_env.ts` → `esbuild_plugin_sveltekit_shim_app_env_vars.ts`, `render_sveltekit_shim_app_environment` → `render_sveltekit_shim_app_env`, `SVELTEKIT_SHIM_APP_ENVIRONMENT_MATCHER` → `SVELTEKIT_SHIM_APP_ENV_MATCHER`
  - removed: `svelte_config_cache.ts` (and the `.gro/svelte_config.json` cache), `esbuild_plugin_sveltekit_shim_alias`, `map_sveltekit_aliases`, `SVELTE_CONFIG_FILENAMES`, `SVELTEKIT_LIB_ALIAS`, `SVELTEKIT_ENV_MATCHER`, `warn_svelte_config_ignored`, `svelte_config_log`, `render_env_shim_module`, `merge_envs`, `is_public_env`, `is_private_env`, `esbuild_plugin_sveltekit_shim_env`
  - added: `spawn_with_loader_args`, `resolve_env_vars`, `to_default_env_files`, `to_missing_module_id`

- deps: upgrade to `@fuzdev/tsv@0.6.0` ([49b1bc9](https://github.com/fuzdev/gro/commit/49b1bc9))

## 0.213.0

### Minor Changes

- deps: upgrade to `@fuzdev/tsv@0.5.0` ([76ebef5](https://github.com/fuzdev/gro/commit/76ebef5))

## 0.212.0

### Minor Changes

- **breaking** chore: the peer dep `@fuzdev/blake3_wasm` is renamed to `@fuzdev/blake3-wasm` (`^0.2.0`), and the `@fuzdev/fuz_util` peer floor rises to `>=0.69.0` (the release that imports the new name) ([3ed3370](https://github.com/fuzdev/gro/commit/3ed3370))

## 0.211.0

### Minor Changes

- deps: upgrade to `@fuzdev/tsv@0.4.0` ([abbbb7a](https://github.com/fuzdev/gro/commit/abbbb7a))

## 0.210.1

### Patch Changes

- fix: allow `vitest@^5` in the peer and optional dependency ranges ([a222dde](https://github.com/fuzdev/gro/commit/a222dde))

## 0.210.0

### Minor Changes

- deps: upgrade to `@fuzdev/tsv@0.3.0` from `@fuzdev/tsv-wasm@0.2.0` ([6bd8b2f](https://github.com/fuzdev/gro/commit/6bd8b2f))
- feat: block `internal/` directories from generated package exports ([#618](https://github.com/fuzdev/gro/pull/618))

  Every `internal/` directory under `src/lib` is blocked from the generated
  exports, at any depth. `gro sync` emits a null entry per outermost internal
  directory — `"./internal/*": null`, `"./domain/internal/*": null` — Node's
  explicit-exclusion form, best-matching the directory's subpaths ahead of the
  broader wildcards, its `*` covering anything nested below. Internal modules
  ship in dist for public modules to import but can't be imported by
  consumers, and internal files no longer count toward which wildcard export
  patterns are emitted. `svelte-docinfo` honors the same signal in exports
  discovery and excludes `internal/` directories from analysis at any depth by
  default.

- feat: read the Svelte config through Vite, lazily ([#617](https://github.com/fuzdev/gro/pull/617))

  Gro read `svelte.config.js` eagerly at module scope, so every invocation paid for it
  twice - once on the main thread and once on the Node loader's worker thread - even for
  tasks that never touch it. The main thread now loads it on demand and memoizes it, and
  it's resolved from the project's Vite config rather than read from `svelte.config.js`
  directly.

  It's the same `vite.resolveConfig` call SvelteKit's own `load_config` makes, so Gro sees
  exactly what SvelteKit sees: the inline options when a project passes them to
  `sveltekit()`, and otherwise whatever SvelteKit loaded from `svelte.config.js` on its
  own. That means projects keeping a `svelte.config.js` are unaffected - Vite reads it for
  them - while projects configuring Svelte inline in `vite.config.ts` now work, along with
  SvelteKit's own defaults instead of Gro's hand-rolled fallbacks. A Vite config that
  fails to resolve now throws instead of being silently ignored.

  Gro reads the project in the cwd and only that project. SvelteKit resolves its `files`
  and `env.dir` against its own cwd rather than the Vite `root` it's handed, so a
  directory parameter could only ever be half-honored, and there isn't one.

  The Node loader and the `Filer` need only the `alias` map, so the new
  `svelte_config_cache.ts` caches that much at `.gro/svelte_config.json`, keyed on the mtime
  and size of every Vite and Svelte config filename plus `package.json` - absent ones
  included, so that adding a config invalidates too. The blind spot is a Vite config that
  imports the module declaring `kit.alias` or `kit.files.lib`: editing that module doesn't
  invalidate, and the stale alias surfaces as an unresolved import rather than a bad
  compile. `gro clean` clears it, along with the rest of `.gro`.

  Measured in this repo, `gro --version` goes from ~1.24s to ~0.98s. A resolution costs
  ~700-900ms on its own, but the loader's thread overlaps with main-thread startup, so an
  invocation only sheds the part that didn't overlap.

  Resolving a Vite config is more than a read - it runs every plugin's `config` and
  `configResolved` hooks, so it inherits their side effects. SvelteKit's rewrite of
  `.svelte-kit/env.d.ts` is one, and Vite writing `process.env.NODE_ENV` when it's unset
  is another. Gro restores `NODE_ENV` around the call, so the `development` Vite would
  leave behind no longer reaches the `vite build` that `gro build` spawns.

  The `compilerOptions` read back for a plain Svelte project are `vite-plugin-svelte`'s
  _resolved_ options rather than the user's, so they arrive with that plugin's own `css`,
  `dev`, and `hmr` mixed in, resolved for the `build`/`production` pass. It deletes
  `generate`, so Gro's server default survives, and the loader always sets `dev` itself.
  SvelteKit projects are unaffected - their `api.options` is the Svelte config as authored.

  Vite is now an optional peer dependency. A project with no Vite config gets the
  conventional defaults rather than an error, so non-Vite projects keep working. Note that
  a `svelte.config.js` is only read through Vite, so a project with one but no Vite config
  gets those defaults too, not its own preprocessors, aliases, or compiler options - as does
  one whose Vite config configures no Svelte plugin, the likelier case: a `vite.config.ts`
  that only sets up Vitest, alongside a `svelte.config.js` doing the real configuring, lands
  exactly there. Unlike SvelteKit, Gro doesn't fall back to importing the Svelte config
  itself.

  Both cases now warn, since that Svelte config looks like it's configuring the project
  while being ignored - a project with no Svelte config stays quiet, having nothing to
  ignore. The warnings go through the exported `svelte_config_log`, since this runs where
  there's no logger to pass in; set `svelte_config_log.level = 'off'` to silence them.
  Having a Vite config but no Vite installed throws rather than falling back, because
  falling back would mean compiling against the wrong config in silence.

  Also fixes `parse_svelte_config` mutating the `compilerOptions` of the config passed to
  it, and normalizes `kit.env.dir` to a project-relative path - it's serialized into the
  generated `$env/dynamic/*` modules, so the absolute one Vite resolution produces would
  bake the build machine's directory into server bundles.

  Breaking changes:

  - `TaskContext.svelte_config` and `GenContext.svelte_config` are now
    `Promise<ParsedSvelteConfig>` - `await` them
  - `default_svelte_config` is replaced by `load_default_svelte_config()`, which takes no
    arguments
  - `parse_svelte_config` takes `{svelte_config}` instead of `{dir_or_config}`, to parse an
    already-loaded config; omit it to resolve the project's
  - `load_svelte_config` resolves the project's Vite config and takes no arguments;
    `GroConfig.svelte_config_filename` is removed, since Vite picks its own config file
  - `has_sveltekit_app` is synchronous and takes a `PackageJson`, detecting
    `@sveltejs/kit` as a dependency rather than the presence of `svelte.config.js`
  - `has_sveltekit_library` no longer takes a `ParsedSvelteConfig` - it reads the memoized
    one, and only after checking the `@sveltejs/package` dependency, so a project that
    isn't a library never reads the Svelte config. Both it and `has_sveltekit_app` also
    drop their unused `dep_name` parameter and use the dependency-name constants directly
  - both detect through `dependencies` and `devDependencies` only. A peer dep declares what
    a package works alongside, not what it is, so counting it would run `vite build` over a
    library that peers on SvelteKit and has no app. `package_json_has_dependency` takes a
    third `include_peer` param for this, defaulting to `true` as before
  - `GenContext` is built by the new `create_gen_context`, shared by generation and
    dependency resolution so they can't drift
  - `ROUTES_DIRNAME` is removed
  - `SVELTE_CONFIG_FILENAME` and `VITE_CONFIG_FILENAME` are replaced by
    `SVELTE_CONFIG_FILENAMES` and `VITE_CONFIG_FILENAMES`, every filename Vite and
    `vite-plugin-svelte` accept for their configs - the Svelte side is that plugin's list
    rather than SvelteKit's narrower fallback one, so a `svelte.config.mjs` still keys the
    cache and gets formatted. `gro format` now formats whichever of them a project has,
    not only `svelte.config.js` and `vite.config.ts`
  - `paths.lib`, `LIB_DIRNAME`, `LIB_PATH`, and `LIB_DIR` are the conventional `src/lib`
    rather than derived from `kit.files.lib`, so that `paths` stays free of the config, and
    the three constants move from `paths.ts` to `constants.ts` - they only lived in
    `paths.ts` because they used to read the config. Everything that has to honor a
    customized `files.lib` reads `lib_path` off `ParsedSvelteConfig` instead - the
    `package.json` exports automation, the server plugin's entry point and `outbase`, and
    `has_sveltekit_library`. Point `task_root_dirs` at it in `gro.config.ts` if tasks live
    there
  - `package_json_sync`'s `exports_dir` param no longer defaults to `paths.lib`; when
    omitted it's the Svelte config's `lib_path`, which `has_sveltekit_library` has already
    resolved by then. Searching the conventional `src/lib` for a project that moved its lib
    directory found nothing and replaced the whole `exports` map with a single entry
  - `gro_plugin_server`'s `SERVER_SOURCE_ID` is replaced by `SERVER_SOURCE_PATH` (relative
    to the lib directory) and `to_server_source_id(lib_path)`. Its `entry_points` and
    `outpaths` defaults now resolve in `setup` rather than at plugin creation, since
    reading `lib_path` is async; the outpaths default is exported as `to_default_outpaths`.
    `has_server()` takes an optional path and defaults to the configured lib directory
  - `MODULE_PATH_LIB_PREFIX` is always `$lib/`, matching SvelteKit, which names the alias
    `$lib` no matter where `files.lib` points - it was previously derived from `files.lib`
  - the default config detects plugins inside `plugins()` instead of when the config
    loads, so tasks other than `dev` and `build` no longer trigger detection
  - `CreateGroConfig` takes only `base_config` - its second `ParsedSvelteConfig` parameter
    was never passed, and passing one would defeat the lazy load
  - `esbuild_plugin_svelte`'s default `svelte_compile_options` is
    `SVELTE_COMPILE_OPTIONS_DEFAULT` rather than the project's `compilerOptions`, because
    the default can't read the config synchronously - pass `svelte_compile_options` from a
    `ParsedSvelteConfig` to honor them
  - `dev` and `build` widen their `TaskContext` with the new `to_plugin_context` instead of
    spreading it, because spreading calls the lazy `svelte_config` getter and resolves the
    config for plugin sets that never read it

- fix: self-invalidate the library cache when svelte-docinfo changes ([#618](https://github.com/fuzdev/gro/pull/618))

  The `.gro/library.json` cache stores svelte-docinfo's module array verbatim,
  keyed by the analyzed repo's commit hash — which doesn't move when the
  _analyzer's_ svelte-docinfo changes its output shape, so caches written
  before the 0.6 `intersects` → `externalTypes` rename kept serving the old
  field at an unchanged clean commit. Each record now stamps the installed
  svelte-docinfo version in a new `svelte_docinfo_version` field, read from
  the same copy `analyzeFromFiles` resolves to and exported as
  `SVELTE_DOCINFO_VERSION`; any mismatch is stale.
  `LIBRARY_CACHE_VERSION` moves to 2 for the added field, and the
  `svelte-docinfo` peer range tightens to `>=0.6.0`, so consumers on 0.4 or
  0.5 upgrade with it.

## 0.209.0

### Minor Changes

- feat: support `.formatignore` alongside `.prettierignore` ([14226d1](https://github.com/fuzdev/gro/commit/14226d1))

## 0.208.0

### Minor Changes

- feat: remove json formatting, temp until tsv supports properly ([9d32cf5](https://github.com/fuzdev/gro/commit/9d32cf5))

## 0.207.0

### Minor Changes

- deps: bump `@fuzdev/tsv-wasm@0.2.0` ([30b62f0](https://github.com/fuzdev/gro/commit/30b62f0))

### Patch Changes

- chore: quiet the import rewrite logging ([331d7b0](https://github.com/fuzdev/gro/commit/331d7b0))

## 0.206.0

### Minor Changes

- feat: replace Prettier with [`tsv`](https://github.com/fuzdev/tsv) ([#614](https://github.com/fuzdev/gro/pull/614))

## 0.205.1

### Patch Changes

- fix: rewrite dist ts extensions expecting `allowImportingTsExtensions: false` ([8f1adce](https://github.com/fuzdev/gro/commit/8f1adce))

## 0.205.0

### Minor Changes

- feat: rewrite `.ts` to `.js` in dist files ([#613](https://github.com/fuzdev/gro/pull/613))
- delete `src/lib/gro_plugin_deno_compile.ts` ([2ed0206](https://github.com/fuzdev/gro/commit/2ed0206))

## 0.204.0

### Minor Changes

- chore: upgrade peer deps ([95d5b92](https://github.com/fuzdev/gro/commit/95d5b92))

## 0.203.0

### Minor Changes

- fix: versioned library cache shape ([6e4fd64](https://github.com/fuzdev/gro/commit/6e4fd64))

## 0.202.0

### Minor Changes

- chore: fix peer deps ([a8642f4](https://github.com/fuzdev/gro/commit/a8642f4))
- fix: add `install_with_cache_healing` that strips devDependency-pruning env vars and self-heals npm's stale-cache `ETARGET` failures ([97a0f94](https://github.com/fuzdev/gro/commit/97a0f94))

## 0.201.1

### Patch Changes

- deps: loosen svelte-docinfo to >= ([1e4b726](https://github.com/fuzdev/gro/commit/1e4b726))

## 0.201.0

### Minor Changes

- chore: upgrade esbuild@0.28 ([013086b](https://github.com/fuzdev/gro/commit/013086b))

## 0.200.0

### Minor Changes

- feat: add `svelte-docinfo` and remove subsumed helpers ([fe31aae](https://github.com/fuzdev/gro/commit/fe31aae))
- chore: remove well-known feature ([fe31aae](https://github.com/fuzdev/gro/commit/fe31aae))

## 0.199.1

### Patch Changes

- fix: scrub NODE_ENV and npm env vars from `gro sync` ([5f36188](https://github.com/fuzdev/gro/commit/5f36188))
- fix: loader for cjs ([4b11c05](https://github.com/fuzdev/gro/commit/4b11c05))

## 0.199.0

### Minor Changes

- upgrade fuz_util ([df23753](https://github.com/fuzdev/gro/commit/df23753))

## 0.198.0

### Minor Changes

- chore: upgrade fuz_util ([019d954](https://github.com/fuzdev/gro/commit/019d954))

## 0.197.3

### Patch Changes

- fix: change `gro check --build` to build before typechecking and tests so there can be a dependency ([ae4a126](https://github.com/fuzdev/gro/commit/ae4a126))
- support arbitrary depth in `gro_plugin_deno_compile` ([e8ba188](https://github.com/fuzdev/gro/commit/e8ba188))

## 0.197.2

### Patch Changes

- fix publish task `access` arg ([b6f3035](https://github.com/fuzdev/gro/commit/b6f3035))

## 0.197.1

### Patch Changes

- add args to `gro release` ([ebc372e](https://github.com/fuzdev/gro/commit/ebc372e))

## 0.197.0

### Minor Changes

- switch to blake3 hashing, add peer dep `@fuzdev/blake3-wasm` ([#602](https://github.com/fuzdev/gro/pull/602))
- remove unused `EXPORTS_EXCLUDER_DEFAULT` ([51ae165](https://github.com/fuzdev/gro/commit/51ae165))
- upgrade fuz_util peer dep ([dac067d](https://github.com/fuzdev/gro/commit/dac067d))

### Patch Changes

- improve `find_cli` to use `command -v` instead of `which` ([643abf4](https://github.com/fuzdev/gro/commit/643abf4))

## 0.196.0

### Minor Changes

- upgrade fuz_util ([41fa74d](https://github.com/fuzdev/gro/commit/41fa74d))

## 0.195.2

### Patch Changes

- add `flags` to `gro_plugin_deno_server` ([58e2e96](https://github.com/fuzdev/gro/commit/58e2e96))

## 0.195.1

### Patch Changes

- add `gro_plugin_deno_server.ts` and `gro_plugin_deno_compile.ts` ([0b45163](https://github.com/fuzdev/gro/commit/0b45163))

## 0.195.0

### Minor Changes

- upgrade `fuz_util` ([#596](https://github.com/fuzdev/gro/pull/596))

## 0.194.0

### Minor Changes

- dont ignore test/ and benchmark/ dirs ([628fa71](https://github.com/fuzdev/gro/commit/628fa71))

### Patch Changes

- upgrade fuz_util ([df0f222](https://github.com/fuzdev/gro/commit/df0f222))

## 0.193.0

### Minor Changes

- upgrade fuz_util ([a9dff0a](https://github.com/fuzdev/gro/commit/a9dff0a))

### Patch Changes

- fix builtin specifier handling in filer ([a9dff0a](https://github.com/fuzdev/gro/commit/a9dff0a))

## 0.192.1

### Patch Changes

- add `allow_dirty` prop to build task ([6d402df](https://github.com/fuzdev/gro/commit/6d402df))

## 0.192.0

### Minor Changes

- transfer to @fuzdev/gro from @ryanatkn/gro ([#595](https://github.com/fuzdev/gro/pull/595))

### Patch Changes

- upgrade zod ([256ee15](https://github.com/fuzdev/gro/commit/256ee15))

## 0.191.0

### Minor Changes

- upgrade fuz_util ([1c43e8e](https://github.com/fuzdev/gro/commit/1c43e8e))

### Patch Changes

- error in CI for TODO markdown files ([0a5bc50](https://github.com/fuzdev/gro/commit/0a5bc50))

## 0.190.1

### Patch Changes

- add `filer_options` to `GroConfig` ([0cae1c6](https://github.com/fuzdev/gro/commit/0cae1c6))

## 0.190.0

### Minor Changes

- rename `DevTaskContext` from `Dev_Task_Context` ([d9575f8](https://github.com/fuzdev/gro/commit/d9575f8))
- upgrade fuz_util ([#593](https://github.com/fuzdev/gro/pull/593))
- upgrade fuz_util and use its `hash.ts` module ([#593](https://github.com/fuzdev/gro/pull/593))

### Patch Changes

- exclude test and benchmark dirs from search ([#590](https://github.com/fuzdev/gro/pull/590))

## 0.189.3

### Patch Changes

- improve `gro format` to take rest and forwarded args ([c9de33f](https://github.com/fuzdev/gro/commit/c9de33f))

## 0.189.2

### Patch Changes

- add `--build` and `--force_build` flags to `gro check` ([2557e50](https://github.com/fuzdev/gro/commit/2557e50))

## 0.189.1

### Patch Changes

- fix `gro run script.ts -- --help` to pass args after `--` to the script ([f05a9d8](https://github.com/fuzdev/gro/commit/f05a9d8))

## 0.189.0

### Minor Changes

- rework args ([#592](https://github.com/fuzdev/gro/pull/592))

## 0.188.0

### Minor Changes

- upgrade fuz_util ([63fb148](https://github.com/fuzdev/gro/commit/63fb148))

## 0.187.0

### Minor Changes

- upgrade fuz_util ([#591](https://github.com/fuzdev/gro/pull/591))

## 0.186.0

### Minor Changes

- update fuz_util ([#586](https://github.com/fuzdev/gro/pull/586))

### Patch Changes

- fix aliases in loader ([#586](https://github.com/fuzdev/gro/pull/586))

## 0.185.0

### Minor Changes

- use content hash for change detection, ignoring mtime ([#587](https://github.com/fuzdev/gro/pull/587))

## 0.184.0

### Minor Changes

- remove `load_package_json` for `package_json_load` ([e2594cb](https://github.com/fuzdev/gro/commit/e2594cb))
- rename some interfaces ([0375266](https://github.com/fuzdev/gro/commit/0375266))

## 0.183.0

### Minor Changes

- use fuz_ui vite plugin and remove related functionality ([#585](https://github.com/fuzdev/gro/pull/585))
- remove `include_nojekyll`, add `.nojekyll` manually to ./static ([79c5b3c](https://github.com/fuzdev/gro/commit/79c5b3c))

## 0.182.0

### Minor Changes

- replace `gro_plugin_sveltekit_app` option `host_target` with `include_nojekyll` ([751adf4](https://github.com/fuzdev/gro/commit/751adf4))

## 0.181.0

### Minor Changes

- migrate to fuzdev deps

## 0.180.0

### Minor Changes

- change to async IO ([#583](https://github.com/fuzdev/gro/pull/583))
- upgrade belt ([#583](https://github.com/fuzdev/gro/pull/583))

### Patch Changes

- improve `Filer` internals ([#583](https://github.com/fuzdev/gro/pull/583))

## 0.179.0

### Minor Changes

- upgrade belt and chokidar@5 ([627b6c2](https://github.com/fuzdev/gro/commit/627b6c2))

## 0.178.0

### Minor Changes

- rename `source_json.ts` from `src_json.ts` ([#582](https://github.com/fuzdev/gro/pull/582))

## 0.177.1

### Patch Changes

- fix args forwarding to `gro run` ([56bc239](https://github.com/fuzdev/gro/commit/56bc239))

## 0.177.0

### Minor Changes

- rename `PascalCase` from `Upper_Snake_Case` (lol) ([#581](https://github.com/fuzdev/gro/pull/581))

## 0.176.0

### Minor Changes

- change `gro run` to automatically forward args ([488f139](https://github.com/fuzdev/gro/commit/488f139))

## 0.175.0

### Minor Changes

- remove `fs.ts` and make some fs-reading APIs async ([#580](https://github.com/fuzdev/gro/pull/580))

### Patch Changes

- use >= for belt peer dep ([#580](https://github.com/fuzdev/gro/pull/580))

## 0.174.2

### Patch Changes

- fix `$app/` resolution in loader for node_modules ([82756d3](https://github.com/fuzdev/gro/commit/82756d3))

## 0.174.1

### Patch Changes

- install after version bump when deploying ([f9a7c95](https://github.com/fuzdev/gro/commit/f9a7c95))

## 0.174.0

### Minor Changes

- unpublish `package.ts` and `package.gen.ts` ([#578](https://github.com/fuzdev/gro/pull/578))

### Patch Changes

- improve filer missing file handling ([#579](https://github.com/fuzdev/gro/pull/579))
- add sync and install flags to publish task ([0629354](https://github.com/fuzdev/gro/commit/0629354))

## 0.173.2

### Patch Changes

- fix publish task to run gen ([#577](https://github.com/fuzdev/gro/pull/577))

## 0.173.1

### Patch Changes

- fix publish to sync first ([#576](https://github.com/fuzdev/gro/pull/576))

## 0.173.0

### Minor Changes

- upgrade belt ([#575](https://github.com/fuzdev/gro/pull/575))
- upgrade belt and migrate logger ([#575](https://github.com/fuzdev/gro/pull/575))

## 0.172.0

### Minor Changes

- move fixtures to src/test ([#573](https://github.com/fuzdev/gro/pull/573))

## 0.171.0

### Minor Changes

- add build cache ([#570](https://github.com/fuzdev/gro/pull/570))

## 0.170.0

### Minor Changes

- update peer deps ([963f1de](https://github.com/fuzdev/gro/commit/963f1de))

### Patch Changes

- support vitest@4 ([13d8499](https://github.com/fuzdev/gro/commit/13d8499))
- upgrade zod ([13d8499](https://github.com/fuzdev/gro/commit/13d8499))

## 0.169.1

### Patch Changes

- add `to_implicit_forwarded_args` to support better args forwarding for `gro test` ([#568](https://github.com/fuzdev/gro/pull/568))

## 0.169.0

### Minor Changes

- upstream git.ts and path.ts to belt ([#565](https://github.com/fuzdev/gro/pull/565))

### Patch Changes

- support ts imports ([#567](https://github.com/fuzdev/gro/pull/567))

## 0.168.0

### Minor Changes

- rename `create_src_modules` from `to_src_modules` ([2c5f99e](https://github.com/fuzdev/gro/commit/2c5f99e))

### Patch Changes

- ignore `.tmp.` files in `watch_dir` by default ([#566](https://github.com/fuzdev/gro/pull/566))
- add optional `log` param to `create_src_json` and `create_src_modules` ([2c5f99e](https://github.com/fuzdev/gro/commit/2c5f99e))

## 0.167.1

### Patch Changes

- support `null` as return value from `GenDependenciesResolver` ([1955bb5](https://github.com/fuzdev/gro/commit/1955bb5))

## 0.167.0

### Minor Changes

- add `changed_file_id` to gen context for dependency resolution ([#563](https://github.com/fuzdev/gro/pull/563))

### Patch Changes

- fix gen dependency cache busting ([#563](https://github.com/fuzdev/gro/pull/563))

## 0.166.1

### Patch Changes

- resolve `files` of gen dependencies ([#562](https://github.com/fuzdev/gro/pull/562))

## 0.166.0

### Minor Changes

- fix gen watch and improve the gen watch API with manual controls ([#561](https://github.com/fuzdev/gro/pull/561))

## 0.165.1

### Patch Changes

- remove debug logging from gen ([#560](https://github.com/fuzdev/gro/pull/560))

## 0.165.0

### Minor Changes

- switch to subpath patterns from explicit module listings in package.json ([#558](https://github.com/fuzdev/gro/pull/558))

## 0.164.1

### Patch Changes

- fix moss upgrade ([92dc22d](https://github.com/fuzdev/gro/commit/92dc22d))

## 0.164.0

### Minor Changes

- rework `Filer` API ([#557](https://github.com/fuzdev/gro/pull/557))

### Patch Changes

- add filer, log, timings, and invoke_task to `GenContext` ([#557](https://github.com/fuzdev/gro/pull/557))

## 0.163.0

### Minor Changes

- upgrade deps ([b9a5727](https://github.com/fuzdev/gro/commit/b9a5727))

### Patch Changes

- shim `asset` for `$app/paths` ([ac5be5b](https://github.com/fuzdev/gro/commit/ac5be5b))

## 0.162.2

### Patch Changes

- fix `gro test` to exit gracefully if there are no test files, opt out with arg `--fail_without_tests` ([#555](https://github.com/fuzdev/gro/pull/555))

## 0.162.1

### Patch Changes

- add no-pull option to `gro deploy` ([a56eb3f](https://github.com/fuzdev/gro/commit/a56eb3f))

## 0.162.0

### Minor Changes

- rename `cook_gro_config` from `normalize_gro_config` ([#553](https://github.com/fuzdev/gro/pull/553))
- change fn signature of `package_json_update` ([#552](https://github.com/fuzdev/gro/pull/552))
- move `SourceFile` from filer.ts and rename to `Disknode` in disknode.ts ([#553](https://github.com/fuzdev/gro/pull/553))
- rearrange some constants ([#551](https://github.com/fuzdev/gro/pull/551))
- - add `vitest` support ([#551](https://github.com/fuzdev/gro/pull/551))
  - remove `uvu` support
  - fail `gro test` if no test runner installed
- add @sveltejs/kit as peer dep ([#553](https://github.com/fuzdev/gro/pull/553))
- feat: change sync task to not install by default ([#549](https://github.com/fuzdev/gro/pull/549))
- invert the `write` boolean arg of `package_json_sync` from `check` ([#552](https://github.com/fuzdev/gro/pull/552))

### Patch Changes

- support NO_COLOR env var ([#551](https://github.com/fuzdev/gro/pull/551))

## 0.161.2

### Patch Changes

- fix another bug with belt package generation ([430902c](https://github.com/fuzdev/gro/commit/430902c))

## 0.161.1

### Patch Changes

- upgrade deps ([da81662](https://github.com/fuzdev/gro/commit/da81662))
- fix package generation for belt ([da81662](https://github.com/fuzdev/gro/commit/da81662))

## 0.161.0

### Minor Changes

- extract `pkg.ts` to Fuz ([#550](https://github.com/fuzdev/gro/pull/550))
- upgrade zod@4 ([#550](https://github.com/fuzdev/gro/pull/550))
- remove `DeclarationKind`, use instead `import type {SrcModuleDeclarationKind} from '@fuzdev/fuz_util/src_json.js';` ([#550](https://github.com/fuzdev/gro/pull/550))

### Patch Changes

- support SvelteKit shim for `resolve` ([#550](https://github.com/fuzdev/gro/pull/550))

## 0.160.0

### Minor Changes

- chore: upgrade deps ([dc24c7c](https://github.com/fuzdev/gro/commit/dc24c7c))

### Patch Changes

- improve gen logging ([#548](https://github.com/fuzdev/gro/pull/548))

## 0.159.0

### Minor Changes

- remove moss optional dep version cap ([85ae474](https://github.com/fuzdev/gro/commit/85ae474))

## 0.158.0

### Minor Changes

- change `SrcModule` to make `declarations` optional, ([#547](https://github.com/fuzdev/gro/pull/547))
  and when generated replace any empty arrays with `undefined`

## 0.157.1

### Patch Changes

- bump moss up to 0.29 ([b81be84](https://github.com/fuzdev/gro/commit/b81be84))

## 0.157.0

### Minor Changes

- remove ts-morph dep and use the ts API instead ([#546](https://github.com/fuzdev/gro/pull/546))

  - add `typescript^5` peer dep
  - merge `svelte_helpers.ts` into `constants.ts`
  - add default declarations:
    - new: `'./package.json': {path: 'package.json', declarations: [{name: 'default', kind: 'json'}]},`
    - old: `'./package.json': {path: 'package.json', declarations: []},`
  - add `parse_exports.ts`
  - add `SrcModuleDeclarationKind`

- bump oxc-parser@0.68.1 from 0.67 ([#546](https://github.com/fuzdev/gro/pull/546))
  - also bump zod patch

## 0.156.0

### Minor Changes

- - require import attr for json, `with { type: "json" }` ([#545](https://github.com/fuzdev/gro/pull/545))
  - remove `JSON_MATCHER`

## 0.155.0

### Minor Changes

- use Node's builtin type stripping ([#544](https://github.com/fuzdev/gro/pull/544))
  - bump node@22.15 from 22.11
  - add `ts-blank-space` dep to preprocess `.svelte.ts` modules
  - internally use `.ts` extensions

## 0.154.0

### Minor Changes

- bump moss@0.28 from 0.27 ([c8fabed](https://github.com/fuzdev/gro/commit/c8fabed))

## 0.153.2

### Patch Changes

- use flavored instead of Zod brand for git origin and branch types ([ea0a768](https://github.com/fuzdev/gro/commit/ea0a768))

## 0.153.1

### Patch Changes

- bump moss@0.27.0 from 0.26.0 ([a5994bb](https://github.com/fuzdev/gro/commit/a5994bb))

## 0.153.0

### Minor Changes

- rework some of the config impl and extend the options ([#543](https://github.com/fuzdev/gro/pull/543))
  - rename "SvelteKitConfig" to "SvelteConfig"
    - `svelte_config` from `sveltekit_config`
    - `SVELTE_CONFIG_FILENAME` from `SVELTEKIT_CONFIG_FILENAME`

### Patch Changes

- fix npm lockfile bug in `gro upgrade` ([2b98bd4](https://github.com/fuzdev/gro/commit/2b98bd4))
- fix moss plugin default ([#543](https://github.com/fuzdev/gro/pull/543))

## 0.152.0

### Minor Changes

- shim $app/state and remove the shim for $app/stores ([#541](https://github.com/fuzdev/gro/pull/541))
- upgrade oxc-parser@0.67.0 from 0.63.0 ([#540](https://github.com/fuzdev/gro/pull/540))

### Patch Changes

- dont throw on failed module resolution in the filer ([#536](https://github.com/fuzdev/gro/pull/536))
- add `gro upgrade` options `delete_node_modules`/`node_modules_path` and `delete_lockfile`/`lockfile_path` ([#540](https://github.com/fuzdev/gro/pull/540))

## 0.151.2

### Patch Changes

- add moss optional dep ([#539](https://github.com/fuzdev/gro/pull/539))

## 0.151.1

### Patch Changes

- fix module resolution in the filer for arbitrary dirs ([#537](https://github.com/fuzdev/gro/pull/537))

## 0.151.0

### Minor Changes

- fix `Filer` bug with missing source files ([#535](https://github.com/fuzdev/gro/pull/535))
  - **break**: move `filter_dependents` to `filer.ts` from `gro_plugin_gen.ts`

## 0.150.1

### Patch Changes

- upgrade @fuzdev/fuz_util@0.30.2 from 0.30.1 ([bb285d6](https://github.com/fuzdev/gro/commit/bb285d6))

## 0.150.0

### Minor Changes

- upgrade oxc-parser@0.63 from 0.62 ([#532](https://github.com/fuzdev/gro/pull/532))

## 0.149.2

### Patch Changes

- fix sveltekit shim regexp ([37900e5](https://github.com/fuzdev/gro/commit/37900e5))

## 0.149.1

### Patch Changes

- upgrade @fuzdev/fuz_util@0.30.1 ([7df1504](https://github.com/fuzdev/gro/commit/7df1504))

## 0.149.0

### Minor Changes

- upgrade deps ([#528](https://github.com/fuzdev/gro/pull/528))
- require node >=22.11 ([#528](https://github.com/fuzdev/gro/pull/528))
- upgrade oxc-parser@0.62 from 0.36 ([#523](https://github.com/fuzdev/gro/pull/523))

### Patch Changes

- map `svelte-check` output paths to be relative to the cwd ([#526](https://github.com/fuzdev/gro/pull/526))

## 0.148.0

### Minor Changes

- upgrade `@fuzdev/fuz_util@0.29.0` from `0.28.0` ([#522](https://github.com/fuzdev/gro/pull/522))

## 0.147.1

### Patch Changes

- fix `Filer` imports to `$app` and `$env` and add `SVELTEKIT_GLOBAL_SPECIFIER` ([9acc3c9](https://github.com/fuzdev/gro/commit/9acc3c9))

## 0.147.0

### Minor Changes

- simplify module resolution to use Node builtins instead of custom Vite-like behavior ([#519](https://github.com/fuzdev/gro/pull/519))

## 0.146.2

### Patch Changes

- upgrade `@fuzdev/fuz_util@0.26.1` from `0.26.0` and `tslib@2.8.1` from `2.8.0` ([a0764b6](https://github.com/fuzdev/gro/commit/a0764b6))

## 0.146.1

### Patch Changes

- replace `es-module-lexer` with `oxc-parser` ([#518](https://github.com/fuzdev/gro/pull/518))

## 0.146.0

### Minor Changes

- extract `moss_helpers.ts` and lazy load the Moss plugin ([9caa4a8](https://github.com/fuzdev/gro/commit/9caa4a8))

## 0.145.0

### Minor Changes

- make `package_json` required to some APIs ([8df8362](https://github.com/fuzdev/gro/commit/8df8362))

### Patch Changes

- fix Moss change by removing `load_moss_plugin` ([6af4ecb](https://github.com/fuzdev/gro/commit/6af4ecb))

## 0.144.1

### Patch Changes

- fix moss plugin ([852dab0](https://github.com/fuzdev/gro/commit/852dab0))

## 0.144.0

### Minor Changes

- upgrade `@fuzdev/fuz_util0.26.0` from `0.25.3` ([#516](https://github.com/fuzdev/gro/pull/516))
- upgrade `esm-env@1.1.4` from `1.0.0` ([#517](https://github.com/fuzdev/gro/pull/517))
- change `Options` interface convention to fully qualify the identifer, so `Options` becomes `FilerOptions` etc ([#515](https://github.com/fuzdev/gro/pull/515))

### Patch Changes

- move moss plugin from moss ([#516](https://github.com/fuzdev/gro/pull/516))
- uprade `esm-env@1.1.4` fom 1.0.0 ([#516](https://github.com/fuzdev/gro/pull/516))
- fix and export `resolve_exported_value` ([#517](https://github.com/fuzdev/gro/pull/517))

## 0.143.3

### Patch Changes

- change `gro changeset` to not join rest args ([2e835b3](https://github.com/fuzdev/gro/commit/2e835b3))
- fix gen plugin to ignore externals ([5398a32](https://github.com/fuzdev/gro/commit/5398a32))

## 0.143.2

### Patch Changes

- update to use SECRET_GITHUB_API_TOKEN ([706faf1](https://github.com/fuzdev/gro/commit/706faf1))

## 0.143.1

### Patch Changes

- fix Svelte peer dep to upgrade to 5 ([23d22a1](https://github.com/fuzdev/gro/commit/23d22a1))

## 0.143.0

### Minor Changes

- add partial support for configurable js CLIs ([#514](https://github.com/fuzdev/gro/pull/514))
- rename `constants.ts` from `path_constants.ts` ([#514](https://github.com/fuzdev/gro/pull/514))

## 0.142.0

### Minor Changes

- fix `Filer` to resolve node modules ([#512](https://github.com/fuzdev/gro/pull/512))

### Patch Changes

- add `pm_cli` config ([#513](https://github.com/fuzdev/gro/pull/513))

## 0.141.1

### Patch Changes

- fix `parse_imports` for other file types ([c4c2fb0](https://github.com/fuzdev/gro/commit/c4c2fb0))

## 0.141.0

### Minor Changes

- change `Filer` to default to matching all files ([2616239](https://github.com/fuzdev/gro/commit/2616239))

## 0.140.7

### Patch Changes

- add `mtime` to `Disknode` ([becb071](https://github.com/fuzdev/gro/commit/becb071))

## 0.140.6

### Patch Changes

- add `root_dir` to `Filer` ([8374d05](https://github.com/fuzdev/gro/commit/8374d05))

## 0.140.5

### Patch Changes

- revert filer bug to undo support for moss optimizer ([768954f](https://github.com/fuzdev/gro/commit/768954f))
- support a local moss plugin path ([5aa2bf7](https://github.com/fuzdev/gro/commit/5aa2bf7))

## 0.140.4

### Patch Changes

- revert fix again lol ([4531de9](https://github.com/fuzdev/gro/commit/4531de9))

## 0.140.3

### Patch Changes

- revert broken filer fix ([#511](https://github.com/fuzdev/gro/pull/511))

## 0.140.2

### Patch Changes

- fix filer node_modules path resolution ([#510](https://github.com/fuzdev/gro/pull/510))

## 0.140.1

### Patch Changes

- fix filer to include node_modules ([#509](https://github.com/fuzdev/gro/pull/509))

## 0.140.0

### Minor Changes

- upgrade `ts-morph@24.0.0` from `23.0.0` ([bf448d2](https://github.com/fuzdev/gro/commit/bf448d2))

## 0.139.2

### Patch Changes

- rearrange default plugin to fix generated files with SvelteKit ([825908f](https://github.com/fuzdev/gro/commit/825908f))

## 0.139.1

### Patch Changes

- add moss plugin to default config ([#507](https://github.com/fuzdev/gro/pull/507))

## 0.139.0

### Minor Changes

- move `throttle` to `@fuzdev/fuz_util` and upgrade to `0.25.2` from `0.25.0` ([#505](https://github.com/fuzdev/gro/pull/505))

### Patch Changes

- upgrade belt ([942b1c0](https://github.com/fuzdev/gro/commit/942b1c0))

## 0.138.2

### Patch Changes

- cleanup `gro_plugin_gen` ([#504](https://github.com/fuzdev/gro/pull/504))

## 0.138.1

### Patch Changes

- add `leading` option to `throttle` ([#503](https://github.com/fuzdev/gro/pull/503))

## 0.138.0

### Minor Changes

- improve config types making `plugins` more usable ([#502](https://github.com/fuzdev/gro/pull/502))

## 0.137.0

### Minor Changes

- notify `Filer` changes only for files whose contents have changed ([498d4a6](https://github.com/fuzdev/gro/commit/498d4a6))

## 0.136.1

### Patch Changes

- add `input_paths` option to `gro_plugin_gen` ([2673241](https://github.com/fuzdev/gro/commit/2673241))

## 0.136.0

### Minor Changes

- bump minor ([79f5dfa](https://github.com/fuzdev/gro/commit/79f5dfa))

## 0.135.3

### Patch Changes

- feat: watch gen in `gro dev` ([#492](https://github.com/fuzdev/gro/pull/492))
- add `parse_imports.ts` ([#492](https://github.com/fuzdev/gro/pull/492))

## 0.135.2

### Patch Changes

- clean up `search_fs` docs ([a4884bf](https://github.com/fuzdev/gro/commit/a4884bf))

## 0.135.1

### Patch Changes

- upgrade `chokidar@4.0.1` from `4.0.0` ([58e324c](https://github.com/fuzdev/gro/commit/58e324c))

## 0.135.0

### Minor Changes

- bump required node version to `20.17` ([#498](https://github.com/fuzdev/gro/pull/498))

### Patch Changes

- use node's `styleText` directly instead of belt's re-exports ([#498](https://github.com/fuzdev/gro/pull/498))

## 0.134.0

### Minor Changes

- upgrade `chokidar@4` ([#496](https://github.com/fuzdev/gro/pull/496))

### Patch Changes

- fix server plugin to set the node condition for `esm-env` ([#497](https://github.com/fuzdev/gro/pull/497))

## 0.133.8

### Patch Changes

- fix typechecking for non-SvelteKit projects ([5470bf4](https://github.com/fuzdev/gro/commit/5470bf4))

## 0.133.7

### Patch Changes

- upgrade `@fuzdev/fuz_util@0.24.12` ([d1ae0e2](https://github.com/fuzdev/gro/commit/d1ae0e2))

## 0.133.6

### Patch Changes

- feat: support `?raw` imports in the loader ([#494](https://github.com/fuzdev/gro/pull/494))

## 0.133.5

### Patch Changes

- add `origin_path` to gen context ([998f99a](https://github.com/fuzdev/gro/commit/998f99a))
- fix: spawn server in `gro_plugin_server.ts` correctly ([c7fcf8b](https://github.com/fuzdev/gro/commit/c7fcf8b))

## 0.133.4

### Patch Changes

- fix: upgrade belt to exit on uncaught exceptions ([e1d1e9d](https://github.com/fuzdev/gro/commit/e1d1e9d))

## 0.133.3

### Patch Changes

- add `sync` and `no-sync` args to `gro build` ([9df775c](https://github.com/fuzdev/gro/commit/9df775c))
- fix the loader for `.svelte.ts` modules ([#491](https://github.com/fuzdev/gro/pull/491))

## 0.133.2

### Patch Changes

- tweak error handling ([#490](https://github.com/fuzdev/gro/pull/490))

## 0.133.1

### Patch Changes

- fix `peerDependenciesMeta` type ([9b3c8eb](https://github.com/fuzdev/gro/commit/9b3c8eb))

## 0.133.0

### Minor Changes

- remove `url` arg from `parse_package_meta` and require `package_json.homepage` ([#489](https://github.com/fuzdev/gro/pull/489))

### Patch Changes

- fix bug with `create_src_json` and similarly named files ([#489](https://github.com/fuzdev/gro/pull/489))

## 0.132.0

### Minor Changes

- rename `gro_config.ts` from `config.ts` ([#488](https://github.com/fuzdev/gro/pull/488))

## 0.131.0

### Minor Changes

- rename gro config helpers to include `gro_` for clarity ([#487](https://github.com/fuzdev/gro/pull/487))
  - rename `load_gro_config` from `load_config`
  - rename `cook_gro_config` from `normalize_config`
  - rename `create_empty_gro_config ` from `create_empty_config `
  - rename `validate_gro_config_module` from `validate_config_module`

## 0.130.2

### Patch Changes

- add `logo_url` and `logo_alt` to `package_meta` ([b3387d8](https://github.com/fuzdev/gro/commit/b3387d8))
- remove unicode flag from regexps ([ead9757](https://github.com/fuzdev/gro/commit/ead9757))

## 0.130.1

### Patch Changes

- build when publish is optional and there is no version change ([c93fb7b](https://github.com/fuzdev/gro/commit/c93fb7b))

## 0.130.0

### Minor Changes

- install by default in `gro sync` ([#486](https://github.com/fuzdev/gro/pull/486))
- rename `gro changeset` arg `dep` from `install` ([#486](https://github.com/fuzdev/gro/pull/486))

### Patch Changes

- add `install`/`no-install` args to `gro check` and `gro dev` ([#486](https://github.com/fuzdev/gro/pull/486))

## 0.129.15

### Patch Changes

- fix check to not sync ([#485](https://github.com/fuzdev/gro/pull/485))
- add `sync` and `no-sync` args to `gro check` ([#485](https://github.com/fuzdev/gro/pull/485))
- upgrade `@fuzdev/fuz_util@0.24.4` from `0.24.2` ([#485](https://github.com/fuzdev/gro/pull/485))

## 0.129.14

### Patch Changes

- improve task name inference ([12faa47](https://github.com/fuzdev/gro/commit/12faa47))

## 0.129.13

### Patch Changes

- upgrade `@fuzdev/fuz_util@0.24.4` ([4d46d33](https://github.com/fuzdev/gro/commit/4d46d33))

## 0.129.12

### Patch Changes

- fix tsconfig `sourceRoot` ([ba35389](https://github.com/fuzdev/gro/commit/ba35389))

## 0.129.11

### Patch Changes

- add tsconfig `sourceRoot` to fix declaration maps ([faceb82](https://github.com/fuzdev/gro/commit/faceb82))

## 0.129.10

### Patch Changes

- ignore dist test files ([4faa34e](https://github.com/fuzdev/gro/commit/4faa34e))

## 0.129.9

### Patch Changes

- add ignore pattern directly to files and delete .npmignore ([e1871b0](https://github.com/fuzdev/gro/commit/e1871b0))

## 0.129.8

### Patch Changes

- try again to fix .npmignore ([9b05272](https://github.com/fuzdev/gro/commit/9b05272))

## 0.129.7

### Patch Changes

- update .npmignore ([e567bb7](https://github.com/fuzdev/gro/commit/e567bb7))
- move docs to `src/` from `src/lib` ([ddd6d1b](https://github.com/fuzdev/gro/commit/ddd6d1b))

## 0.129.6

### Patch Changes

- attempt to fix .npmignore directories ([a051f49](https://github.com/fuzdev/gro/commit/a051f49))

## 0.129.5

### Patch Changes

- add .npmignore and include src/lib ([85a627a](https://github.com/fuzdev/gro/commit/85a627a))

## 0.129.4

### Patch Changes

- enable tsconfig `declaration` and disable `isolatedModules` because SvelteKit does it ([2a936af](https://github.com/fuzdev/gro/commit/2a936af))
- upgrade `@fuzdev/fuz_util@0.24.3` ([0b74b12](https://github.com/fuzdev/gro/commit/0b74b12))

## 0.129.3

### Patch Changes

- enable tsconfig `declarationMap` and `isolatedModules` ([a24fea2](https://github.com/fuzdev/gro/commit/a24fea2))

## 0.129.2

### Patch Changes

- fix bug inferring task names ([#484](https://github.com/fuzdev/gro/pull/484))
- improve `gro upgrade` to handle more version variants ([#483](https://github.com/fuzdev/gro/pull/483))

## 0.129.1

### Patch Changes

- upgrade `@fuzdev/fuz_util@0.24.2` from `0.24.1` ([a107801](https://github.com/fuzdev/gro/commit/a107801))

## 0.129.0

### Minor Changes

- change `resolve_gro_module_path` to be sync ([#481](https://github.com/fuzdev/gro/pull/481))

### Patch Changes

- add `esm-env` and set the export condition to development by default ([#481](https://github.com/fuzdev/gro/pull/481))

## 0.128.0

### Minor Changes

- upgrade `@fuzdev/fuz_util@0.24` and fix task timings ([9dc0a5f](https://github.com/fuzdev/gro/commit/9dc0a5f))

## 0.127.1

### Patch Changes

- add `sideEffects` to `package.json` ([b5fd793](https://github.com/fuzdev/gro/commit/b5fd793))
- support `logo` and `logo_alt` in `package.json` ([#480](https://github.com/fuzdev/gro/pull/480))

## 0.127.0

### Minor Changes

- upgrade `esbuild@0.21` ([#479](https://github.com/fuzdev/gro/pull/479))

## 0.126.0

### Minor Changes

- make `find_cli`, `spawn_cli_process`, and `resolve_cli` synchronous ([#478](https://github.com/fuzdev/gro/pull/478))

### Patch Changes

- rename and move some identifiers for consistency ([6513cd4](https://github.com/fuzdev/gro/commit/6513cd4))
- support svelte-package options in `gro_plugin_sveltekit_library` ([f7e2b72](https://github.com/fuzdev/gro/commit/f7e2b72))

## 0.125.1

### Patch Changes

- replace `kleur` with Node's `styleText` ([#477](https://github.com/fuzdev/gro/pull/477))

## 0.125.0

### Minor Changes

- improve CLI handling ([#475](https://github.com/fuzdev/gro/pull/475))

  - change `find_cli` to return an object
  - remove `npx` usage
  - add a bunch of CLI customizability
  - improve CLI resolution performance

- rename `package.json` `icon` to `glyph` ([#476](https://github.com/fuzdev/gro/pull/476))
- add `RawGroConfig` that's transformed to `GroConfig` via `normalized_config`, ([#473](https://github.com/fuzdev/gro/pull/473))
  changing usage after creation to be more strict but keeping user definitions relaxed

### Patch Changes

- rearrange generated exports ([#474](https://github.com/fuzdev/gro/pull/474))

## 0.124.0

### Minor Changes

- support `node@20.12` and later ([fcd3b7e](https://github.com/fuzdev/gro/commit/fcd3b7e))

## 0.123.0

### Minor Changes

- change `to_task_name` to accept a root path ([4d843e7](https://github.com/fuzdev/gro/commit/4d843e7))

### Patch Changes

- fix `resolve_input_files` corner case with multiples ([#472](https://github.com/fuzdev/gro/pull/472))

## 0.122.0

### Minor Changes

- remove `resolved_input_paths_by_input_path` and `resolved_input_files_by_input_path` ([#471](https://github.com/fuzdev/gro/pull/471))
- upgrade `@fuzdev/fuz_util@0.21` ([46a03e8](https://github.com/fuzdev/gro/commit/46a03e8))

### Patch Changes

- fix running `gro` with no args and no local tasks ([#471](https://github.com/fuzdev/gro/pull/471))

## 0.121.1

### Patch Changes

- remove options from `resolve_input_files` calling `search_fs` ([dd83f14](https://github.com/fuzdev/gro/commit/dd83f14))
- more search excluder fixes ([dd83f14](https://github.com/fuzdev/gro/commit/dd83f14))

## 0.121.0

### Minor Changes

- change some functions to be synchronous - `resolve_input_paths`, `resolve_input_files`, ([#470](https://github.com/fuzdev/gro/pull/470))
  `find_tasks`, `search_fs`

### Patch Changes

- fix the default search excluder ([#470](https://github.com/fuzdev/gro/pull/470))

## 0.120.1

### Patch Changes

- fix search options for tasks and genfiles ([f17187a](https://github.com/fuzdev/gro/commit/f17187a))

## 0.120.0

### Minor Changes

- rename `PathId` from `SourceId` ([#468](https://github.com/fuzdev/gro/pull/468))
- upgrade node@22.3 ([#469](https://github.com/fuzdev/gro/pull/469))
- rename `PathInfo` from `PathData` ([#469](https://github.com/fuzdev/gro/pull/469))
- rewrite task resolution ([#468](https://github.com/fuzdev/gro/pull/468))
- rewrite `search_fs` to not use globs ([#469](https://github.com/fuzdev/gro/pull/469))

### Patch Changes

- remove `exists`, use `existsSync` from `fs:node` instead ([#469](https://github.com/fuzdev/gro/pull/469))

## 0.119.1

### Patch Changes

- fix task name inference to node_modules ([#467](https://github.com/fuzdev/gro/pull/467))

## 0.119.0

### Minor Changes

- remove the `--install`/`--no-install` args to `gro deploy` and `gro publish`, use `gro deploy -- gro build --no-install` instead ([#464](https://github.com/fuzdev/gro/pull/464))
- improve errors detecting project features ([#463](https://github.com/fuzdev/gro/pull/463))
- change `gro build` default `install` to `true`, disable with `--no-install` ([#464](https://github.com/fuzdev/gro/pull/464))
- move `sveltekit_sync` to `$lib/sveltekit_helpers.ts` ([#462](https://github.com/fuzdev/gro/pull/462))
- write gen files only when changed ([#466](https://github.com/fuzdev/gro/pull/466))

### Patch Changes

- change `gro changeset` to commit and push only if all changes are staged ([bb1d25a](https://github.com/fuzdev/gro/commit/bb1d25a))
- add `--optional` arg to `gro publish` and use it from `gro release` ([dd02f27](https://github.com/fuzdev/gro/commit/dd02f27))
- add reinstall task ([#461](https://github.com/fuzdev/gro/pull/461))
- add `--only` option to `gro upgrade` ([99b0fb5](https://github.com/fuzdev/gro/commit/99b0fb5))
- run `svelte-kit sync` on startup if needed ([#462](https://github.com/fuzdev/gro/pull/462))
- add `--no-pull` option to `gro publish` ([f1b8fa7](https://github.com/fuzdev/gro/commit/f1b8fa7))

## 0.118.0

### Minor Changes

- cleanup task internals, renaming some modules and moving some helpers ([#460](https://github.com/fuzdev/gro/pull/460))
  - use SvelteKit config for lib and routes paths
  - print task names relative to the first match in `task_root_dirs`

### Patch Changes

- add the register hook `@fuzdev/gro/register.js` and document it in the readme ([#460](https://github.com/fuzdev/gro/pull/460))

## 0.117.0

### Minor Changes

- enable running tasks from outside src/lib ([#452](https://github.com/fuzdev/gro/pull/452))
  - add the config option `task_root_dirs`
  - input paths for tasks/gen now resolve explicitly relative paths `./foo` relative to the cwd
  - package.json is now optional

## 0.116.2

### Patch Changes

- fix `gro --help` for `ZodBranded` type ([#458](https://github.com/fuzdev/gro/pull/458))

## 0.116.1

### Patch Changes

- improve options forwarding for svelte module compilation ([ef49d46](https://github.com/fuzdev/gro/commit/ef49d46))

## 0.116.0

### Minor Changes

- upgrade to svelte@5 and esbuild@0.20 ([#454](https://github.com/fuzdev/gro/pull/454))

## 0.115.3

### Patch Changes

- feat: add --build flag to `gro publish` ([dd23fab](https://github.com/fuzdev/gro/commit/dd23fab))

## 0.115.2

### Patch Changes

- add `--no-pull` to `gro upgrade` ([975f9d3](https://github.com/fuzdev/gro/commit/975f9d3))

## 0.115.1

### Patch Changes

- add optional `tagline` property to `PackageJson` ([600143f](https://github.com/fuzdev/gro/commit/600143f))

## 0.115.0

### Minor Changes

- rename `well_known_src_files` from `well_known_src` to reduce ambiguity with `well_known_src_json` ([fddf9ad](https://github.com/fuzdev/gro/commit/fddf9ad))

## 0.114.0

### Minor Changes

- don't copy `src/` to `static/.well-known/` by default ([#456](https://github.com/fuzdev/gro/pull/456))
  - rename `filter_well_known_src` to `well_known_src_files`
  - change `well_known_src_files` to accept a boolean that defaults to `false`

### Patch Changes

- include `./package.json` in the `package.json#exports` ([#457](https://github.com/fuzdev/gro/pull/457))

## 0.113.1

### Patch Changes

- add `origin` to `gro publish` and brand GitBranch and GitOrigin ([028a509](https://github.com/fuzdev/gro/commit/028a509))
- add `origin` to `gro commit` options ([3c9bfe8](https://github.com/fuzdev/gro/commit/3c9bfe8))
- add `--force` flag to `gro upgrade` ([6a16004](https://github.com/fuzdev/gro/commit/6a16004))
- error on `gro changeset` if no lib detected ([ac55984](https://github.com/fuzdev/gro/commit/ac55984))
- add `origin` to `gro upgrade` and pull first ([1c171e1](https://github.com/fuzdev/gro/commit/1c171e1))

## 0.113.0

### Minor Changes

- upgrade deps ([c7521a6](https://github.com/fuzdev/gro/commit/c7521a6))
- remove `format_host` ([5ab1a33](https://github.com/fuzdev/gro/commit/5ab1a33))

## 0.112.5

### Patch Changes

- upgrade deps ([#453](https://github.com/fuzdev/gro/pull/453))

## 0.112.4

### Patch Changes

- upgrade @fuzdev/fuz_util ([3622e1d](https://github.com/fuzdev/gro/commit/3622e1d))

## 0.112.3

### Patch Changes

- upgrade deps ([04f2858](https://github.com/fuzdev/gro/commit/04f2858))

## 0.112.2

### Patch Changes

- add package meta ([#451](https://github.com/fuzdev/gro/pull/451))

## 0.112.1

### Patch Changes

- upgrade deps ([4bf736f](https://github.com/fuzdev/gro/commit/4bf736f))

## 0.112.0

### Minor Changes

- republish ([717be93](https://github.com/fuzdev/gro/commit/717be93))

## 0.111.1

### Patch Changes

- move util org ([a4095eb](https://github.com/fuzdev/gro/commit/a4095eb))

## 0.111.0

### Minor Changes

- move org to @ryanatkn from @grogarden ([#448](https://github.com/fuzdev/gro/pull/448))

## 0.110.2

### Patch Changes

- clean up type imports from schema removal ([4d3c8ee](https://github.com/fuzdev/gro/commit/4d3c8ee))

## 0.110.1

### Patch Changes

- cleanup schema removal ([1bb28cd](https://github.com/fuzdev/gro/commit/1bb28cd))

## 0.110.0

### Minor Changes

- remove json schema support for zod ([#447](https://github.com/fuzdev/gro/pull/447))

## 0.109.1

### Patch Changes

- fix flavored zod types ([3822041](https://github.com/fuzdev/gro/commit/3822041))
- add `gro run` task ([#446](https://github.com/fuzdev/gro/pull/446))

## 0.109.0

### Minor Changes

- upgrade @fuzdev/fuz_util@0.19 ([0f53451](https://github.com/fuzdev/gro/commit/0f53451))

### Patch Changes

- fix `gro changeset` commit message quotes ([88aaa95](https://github.com/fuzdev/gro/commit/88aaa95))

## 0.108.1

### Patch Changes

- support sourcemaps ([#445](https://github.com/fuzdev/gro/pull/445))

## 0.108.0

### Minor Changes

- rename `gro_plugin_sveltekit_app` from `gro_plugin_sveltekit_frontend` ([#444](https://github.com/fuzdev/gro/pull/444))
- rename `gro_plugin_sveltekit_library` from `gro_plugin_sveltekit_library` ([#444](https://github.com/fuzdev/gro/pull/444))

### Patch Changes

- fix the server plugin while building ([#444](https://github.com/fuzdev/gro/pull/444))

## 0.107.4

### Patch Changes

- support schema identifiers with underscores ([#443](https://github.com/fuzdev/gro/pull/443))

## 0.107.3

### Patch Changes

- upgrade @fuzdev/fuz_util ([dfcbe4c](https://github.com/fuzdev/gro/commit/dfcbe4c))

## 0.107.2

### Patch Changes

- upgrade @fuzdev/fuz_util ([4baf889](https://github.com/fuzdev/gro/commit/4baf889))

## 0.107.1

### Patch Changes

- fix SvelteKit esbuild plugin to include `resolveDir` ([32da839](https://github.com/fuzdev/gro/commit/32da839))

## 0.107.0

### Minor Changes

- upgrade @sveltejs/kit@2 with @esbuild@0.19 ([#442](https://github.com/fuzdev/gro/pull/442)) ([9b0082e](https://github.com/fuzdev/gro/commit/9b0082e))

## 0.106.0

### Minor Changes

- upgrade node@20.10 ([#441](https://github.com/fuzdev/gro/pull/441))

### Patch Changes

- use `--import` instead of `--loader` ([#441](https://github.com/fuzdev/gro/pull/441))
- add message and commit automation support to `gro changeset` ([#440](https://github.com/fuzdev/gro/pull/440))

## 0.105.5

### Patch Changes

- upgrade @fuzdev/fuz_util to use `fetch_value` ([#439](https://github.com/fuzdev/gro/pull/439))

## 0.105.4

### Patch Changes

- reset target branch on deploy ([#438](https://github.com/fuzdev/gro/pull/438))
- handle target branch changes on deploy ([#438](https://github.com/fuzdev/gro/pull/438))

## 0.105.3

### Patch Changes

- warn if no github token ([caf585c](https://github.com/fuzdev/gro/commit/caf585c))
- forward args from `create_src_json` ([edbc4c1](https://github.com/fuzdev/gro/commit/edbc4c1))

## 0.105.2

### Patch Changes

- finally fix issues with [#427](https://github.com/fuzdev/gro/pull/427) ([9a9b174](https://github.com/fuzdev/gro/commit/9a9b174))

## 0.105.1

### Patch Changes

- fix issues with [#427](https://github.com/fuzdev/gro/pull/427) ([c9dc961](https://github.com/fuzdev/gro/commit/c9dc961))

## 0.105.0

### Minor Changes

- add and integrate `gro changelog` ([#427](https://github.com/fuzdev/gro/pull/427))

## 0.104.2

### Patch Changes

- avoid building twice on `gro release` ([cbc4762](https://github.com/fuzdev/gro/commit/cbc4762))
  - if `gro publish` is called before `gro deploy`, we don't need to build to deploy

## 0.104.1

### Patch Changes

- changelog test ([f7f6ee9](https://github.com/fuzdev/gro/commit/f7f6ee9))

  this is just a test commit for testing purposes

  because

  - changelog
  - other things

  etc

## 0.104.0

### Minor Changes

- replace `exists.ts` with `fs.ts` and add `empty_dir` ([#429](https://github.com/fuzdev/gro/pull/429))
- stop using `git workspace` for `gro deploy` ([#429](https://github.com/fuzdev/gro/pull/429))
- upgrade deps: ([#437](https://github.com/fuzdev/gro/pull/437))
  - @fuzdev/fuz_util@18
  - prettier@3.1.1
  - ts-morph@21

### Patch Changes

- shim SvelteKit's `resolveRoute` ([5e94cd4](https://github.com/fuzdev/gro/commit/5e94cd4))

## 0.103.2

### Patch Changes

- fix gro build for deps that circularly import the building project ([e345eaa](https://github.com/fuzdev/gro/commit/e345eaa))

## 0.103.1

### Patch Changes

- improve `exists` ([094279d](https://github.com/fuzdev/gro/commit/094279d))

## 0.103.0

### Minor Changes

- upgrade deps ([f6133f7](https://github.com/fuzdev/gro/commit/f6133f7))

## 0.102.3

### Patch Changes

- upgrade deps ([54b65ec](https://github.com/fuzdev/gro/commit/54b65ec))

## 0.102.2

### Patch Changes

- catch server build errors ([80365d0](https://github.com/fuzdev/gro/commit/80365d0))

## 0.102.1

### Patch Changes

- clean sveltekit dist dir ([3d84dfd](https://github.com/fuzdev/gro/commit/3d84dfd))
- check for clean git workspace in `gro publish` ([fc64b77](https://github.com/fuzdev/gro/commit/fc64b77))

## 0.102.0

### Minor Changes

- add `$lib/src_json.ts` ([#434](https://github.com/fuzdev/gro/pull/434))
  - add `.well-known/src.json` and `.well-known/src/`
  - remove `modules` from `.well-known/package.json`

### Patch Changes

- modify exports by default only for libraries ([#434](https://github.com/fuzdev/gro/pull/434))

## 0.101.0

### Minor Changes

- improve modules type info ([#435](https://github.com/fuzdev/gro/pull/435))

## 0.100.4

### Patch Changes

- change `.well-known/package.json` and `.nojekyll` to use the static directory ([#428](https://github.com/fuzdev/gro/pull/428))

## 0.100.3

### Patch Changes

- add icon 🌰 ([b8180ea](https://github.com/fuzdev/gro/commit/b8180ea))

## 0.100.2

### Patch Changes

- add `icon` extension property to `package_json` ([d6c22f4](https://github.com/fuzdev/gro/commit/d6c22f4))

## 0.100.1

### Patch Changes

- fix deps ([6a9a24d](https://github.com/fuzdev/gro/commit/6a9a24d))

## 0.100.0

### Minor Changes

- upgrade `@fuzdev/fuz_util@0.16` ([88ac35b](https://github.com/fuzdev/gro/commit/88ac35b))

## 0.99.0

### Minor Changes

- rename to `ProperSnakes` ([#433](https://github.com/fuzdev/gro/pull/433))

### Patch Changes

- throw on failed vite build ([#433](https://github.com/fuzdev/gro/pull/433))

## 0.98.3

### Patch Changes

- improve type of `plugin_replace` ([9165ab8](https://github.com/fuzdev/gro/commit/9165ab8))

## 0.98.2

### Patch Changes

- fix `to_package_modules` for nested modules ([a21578c](https://github.com/fuzdev/gro/commit/a21578c))

## 0.98.1

### Patch Changes

- fix `to_package_modules` ([#432](https://github.com/fuzdev/gro/pull/432))

## 0.98.0

### Minor Changes

- add `"global"` property to `package.json` to support `.well-known/package.json` instead of `"private"` ([#431](https://github.com/fuzdev/gro/pull/431))

## 0.97.0

### Minor Changes

- add `modules` to `package.json` ([#430](https://github.com/fuzdev/gro/pull/430))

## 0.96.4

### Patch Changes

- fix $env imports in deps in loader ([dc6dddc](https://github.com/fuzdev/gro/commit/dc6dddc))

## 0.96.3

### Patch Changes

- run `svelte-kit sync` before typecheck ([2794e20](https://github.com/fuzdev/gro/commit/2794e20))

## 0.96.2

### Patch Changes

- fix `gro release` to not `gro publish` if a library is not detected ([80a1dc0](https://github.com/fuzdev/gro/commit/80a1dc0))

## 0.96.1

### Patch Changes

- add default package exports to svelte files ([f0350f3](https://github.com/fuzdev/gro/commit/f0350f3))

## 0.96.0

### Minor Changes

- detect library by default by checking for @sveltejs/package ([#426](https://github.com/fuzdev/gro/pull/426))

## 0.95.8

### Patch Changes

- support absolute filenames with gen ([40a427eb](https://github.com/fuzdev/gro/commit/40a427eb))

## 0.95.7

### Patch Changes

- support json exports mapping in the loader ([07f170a](https://github.com/fuzdev/gro/commit/07f170a))

## 0.95.6

### Patch Changes

- fix loader for node_modules ([#425](https://github.com/fuzdev/gro/pull/425))
- add `--no-sync` option to `gro dev` ([#425](https://github.com/fuzdev/gro/pull/425))
- add `$lib/resolve_node_specifier.ts` ([#425](https://github.com/fuzdev/gro/pull/425))

## 0.95.5

### Patch Changes

- upgrade @fuzdev/fuz_util@0.15.1 from 0.15.0 ([52fad99](https://github.com/fuzdev/gro/commit/52fad99))

## 0.95.4

### Patch Changes

- resolve json in the loader ([#424](https://github.com/fuzdev/gro/pull/424))
- fix esbuild plugin for unknown file extensions ([#424](https://github.com/fuzdev/gro/pull/424))

## 0.95.3

### Patch Changes

- fix library detection ([c2b91bb](https://github.com/fuzdev/gro/commit/c2b91bb))

## 0.95.2

### Patch Changes

- upgrade deps ([b1264cc](https://github.com/fuzdev/gro/commit/b1264cc))

## 0.95.1

### Patch Changes

- add plugin_replace helper ([#423](https://github.com/fuzdev/gro/pull/423))
- fix loading package.json ([#423](https://github.com/fuzdev/gro/pull/423))

## 0.95.0

### Minor Changes

- rename CreateGroConfig from GroConfigCreator ([#422](https://github.com/fuzdev/gro/pull/422))
- add package.gen.ts for importing package.json data ([#419](https://github.com/fuzdev/gro/pull/419))
- change config to explictly publish `static/.well-known/package.json` and delete `gro exports` ([#419](https://github.com/fuzdev/gro/pull/419))
- rename `clean_fs.ts` from `clean.ts` ([#419](https://github.com/fuzdev/gro/pull/419))

## 0.94.2

### Patch Changes

- support prettier options to format_file ([#421](https://github.com/fuzdev/gro/pull/421))

## 0.94.1

### Patch Changes

- support typed json exports ([#420](https://github.com/fuzdev/gro/pull/420))

## 0.94.0

### Minor Changes

- fix mutation of schemas during gen ([#418](https://github.com/fuzdev/gro/pull/418))

## 0.93.1

### Patch Changes

- fix pull on deploy ([3bd77ee](https://github.com/fuzdev/gro/commit/3bd77ee))

## 0.93.0

### Minor Changes

- change `invoke_task` to require a config param ([#415](https://github.com/fuzdev/gro/pull/415))

### Patch Changes

- `git pull origin target` on deploy ([54f49ba](https://github.com/fuzdev/gro/commit/54f49ba))

## 0.92.5

### Patch Changes

- loosen package_json bugs type to accept strings ([a8cec89](https://github.com/fuzdev/gro/commit/a8cec89))

## 0.92.4

### Patch Changes

- add release task ([a088563](https://github.com/fuzdev/gro/commit/a088563))

## 0.92.3

### Patch Changes

- run git status on workspace check failure ([da4b954](https://github.com/fuzdev/gro/commit/da4b954))

## 0.92.2

### Patch Changes

- sync on `changeset` ([019d70b](https://github.com/fuzdev/gro/commit/019d70b))

## 0.92.1

### Patch Changes

- sync on `check` unless `--workspace` ([11e822e](https://github.com/fuzdev/gro/commit/11e822e))

## 0.92.0

### Minor Changes

- remove `.gro/dist` from the paths and clean task ([#413](https://github.com/fuzdev/gro/pull/413))

## 0.91.0

### Minor Changes

- upgrade to @fuzdev/fuz_util@0.15 from 0.14 ([18cbcb5](https://github.com/fuzdev/gro/commit/18cbcb5))

## 0.90.3

### Patch Changes

- invoke `gro sync` at the end of `gro upgrade` ([f0ba85c](https://github.com/fuzdev/gro/commit/f0ba85c))

## 0.90.2

### Patch Changes

- add workspace flag to `gro check` that defaults to false ([#412](https://github.com/fuzdev/gro/pull/412))

## 0.90.1

### Patch Changes

- fix `gro exports` when there is no lib directory ([#411](https://github.com/fuzdev/gro/pull/411))

## 0.90.0

### Minor Changes

- fix git helpers for CI ([#410](https://github.com/fuzdev/gro/pull/410))

## 0.89.2

### Patch Changes

- improve `gro exports` output ([c92b109](https://github.com/fuzdev/gro/commit/c92b109))
- fix publish script ([bd0d061](https://github.com/fuzdev/gro/commit/bd0d061))

## 0.89.1

### Patch Changes

- fix import.meta.env shim ([45f4734](https://github.com/fuzdev/gro/commit/45f4734))

## 0.89.0

### Minor Changes

- fix bin ([51b0a74](https://github.com/fuzdev/gro/commit/51b0a74))
- upgrade deps ([882cd1d](https://github.com/fuzdev/gro/commit/882cd1d))

## 0.88.0

### Minor Changes

- change server plugin to output to `dist_server` ([#409](https://github.com/fuzdev/gro/pull/409))

## 0.87.5

### Patch Changes

- sync on changeset ([dc5e0dd](https://github.com/fuzdev/gro/commit/dc5e0dd))
- fix server plugin paths ([9bc4685](https://github.com/fuzdev/gro/commit/9bc4685))

## 0.87.4

### Patch Changes

- relax some PackageJson types" ([284ce48](https://github.com/fuzdev/gro/commit/284ce48))

## 0.87.3

### Patch Changes

- add enum support for cli args ([3e24565](https://github.com/fuzdev/gro/commit/3e24565))

## 0.87.2

### Patch Changes

- passthrough unknown `PackageJson` properties ([f16eaab](https://github.com/fuzdev/gro/commit/f16eaab))

## 0.87.1

### Patch Changes

- add `PackageJson` schema ([#408](https://github.com/fuzdev/gro/pull/408))

## 0.87.0

### Minor Changes

- remove execSync usage ([#407](https://github.com/fuzdev/gro/pull/407))
- upgrade to `@fuzdev/fuz_util@0.14.0` from `0.13.0` ([#407](https://github.com/fuzdev/gro/pull/407))

## 0.86.0

### Minor Changes

- add `package.json` to the static `/.well-known` directory by default ([#405](https://github.com/fuzdev/gro/pull/405))
- fix `gro deploy` ([#406](https://github.com/fuzdev/gro/pull/406))
- add git utils ([#406](https://github.com/fuzdev/gro/pull/406))
- add `package_json` to the config for customizing exports and `.well-known` ([#405](https://github.com/fuzdev/gro/pull/405))

### Patch Changes

- fix `gro deploy --reset` flag ([#389](https://github.com/fuzdev/gro/pull/389))

## 0.85.0

### Minor Changes

- rename some dir constants to prefix with GRO* instead of BUILD* ([#404](https://github.com/fuzdev/gro/pull/404))
- merge adapt into plugins ([#404](https://github.com/fuzdev/gro/pull/404))

### Patch Changes

- fill out the package json type ([#403](https://github.com/fuzdev/gro/pull/403))

## 0.84.1

### Patch Changes

- fix types in fixtures ([#402](https://github.com/fuzdev/gro/pull/402))

## 0.84.0

### Minor Changes

- rename to `@fuzdev/gro` from `@feltjs/gro` ([#400](https://github.com/fuzdev/gro/pull/400))
- flatten directories ([#400](https://github.com/fuzdev/gro/pull/400))

## 0.83.0

### Minor Changes

- replace `@feltjs/util` with `@fuzdev/fuz_util` ([8fcac65](https://github.com/fuzdev/gro/commit/8fcac65))

## 0.82.9

### Patch Changes

- infer the `gro changeset` access arg from `package.json#private` ([71ea36f](https://github.com/fuzdev/gro/commit/71ea36f))

## 0.82.8

### Patch Changes

- always init config ([5262967](https://github.com/fuzdev/gro/commit/5262967))

## 0.82.7

### Patch Changes

- add `gro changeset` task ([#399](https://github.com/fuzdev/gro/pull/399))

## 0.82.6

### Patch Changes

- make `@sveltejs/package` optional and warn when adapting the library ([989c39c](https://github.com/fuzdev/gro/commit/989c39c))

## 0.82.5

### Patch Changes

- import uvu dynamically to make it optional ([#398](https://github.com/fuzdev/gro/pull/398))

## 0.82.4

### Patch Changes

- upgrade es-module-lexer ([#397](https://github.com/fuzdev/gro/pull/397))

## 0.82.3

### Patch Changes

- remove config caching ([693e4ceb](https://github.com/fuzdev/gro/commit/693e4ceb))

## 0.82.2

### Patch Changes

- improve `gro exports` ([#396](https://github.com/fuzdev/gro/pull/396)) ([#396](https://github.com/fuzdev/gro/pull/396))

## 0.82.1

### Patch Changes

- fix deploy task ([#395](https://github.com/fuzdev/gro/pull/395))

## 0.82.0

### Minor Changes

- replace the build system with a loader and esbuild plugins and integrate svelte-package ([#382](https://github.com/fuzdev/gro/pull/382))
- rename VocabSchema to JsonSchema ([#394](https://github.com/fuzdev/gro/pull/394))

## 0.81.2

### Patch Changes

- prefer project-local changeset command if available ([#393](https://github.com/fuzdev/gro/pull/393))

## 0.81.1

### Patch Changes

- detect changeset version failure ([edf3214](https://github.com/fuzdev/gro/commit/edf3214))

## 0.81.0

### Minor Changes

- change gro publish to use changesets ([#385](https://github.com/fuzdev/gro/pull/385))

## 0.80.0

- **break**: replace `cheap-watch` with `chokidar` and `fast-glob`
  ([#386](https://github.com/fuzdev/gro/pull/386))
- fix `gen` error on startup for projects with no gen modules
  ([#387](https://github.com/fuzdev/gro/pull/387))

## 0.79.1

- add `gro commit` task
  ([#379](https://github.com/fuzdev/gro/pull/379))
- add `gen` plugin that defaults to watch mode
  ([#283](https://github.com/fuzdev/gro/pull/283),
  [#381](https://github.com/fuzdev/gro/pull/381))
- add `--reset` and `--origin` flags to `gro deploy`
  ([#383](https://github.com/fuzdev/gro/pull/383))

## 0.79.0

- **break**: upgrade to `@fuzdev/fuz_util@0.9.0` and peer dep `svelte@4`,
  and change peer deps to avoid breaking changes
  ([#378](https://github.com/fuzdev/gro/pull/378))

## 0.78.2

- upgrade deps
  ([#377](https://github.com/fuzdev/gro/pull/377))

## 0.78.1

- upgrade deps
  ([#376](https://github.com/fuzdev/gro/pull/376))

## 0.78.0

- **break**: change schema bundling to use the parsed name in `$defs` instead of the `$id`
  ([commit](https://github.com/fuzdev/gro/commit/b5623e2867196823bb146c4794dde035ce6e7fc5))

## 0.77.0

- **break**: move `toJson_Schema` to `$lib/schemaHelpers.ts` and export all of `$lib/schema.ts`
  ([commit](https://github.com/fuzdev/gro/commit/21a107633f950ffb540b180b57fc3227146993c5))

## 0.76.1

- upgrade deps
  ([commit](https://github.com/fuzdev/gro/commit/538bff4b8f092c0e176fc242cab9da7bfa3f2db9))

## 0.76.0

- **break**: change `toJson_Schema` to not suffix with `.json`, and add the `bundle_schemas` helper
  ([#372](https://github.com/fuzdev/gro/pull/372))

## 0.75.5

- upgrade `@ryanatkn/json-schema-to-typescript` dep,
  changing `tsImport` type from `string` to `string | Array<string>`
  ([commit](https://github.com/fuzdev/gro/commit/ff088ae789486fb1348d894078c3a1c2bbb2974a))

## 0.75.4

- export `JsonSchema` type from root
  ([commit](https://github.com/fuzdev/gro/commit/8b3956994060165cccf7c0d6b692ea8e89b7e63a))

## 0.75.3

- upgrade deps
  ([#371](https://github.com/fuzdev/gro/pull/371))

## 0.75.2

- de-dupe when generating types
  ([commit](https://github.com/fuzdev/gro/commit/01d02a17a5b050b63d7699371e559802fed6407d))

## 0.75.1

- export `to_gen_context_imports` from `lib/run_gen`
  ([commit](https://github.com/fuzdev/gro/commit/980f75bf43f77cb3107b446c079cc401c88b3f94))

## 0.75.0

- **break**: change schema type generation to infer `tsType` and `tsImport` from `$ref` and `instanceof`
  ([#370](https://github.com/fuzdev/gro/pull/370))
- **break**: bump peer dep `svelte@0.58.0`
  ([#370](https://github.com/fuzdev/gro/pull/370))

## 0.74.0

- **break**: fix schema type generation to be shallow, excluding the types of referenced schemas
  ([#367](https://github.com/fuzdev/gro/pull/367))

## 0.73.0

- **break**: upgrade dep `@fuzdev/fuz_util@0.8.0` and `esbuild@0.17.0`
  ([#366](https://github.com/fuzdev/gro/pull/366))
- `npm i` before `gro build`, add `--no-install` flag to override
  ([#365](https://github.com/fuzdev/gro/pull/365))

## 0.72.0

- **break**: upgrade dep `@fuzdev/fuz_util@0.7.4`
  ([commit](https://github.com/fuzdev/gro/commit/731007d1533f981e524e318c00af3a6fa861e909))

## 0.71.0

- **break**: upgrade dep `@fuzdev/fuz_util@0.6.0`
  ([#364](https://github.com/fuzdev/gro/pull/364))

## 0.70.5

- quieter logging

## 0.70.4

- bump package-lock version to 3after npm upgrade

## 0.70.3

- upgrade `@fuzdev/fuz_util`
  ([#362](https://github.com/fuzdev/gro/pull/362))

## 0.70.2

- fix production types for builds that don't specify a value
  ([#363](https://github.com/fuzdev/gro/pull/363))
- undo adding TypeScript as a peer dependency

## 0.70.1

- add TypeScript as a peer dependency

## 0.70.0

- **break**: remove `tsconfig` arg from `gro typecheck` since `svelte-check` 3 no longer needs it
  ([#360](https://github.com/fuzdev/gro/pull/360))
- **break**: move the SvelteKit build instead of copying it
  ([5719273](https://github.com/fuzdev/gro/commit/5719273aba7b3634fdd6c4f8a6d4714a1512b8d4))

## 0.69.0

- **break**: upgrade deps including SvelteKit 1.0
  ([#359](https://github.com/fuzdev/gro/pull/359))

## 0.68.2

- relax the type of `RawGenResult` to let the array have any value
  ([6faf95b](https://github.com/fuzdev/gro/commit/6faf95b36bc0769aee45d0c96454a445ebb8485c))

## 0.68.1

- relax the type of `RawGenResult` to include an ignored `null`
  ([a8cf511](https://github.com/fuzdev/gro/commit/a8cf51129ff53a4d8257c1f2e728aee2ffd7f2ac))

## 0.68.0

- **break**: move `types` from the main config to the build config
  ([#358](https://github.com/fuzdev/gro/pull/358))

## 0.67.3

- add `svelte` property of published `package.json`
- upgrade deps

## 0.67.2

- remove `readonly` from `BuildConfigInput[]` usage

## 0.67.1

- fix `$app/environment` `dev` import

## 0.67.0

- upgrade `@fuzdev/fuz_util@0.3.0`

## 0.66.1

- fix imports

## 0.66.0

- **break**: upgrade `@fuzdev/fuz_util`
  ([#356](https://github.com/fuzdev/gro/pull/356))

## 0.65.0

- **break**: depend on `@fuzdev/fuz_util` instead of `@feltjs/felt-ui`
  ([#355](https://github.com/fuzdev/gro/pull/355))

## 0.64.0

- **break**: upgrade peer dep `@feltjs/felt-ui@0.42.0`
  ([#354](https://github.com/fuzdev/gro/pull/354))

## 0.63.2

- call `svelte-kit sync` only if it's installed
  ([#353](https://github.com/fuzdev/gro/pull/353))

## 0.63.1

- pass `--skipLibCheck` to `tsc` on `gro build` so it can be disabled in dependents' tsconfigs
  ([#352](https://github.com/fuzdev/gro/pull/352))
- always run `svelte-kit sync` instead of checking for the directory first
  ([#352](https://github.com/fuzdev/gro/pull/352))

## 0.63.0

- **break**: change `gro.config.ts` to export a default value instead of a `config` property
  ([#348](https://github.com/fuzdev/gro/pull/348))
- **break**: change `plugin/gro_plugin_server.ts` to a no-op outside of dev mode
  ([#347](https://github.com/fuzdev/gro/pull/347))
- fix `gro deploy` for unfetched branches
  ([#350](https://github.com/fuzdev/gro/pull/350))
- upgrade deps
  ([#351](https://github.com/fuzdev/gro/pull/351))

## 0.62.4

- skip `gro test` if `uvu` is not installed, and log a warning
  ([#346](https://github.com/fuzdev/gro/pull/346))

## 0.62.3

- do not run `tsc` in `gro check` if `svelte-check` is available
  ([#345](https://github.com/fuzdev/gro/pull/345))

## 0.62.2

- fix task arg definitions

## 0.62.1

- upgrade deps
  ([#342](https://github.com/fuzdev/gro/pull/342))
- use [zod](https://github.com/colinhacks/zod) for task schemas
  ([#344](https://github.com/fuzdev/gro/pull/344))

## 0.62.0

- **break**: upgrade deps
  ([#341](https://github.com/fuzdev/gro/pull/341))
- respect the `types` config property for Svelte files
  ([#341](https://github.com/fuzdev/gro/pull/341))

## 0.61.3

- fix type parsing for Svelte files
  ([#340](https://github.com/fuzdev/gro/pull/340))

## 0.61.2

- change `gro typecheck` to always run both `tsc` and `svelte-check`
  instead of stopping when `tsc` finds an error
  ([#339](https://github.com/fuzdev/gro/pull/339))

## 0.61.1

- upgrade SvelteKit import mocks
  ([#338](https://github.com/fuzdev/gro/pull/338))

## 0.61.0

- **break**: upgrade deps and remove peer deps for `@sveltejs/kit`, `uvu`, and `typescript`
  ([#337](https://github.com/fuzdev/gro/pull/337))

## 0.60.2

- fix `gro deploy` when the deployment branch isn't loaded locally
  ([#336](https://github.com/fuzdev/gro/pull/336))

## 0.60.1

- add exclude functionality to the upgrade task: `gro upgrade foo bar`
  ([#335](https://github.com/fuzdev/gro/pull/335))

## 0.60.0

- **break**: upgrade deps
  ([#334](https://github.com/fuzdev/gro/pull/334))
- add upgrade task
  ([#334](https://github.com/fuzdev/gro/pull/334))

## 0.59.0

- **break**: upgrade deps
  ([#332](https://github.com/fuzdev/gro/pull/332))

## 0.58.0

- **break**: upgrade deps
  ([#331](https://github.com/fuzdev/gro/pull/331))

## 0.57.0

- **break**: upgrade deps
  ([#330](https://github.com/fuzdev/gro/pull/330))

## 0.56.0

- **break**: rename adapter and plugin modules to use dash-case
  ([#327](https://github.com/fuzdev/gro/pull/327))
- upgrade some deps
  ([#326](https://github.com/fuzdev/gro/pull/326))

## 0.55.2

- build only the included TypeScript files to `dist/src/`
  ([#325](https://github.com/fuzdev/gro/pull/325))

## 0.55.1

- add `format` option to gen files, defaults to `true`
  ([#324](https://github.com/fuzdev/gro/pull/324))

## 0.55.0

- **break**: remove the dev server, including `gro serve` and project metadata
  ([#321](https://github.com/fuzdev/gro/pull/321))
- always build before running tasks
  ([#322](https://github.com/fuzdev/gro/pull/322))

## 0.54.0

- **break**: upgrade deps including peer dep for `@feltjs/felt-ui@0.26.0`
  ([#320](https://github.com/fuzdev/gro/pull/320))
- **break**: remove `deploymentMode` option from SvelteKit app adapter
  ([#320](https://github.com/fuzdev/gro/pull/320))

## 0.53.0

- **break**: upgrade `@sveltejs/kit@1.0.0-next.298` and run `svelte-kit sync` before typechecking
  ([#317](https://github.com/fuzdev/gro/pull/317))

## 0.52.3

- register schemas for gen and search for them before the file resolver
  ([#316](https://github.com/fuzdev/gro/pull/316))

## 0.52.2

- improve safety of `gro deploy` and update its docs
  ([#315](https://github.com/fuzdev/gro/pull/315))

## 0.52.1

- fix args type for `invoke_task`
  ([#314](https://github.com/fuzdev/gro/pull/314))

## 0.52.0

- **break**: validate task `args` from schemas,
  setting defaults automatically and disallowing additional properties
  ([#313](https://github.com/fuzdev/gro/pull/313))
- **break**: change `invoke_task` to no longer forward `args` automatically
  ([#313](https://github.com/fuzdev/gro/pull/313))
- **break**: add generic agnostic command args forwarding
  [using the `--` pattern](src/docs/task.md#task-args-forwarding)
  ([#313](https://github.com/fuzdev/gro/pull/313))
- **break**: remove `-v` alias for `gro --version`
  ([#313](https://github.com/fuzdev/gro/pull/313))

## 0.51.3

- fix task name printing for task directories
  ([#312](https://github.com/fuzdev/gro/pull/312))

## 0.51.2

- support task dirs
  ([#311](https://github.com/fuzdev/gro/pull/311))

## 0.51.1

- fix value printing in args logging
  ([#310](https://github.com/fuzdev/gro/pull/310))

## 0.51.0

- **break**: rename the `gro publish` `branch` arg to `source` and add `target` branch arg
  ([#306](https://github.com/fuzdev/gro/pull/306))
- **break**: move `mapBundleOptions` from args to the Node library adapter options
  ([#306](https://github.com/fuzdev/gro/pull/306))
- add schema information to task args
  ([#306](https://github.com/fuzdev/gro/pull/306))
- add `--help` flag to `gro` and `gro taskname`, along with `gro help` alias
  ([#306](https://github.com/fuzdev/gro/pull/306), [#307](https://github.com/fuzdev/gro/pull/307))
- combine imports in generated schema types
  ([#304](https://github.com/fuzdev/gro/pull/304))
- add CLI opt-outs to `gro check` for `no-typecheck`, `no-test`, `no-gen`, `no-format`, & `no-lint`
  ([#305](https://github.com/fuzdev/gro/pull/305))
- fix inline type parsing to include type dependencies
  ([#308](https://github.com/fuzdev/gro/pull/308))

## 0.50.5

- make `gro check` fail on lint warnings
  ([#302](https://github.com/fuzdev/gro/pull/302))
- pass through args in `gro lint` to `eslint`
  ([#302](https://github.com/fuzdev/gro/pull/302))

## 0.50.4

- run `eslint` in `gro check` if it's available
  ([#301](https://github.com/fuzdev/gro/pull/301))

## 0.50.3

- fix default config to build types only for production
  ([#300](https://github.com/fuzdev/gro/pull/300))

## 0.50.2

- add `.schema.` files to system build
  ([#299](https://github.com/fuzdev/gro/pull/299))

## 0.50.1

- add `gro gen` support for `.schema.` files with automatically generated types
  ([#298](https://github.com/fuzdev/gro/pull/298))

## 0.50.0

- **break**: upgrade `@feltjs/felt-ui@0.18.0`
  ([#297](https://github.com/fuzdev/gro/pull/297))

## 0.49.0

- **break**: remove `svelte-check` as a dependency,
  but still call it in `gro typecheck` if installed
  ([#296](https://github.com/fuzdev/gro/pull/296))

## 0.48.0

- **break**: remove Rollup and its plugins as a dependency, and use esbuild for bundling instead;
  this changes the Node library adapter interface to use `mapBundleOptions`
  and removes the Rollup mapping functions
  ([#295](https://github.com/fuzdev/gro/pull/295))

## 0.47.5

- mock SvelteKit imports like `'$app/navigation'` for tests
  ([#294](https://github.com/fuzdev/gro/pull/294))

## 0.47.4

- fix 404 page for GitHub pages with SvelteKit adapter
  ([#293](https://github.com/fuzdev/gro/pull/293))

## 0.47.3

- make the `throttle` cache key optional
  ([#290](https://github.com/fuzdev/gro/pull/290))
- attempt to fix deps broken by [#286](https://github.com/fuzdev/gro/pull/286)
  ([#291](https://github.com/fuzdev/gro/pull/291))

## 0.47.2

- fix bug with the `throttle` `delay` option
  ([#289](https://github.com/fuzdev/gro/pull/289))

## 0.47.1

- fix `svelte-check` to scope to `src/`
  ([#273](https://github.com/fuzdev/gro/pull/273))
- fix writing source meta concurrently
  ([#288](https://github.com/fuzdev/gro/pull/288))
- add `util/throttle.ts`
  ([#288](https://github.com/fuzdev/gro/pull/288))

## 0.47.0

- **break**: update deps
  ([#286](https://github.com/fuzdev/gro/pull/286))

## 0.46.0

- **break**: change task `dev` property to `production`
  ([#284](https://github.com/fuzdev/gro/pull/284))
- fix `process.env.NODE_ENV` for production tasks
  ([#284](https://github.com/fuzdev/gro/pull/284),
  [#287](https://github.com/fuzdev/gro/pull/287))

## 0.45.2

- clean dist for production builds
  ([#285](https://github.com/fuzdev/gro/pull/285))

## 0.45.1

- fix peer dependency versions
  ([#282](https://github.com/fuzdev/gro/pull/282))

## 0.45.0

- **break**: remove frontend build support in favor of SvelteKit
  ([#281](https://github.com/fuzdev/gro/pull/281))

## 0.44.3

- process `.js` files with the esbuild builder
  ([#280](https://github.com/fuzdev/gro/pull/280))

## 0.44.2

- add optional `paths` to `Filer` and improve its tests
  ([#276](https://github.com/fuzdev/gro/pull/276))
- make `gro test` ignore sourcemap files by default so patterns don't need `.js$`
  ([#277](https://github.com/fuzdev/gro/pull/277))
- make `gro gen` build before running
  ([#279](https://github.com/fuzdev/gro/pull/279))

## 0.44.1

- change default config to not run the api server during build
  ([#275](https://github.com/fuzdev/gro/pull/275))

## 0.44.0

- **break**: upgrade `@feltjs/felt-ui@0.13.0` and make it a peer dependency
  ([#274](https://github.com/fuzdev/gro/pull/274))

## 0.43.0

- **break**: upgrade `@feltjs/felt-ui@0.12.0` and `rollup@2.57.0`
  ([#272](https://github.com/fuzdev/gro/pull/272))

## 0.42.0

- **break**: add `svelte-check` and typecheck Svelte files in `gro typecheck` and `gro check`
  ([#271](https://github.com/fuzdev/gro/pull/271))

## 0.41.1

- support js imports
  ([#270](https://github.com/fuzdev/gro/pull/270))

## 0.41.0

- **break**: update deps and remove most peer deps
  ([#269](https://github.com/fuzdev/gro/pull/269))
- make `gro deploy` safer by excluding branches `'main'` and `'master'` unless `--force`
  ([#268](https://github.com/fuzdev/gro/pull/268))

## 0.40.0

- rename to `camelCase` from `snake_case`
  ([#267](https://github.com/fuzdev/gro/pull/267))

## 0.39.1

- fix dev server plugin defaults to not load for prod builds
  ([#265](https://github.com/fuzdev/gro/pull/265))

## 0.39.0

- **break**: rename to `PascalCase` from `ProperSnakeCase`
  ([#263](https://github.com/fuzdev/gro/pull/263),
  [#264](https://github.com/fuzdev/gro/pull/264))

## 0.38.0

- **break**: require Node >=16.6.0
  ([#262](https://github.com/fuzdev/gro/pull/262))

## 0.37.0

- **break**: remove `main_test` config option and behavior
  ([#261](https://github.com/fuzdev/gro/pull/261))

## 0.36.1

- add some convenience peer dependencies like `@types/source-map-support` --
  is this a good idea?
  ([#260](https://github.com/fuzdev/gro/pull/260))

## 0.36.0

- **break**: fix test sourcemaps by adding
  [`GroConfig` option `main_test`](src/docs/config.md#main_test),
  which initializes projects with a conventional `lib/main.test.ts`
  for installing sourcemaps and other global test concerns (update: reverted in 0.37.0)
  ([#259](https://github.com/fuzdev/gro/pull/259))
- add some peer deps
  ([#259](https://github.com/fuzdev/gro/pull/259))

## 0.35.0

- **break**: remove dev task event `dev.create_server` and add `dev.create_context`
  ([#258](https://github.com/fuzdev/gro/pull/258))
- make the dev server a plugin
  ([#258](https://github.com/fuzdev/gro/pull/258))

## 0.34.3

- clean during `gro build` except when invoked by `gro publish` and `gro deploy`
  ([#255](https://github.com/fuzdev/gro/pull/255))

## 0.34.2

- forward args to `svelte-kit dev` and `svelte-kit build`
  ([#254](https://github.com/fuzdev/gro/pull/254))
- improve type matcher regexp
  ([#253](https://github.com/fuzdev/gro/pull/253))

## 0.34.1

- fix type publishing
  ([#252](https://github.com/fuzdev/gro/pull/252))

## 0.34.0

- **break**: remove `cjs` and `esm` options from `gro_adapter_library`;
  for now only ESM is supported, to be revisited when we support package exports;
  in the meantime users can fork the adapter for commonjs outputs
  ([#251](https://github.com/fuzdev/gro/pull/251))
- **break**: disallow running some tasks in development: `gro build`, `gro deploy`, `gro publish`
  ([#251](https://github.com/fuzdev/gro/pull/251))
- rename `src/lib/adapt.ts` module and improve docs for `adapt` and `plugin`
  ([#250](https://github.com/fuzdev/gro/pull/250))

## 0.33.1

- fix `gro_adapter_gro_frontend` by prebundling externals only in development
  ([#249](https://github.com/fuzdev/gro/pull/249))
- upgrade `es-module-lexer@0.7.1`
  ([#248](https://github.com/fuzdev/gro/pull/248))

## 0.33.0

- **break**: refactor `postprocess` into builders and delete `Build` and `BuildResult`
  ([#243](https://github.com/fuzdev/gro/pull/243))
- **break**: rename builders and builder util
  ([#244](https://github.com/fuzdev/gro/pull/244))
- **break**: merge `util/path_filter.ts` and `util/file.ts` into `util/filter.ts`,
  rename `IdFilter` from `FileFilter`, and add `IdStatsFilter`
  ([#246](https://github.com/fuzdev/gro/pull/246))
- support JSON imports
  ([#245](https://github.com/fuzdev/gro/pull/245))
- ignore unwanted assets in frontend build
  ([#242](https://github.com/fuzdev/gro/pull/242),
  [#246](https://github.com/fuzdev/gro/pull/246))

## 0.32.1

- change `gro deploy` to infer default `dirname`
  ([#241](https://github.com/fuzdev/gro/pull/241))

## 0.32.0

- **break**: add `gro_adapter_gro_frontend` adapter
  ([#231](https://github.com/fuzdev/gro/pull/231))

## 0.31.0

- **break**: change `gro_adapter_library` option `type` to boolean `bundle`
  ([#239](https://github.com/fuzdev/gro/pull/239))
- support outputting Svelte source files in production builds
  ([#239](https://github.com/fuzdev/gro/pull/239))

## 0.30.3

- fix dynamic import parsing to allow non-interpolated template string literals
  ([#238](https://github.com/fuzdev/gro/pull/238))

## 0.30.2

- fix import parsing to ignore non-literal dynamic imports
  ([#237](https://github.com/fuzdev/gro/pull/237))

## 0.30.1

- fix conversion of absolute specifiers to include `./` if bare
  ([#236](https://github.com/fuzdev/gro/pull/236))
- upgrade to esbuild@0.12.15
  ([#235](https://github.com/fuzdev/gro/pull/235))

## 0.30.0

- **break**: change default server to `src/lib/server/server.ts` from `src/server/server.ts`
  ([#234](https://github.com/fuzdev/gro/pull/234))

## 0.29.0

- **break**: rename plugins, adapters, and builders to `snake_case` from `kebab-case`
  ([#232](https://github.com/fuzdev/gro/pull/232))
- update deps
  ([#233](https://github.com/fuzdev/gro/pull/233))

## 0.28.3

- add Gro frontend support with `gro_adapter_gro_frontend`
  ([#231](https://github.com/fuzdev/gro/pull/231))
- fix buildless builds to handle SvelteKit-only frontend projects
  ([#230](https://github.com/fuzdev/gro/pull/230))

## 0.28.2

- upgrade to `@feltjs/felt-ui@0.3.0`
  ([#229](https://github.com/fuzdev/gro/pull/229))

## 0.28.1

- fix library adapter `package.json` paths
  ([#228](https://github.com/fuzdev/gro/pull/228))

## 0.28.0

- **break**: remove `gro start` task
  ([#223](https://github.com/fuzdev/gro/pull/223))
- add `Plugin`s and `config.plugin` to support SvelteKit and Node servers
  ([#223](https://github.com/fuzdev/gro/pull/223),
  [#224](https://github.com/fuzdev/gro/pull/224))
- implement Node server config and adapter
  ([#223](https://github.com/fuzdev/gro/pull/223))
- implement library adapter
  ([#226](https://github.com/fuzdev/gro/pull/226),
  [#227](https://github.com/fuzdev/gro/pull/227))

## 0.27.3

- fix default library build to include types in production
  ([#222](https://github.com/fuzdev/gro/pull/222))

## 0.27.2

- fix deploy task
  ([#221](https://github.com/fuzdev/gro/pull/221))

## 0.27.1

- support absolute path imports `$lib/` and `src/`
  ([#153](https://github.com/fuzdev/gro/pull/153))
- infer `npm link` in Node library adapter
  ([#218](https://github.com/fuzdev/gro/pull/218))
- fix build config validation and normalization
  ([#220](https://github.com/fuzdev/gro/pull/220))

## 0.27.0

- **break**: convert to `snake_case` from `camelCase`
  ([#210](https://github.com/fuzdev/gro/pull/210))
- **break**: rename `'system'` build from `'node'`
  ([#207](https://github.com/fuzdev/gro/pull/207))
- **break**: add `'config'` build to simplify internals
  ([#207](https://github.com/fuzdev/gro/pull/207),
  [#212](https://github.com/fuzdev/gro/pull/212))
- **break**: build configs now fail to validate if any input path strings do not exist
  ([#207](https://github.com/fuzdev/gro/pull/207))
- **break**: rename `load_config` from `loadGroConfig`
  ([#207](https://github.com/fuzdev/gro/pull/207))
- **break**: change `validate_build_configs` function signature
  ([#207](https://github.com/fuzdev/gro/pull/207))
- **break**: change `gro_adapter_sveltekit_app` output so it composes with others
  ([#207](https://github.com/fuzdev/gro/pull/207))
- **break**: rename the `Task` `summary` property from `description`
  ([#212](https://github.com/fuzdev/gro/pull/212))
- **break**: rename `content` from `contents`
  ([#216](https://github.com/fuzdev/gro/pull/216))
- add `no-watch` arg to `gro dev`
  ([#211](https://github.com/fuzdev/gro/pull/211))
- rename some args in `gro dev` and `gro serve`
  ([#211](https://github.com/fuzdev/gro/pull/211))
- optimize writing source meta to disk
  ([#214](https://github.com/fuzdev/gro/pull/214))
- add `typemap` option to Gro config
  ([#215](https://github.com/fuzdev/gro/pull/215))
- add `types` option to Gro config
  ([#215](https://github.com/fuzdev/gro/pull/215))

## 0.26.2

- support publishing library builds
  ([#209](https://github.com/fuzdev/gro/pull/209))
- fix typemaps for production builds
  ([#209](https://github.com/fuzdev/gro/pull/209))

## 0.26.1

- rename default `'library'` build from `'lib'`
  ([#208](https://github.com/fuzdev/gro/pull/208))

## 0.26.0

- **break**: move util to `@feltjs/felt-ui` and add it as a dependency
  ([#206](https://github.com/fuzdev/gro/pull/206))

## 0.25.2

- properly detect unclean git state for `gro deploy`
  ([#205](https://github.com/fuzdev/gro/pull/205))

## 0.25.1

- add `.nojekyll` support to frontend adapters for GitHub Pages compatibility
  ([#204](https://github.com/fuzdev/gro/pull/204))

## 0.25.0

- **break**: upgrade to latest SvelteKit, changing the dir `.svelte` to `.svelte-kit`
  ([#202](https://github.com/fuzdev/gro/pull/202))
- add SvelteKit app adapter
  ([#193](https://github.com/fuzdev/gro/pull/193))
- fix `gro deploy`
  ([#193](https://github.com/fuzdev/gro/pull/193))

## 0.24.1

- separate source meta for dev and prod
  ([#201](https://github.com/fuzdev/gro/pull/201))

## 0.24.0

- **break**: extend config with detected defaults
  ([#199](https://github.com/fuzdev/gro/pull/199))
- improve `gro publish` errors and suport restricted packages
  ([#199](https://github.com/fuzdev/gro/pull/199))

## 0.23.7

- fix `gro publish` arg forwarding to `npm version`
  ([#200](https://github.com/fuzdev/gro/pull/200))
- fix `gro publish` to initialize scoped packages
  ([#200](https://github.com/fuzdev/gro/pull/200))

## 0.23.6

- tweak publish steps to handle failure better

## 0.23.5

- tweak publishing errors

## 0.23.4

- fix typemap source path
  ([#198](https://github.com/fuzdev/gro/pull/198))
- improve publishing changelog UX
  ([#197](https://github.com/fuzdev/gro/pull/197))

## 0.23.3

- generate types for bundled production builds
  ([#196](https://github.com/fuzdev/gro/pull/196))

## 0.23.2

- generate types for production builds
  ([#194](https://github.com/fuzdev/gro/pull/194),
  [#195](https://github.com/fuzdev/gro/pull/195))

## 0.23.1

- fix arg forwarding
  ([#191](https://github.com/fuzdev/gro/pull/191),
  [#192](https://github.com/fuzdev/gro/pull/192))
- fix `gro test` in production, also fixing `gro publish`
  ([#192](https://github.com/fuzdev/gro/pull/192))

## 0.23.0

- **break**: rename `gro publish` from `gro version` and improve its safety
  ([#189](https://github.com/fuzdev/gro/pull/189))
- make `config.builds` optional and accept non-array values
  ([#189](https://github.com/fuzdev/gro/pull/189))
- document more about `adapt`
  ([#189](https://github.com/fuzdev/gro/pull/189))

## 0.22.0

- **break**: redesign `gro publish` and `gro deploy`
  ([#187](https://github.com/fuzdev/gro/pull/187))
- **break**: add [`Adapter` system](/src/docs/adapt.md) and
  [Node library adapter](/src/lib/gro_adapter_library.ts)
  ([#187](https://github.com/fuzdev/gro/pull/187))
- **break**: add a default `"node"` build named `"node"` if one is not defined
  ([#187](https://github.com/fuzdev/gro/pull/187))
- **break**: rename `toObtainable` from `createObtainable`
  ([#187](https://github.com/fuzdev/gro/pull/187))
- **break**: rename `Filesystem.write_file` from `outputFile`
  ([#188](https://github.com/fuzdev/gro/pull/188))
- **break**: upgrade to `fs-extra@10.0.0`
  ([#188](https://github.com/fuzdev/gro/pull/188))

## 0.21.6

- hack: add temporary support for extensionless import paths to internal modules
  ([#186](https://github.com/fuzdev/gro/pull/186))

## 0.21.5

- export config types and helpers from root
  ([#185](https://github.com/fuzdev/gro/pull/185))

## 0.21.4

- export `UnreachableError` and time util from root
  ([#184](https://github.com/fuzdev/gro/pull/184))

## 0.21.3

- force push on `gro deploy`
  ([#183](https://github.com/fuzdev/gro/pull/183))

## 0.21.2

- ignore error on failed `git pull` during `gro deploy`
  ([#182](https://github.com/fuzdev/gro/pull/182))

## 0.21.1

- change `gro gen` to handle failed formatting gracefully
  ([#181](https://github.com/fuzdev/gro/pull/181))

## 0.21.0

- **break**: change `gro clean` args to longhand and
  add option `--git` to prune dead branches
  ([#180](https://github.com/fuzdev/gro/pull/180))
- fix `gro build` to copy files to `dist/` with `src/lib/build/dist.ts` helper `copy_dist`
  ([#179](https://github.com/fuzdev/gro/pull/179))

## 0.20.4

- fix `gro deploy` to first pull the remote deploy branch
  ([#178](https://github.com/fuzdev/gro/pull/178))

## 0.20.3

- fix production builds
  ([#177](https://github.com/fuzdev/gro/pull/177))

## 0.20.2

- refactor Gro's production build
  ([#176](https://github.com/fuzdev/gro/pull/176))

## 0.20.1

- upgrade to npm 7 and its v2 lockfile
  ([#174](https://github.com/fuzdev/gro/pull/174),
  [#175](https://github.com/fuzdev/gro/pull/175))

## 0.20.0

- **break**: rework the `Filesystem` interfaces
  ([#173](https://github.com/fuzdev/gro/pull/173))
  - export a `fs` instance from each `Filesystem` implementation
    and do not export individual functions
  - rename `pathExists` to `exists`
  - remove `readJson`
- add abstract class `Fs` and implement `MemoryFs`
  to complement the `fs-extra` implementation at `src/lib/node.ts`
  ([#173](https://github.com/fuzdev/gro/pull/173))

## 0.19.0

- **break**: extract the `Filesystem` interface and
  thread it everywhere from `src/lib/invoke.ts` and tests
  ([#171](https://github.com/fuzdev/gro/pull/171))
- **break**: replace `src/lib/gitignore.ts` helper `is_gitignored`
  with `src/lib/path_filter.ts` helper `to_path_filter`
  ([#172](https://github.com/fuzdev/gro/pull/172))

## 0.18.2

- fix `gro start` task to serve static builds to port 3000 like the others
  ([#170](https://github.com/fuzdev/gro/pull/170))

## 0.18.1

- fix `gro start` task to work with SvelteKit and the Node server if detected
  ([#169](https://github.com/fuzdev/gro/pull/169))

## 0.18.0

- **break**: change the interface of `gro dev` and `gro build` to support the Node server
  ([#168](https://github.com/fuzdev/gro/pull/168))

## 0.17.1

- fix `gro format` to whitelist files off root when formatting `src/`
  ([#166](https://github.com/fuzdev/gro/pull/166))
- fix `gro test` to gracefully handle projects with no Gro build outputs
  ([#167](https://github.com/fuzdev/gro/pull/167))
- run `gro check` before building in `gro version`
  ([#167](https://github.com/fuzdev/gro/pull/167))

## 0.17.0

- **break**: rename `src/lib/equal.ts` module from `deepEqual.ts`
  ([#162](https://github.com/fuzdev/gro/pull/162))
- **break**: rename `GroConfigPartial` from `PartialGroConfig`
  and `BuildConfigPartial` from `PartialBuild_Config`
  ([#164](https://github.com/fuzdev/gro/pull/164))
- make serve task work for production SvelteKit builds
  ([#163](https://github.com/fuzdev/gro/pull/163))
- add `src/lib/gitignore.ts` with `is_gitignored` and `load_gitignore_filter`
  ([#165](https://github.com/fuzdev/gro/pull/165))
- add helper `to_sveltekit_base_path` to `src/lib/build/sveltekit_helpers.ts`
  ([#163](https://github.com/fuzdev/gro/pull/163))
- default to some environment variables
  for undefined Gro config properties:
  `GRO_HOST`, `GRO_PORT`, `GRO_LOG_LEVEL`
  ([#162](https://github.com/fuzdev/gro/pull/162))
- export the logger API from root and fix it
  ([#162](https://github.com/fuzdev/gro/pull/162))

## 0.16.0

- **break**: rename some paths constants for consistency
  ([#161](https://github.com/fuzdev/gro/pull/161))
- patch SvelteKit bug with duplicate build directories
  ([#160](https://github.com/fuzdev/gro/pull/160))
- add [contributing.md🌄](./contributing.md)
  ([#108](https://github.com/fuzdev/gro/pull/108))

## 0.15.0

- **break**: make `src/lib/build.task.ts`, `src/deploy.task.ts`,
  and `src/lib/start.task.ts` work with SvelteKit
  ([#157](https://github.com/fuzdev/gro/pull/157),
  [#159](https://github.com/fuzdev/gro/pull/159))
  - add flag `gro deploy --clean` to reset deployment state
  - add flag `--branch` to both tasks, default to `main`
  - default to the `deploy` branch instead of `gh-pages`
- **break**: rename `to_env_string` and `to_env_number` from `stringFromEnv` and `numberFromEnv`
  ([#158](https://github.com/fuzdev/gro/pull/158))
- add helper `read_dir` to `src/lib/node.ts`
  ([#159](https://github.com/fuzdev/gro/pull/159))

## 0.14.0

- **break**: rename `src/lib/node.ts` from `src/lib/nodeFs.ts`
  ([#154](https://github.com/fuzdev/gro/pull/154))
- **break**: rename `src/lib/clean.ts` from `src/lib/clean.ts`
  ([#155](https://github.com/fuzdev/gro/pull/155))
- **break**: rename `to_array` from `ensureArray`
  ([#117](https://github.com/fuzdev/gro/pull/117))
- upgrade to `svelte@3.37.0`
  ([#102](https://github.com/fuzdev/gro/pull/102))
- fix `dist/` build
  ([#156](https://github.com/fuzdev/gro/pull/156))
- export many more things from root: `import {/* !!! */} from '@fuzdev/gro';`
  ([#117](https://github.com/fuzdev/gro/pull/117))
- improve logging readability
  ([#152](https://github.com/fuzdev/gro/pull/152))

## 0.13.0

- **break**: require Node >=14.16.0
  ([#150](https://github.com/fuzdev/gro/pull/150))
- fix false positive Node server detection in default config
  ([#151](https://github.com/fuzdev/gro/pull/151))
- add `get_mime_types` and `get_extensions` returning iterators to `src/lib/mime.ts`
  ([#149](https://github.com/fuzdev/gro/pull/149))
- improve default asset paths to use registered mime types
  ([#149](https://github.com/fuzdev/gro/pull/149))

## 0.12.1

- fix swapped Node server ports
  ([#148](https://github.com/fuzdev/gro/pull/148))

## 0.12.0

- **break**: output builds to `dist/` mirroring the source tree as much as possible
  ([#147](https://github.com/fuzdev/gro/pull/147))
- **break**: rename some things around the Node server
  ([#147](https://github.com/fuzdev/gro/pull/147))
- add `gro start` as an alias for `npm start`
  ([#147](https://github.com/fuzdev/gro/pull/147))
- integrate the default Gro Node server with SvelteKit and Gro's build task
  ([#145](https://github.com/fuzdev/gro/pull/145))
- add task `gro server` to support the default Node server use case in SvelteKit
  ([#145](https://github.com/fuzdev/gro/pull/145))
- remove the `gro dist` task; it's now part of `gro build`
  ([#146](https://github.com/fuzdev/gro/pull/146))

## 0.11.3

- add `events` to `TaskContext` and its generic type to `Task`,
  so tasks can communicate with each other using a normal Node `EventEmitter`
  ([#143](https://github.com/fuzdev/gro/pull/143))
  - events aren't great for everything;
    this PR also documents a value mapping pattern convention for tasks in `src/lib/README.md`
- `gro build` now correctly builds only `BuildConfig`s that have `dist: true`,
  allowing users to customize the `dist/` output in each `gro build` via `gro.config.ts`
  ([#144](https://github.com/fuzdev/gro/pull/144))

## 0.11.2

- add a generic parameter to `Task` to type its `TaskArgs`
  ([#142](https://github.com/fuzdev/gro/pull/142))

## 0.11.1

- track and clean up child processes in `src/lib/process.ts` helpers
  and expose the functionality to users as `registerGlobalSpawn`
  ([#141](https://github.com/fuzdev/gro/pull/141))
- add a confirmation prompt to `gro version`
  with version validations between `changelog.md` and `package.json`
  ([#140](https://github.com/fuzdev/gro/pull/140))

## 0.11.0

- **break**: update dependencies
  ([#139](https://github.com/fuzdev/gro/pull/139))

## 0.10.1

- add the `Filer` option `filter` with type `PathFilter`
  and ignore directories like `.git` by default
  ([#138](https://github.com/fuzdev/gro/pull/138))

## 0.10.0

- **break**: change `gro.config.ts` to export a `config` identifer instead of `default`
  ([#137](https://github.com/fuzdev/gro/pull/137))

## 0.9.5

- set `process.env.NODE_ENV` when running tasks with explicit `dev` values
  ([#136](https://github.com/fuzdev/gro/pull/136))
- remove `import.meta.-env.DEV` support for now despite SvelteKit alignment
  ([#136](https://github.com/fuzdev/gro/pull/136))

## 0.9.4

- forward the optional `dev` arg through the task invocation tree via `invoke_task` and `run_task`
  ([#135](https://github.com/fuzdev/gro/pull/135))

## 0.9.3

- add the optional `dev` property to `Task` definitions to fix the inherited context
  ([#134](https://github.com/fuzdev/gro/pull/134))

## 0.9.2

- fix `src/lib/build.task.ts` ([#133](https://github.com/fuzdev/gro/pull/133)):
  - forward dev arg to esbuild options builder
  - fix return values of rollup plugins to respect sourcemaps

## 0.9.1

- fix `src/lib/build.task.ts` to correctly use `sourcemap` and `target` Gro config options
  ([#132](https://github.com/fuzdev/gro/pull/132))
- turn sourcemaps off by default in production
  ([#132](https://github.com/fuzdev/gro/pull/132))

## 0.9.0

- **break**: separate the default server and primary Node builds
  in `src/lib/gro.config.default.ts`
  ([#131](https://github.com/fuzdev/gro/pull/131))
- **break**: rename `src/lib/toObtainable.ts` to `src/lib/obtainable.ts` to fit convention
  ([#131](https://github.com/fuzdev/gro/pull/131))
- add server auto-restart to `src/lib/dev.task.ts`
  ([#129](https://github.com/fuzdev/gro/pull/129))
- improve the [clean task](https://github.com/fuzdev/gro/blob/main/src/lib/clean.task.ts)
  ([#130](https://github.com/fuzdev/gro/pull/130))
  - running `gro clean` with no options behaves the same, deleting `/.gro/` and `/dist/`
  - `gro clean` now accepts a number of options:
    - `-s`: delete `/.svelte/`
    - `-n`: delete `/node_modules/`
    - `-B`: preserve `/.gro/`, the Gro build directory
    - `-D`: preserve `/dist/`

## 0.8.4

- add `src/lib/version.task.ts` to automate versioning and publishing
  ([#127](https://github.com/fuzdev/gro/pull/127))
- change `src/lib/build.task.ts` to work internally for Gro
  ([#128](https://github.com/fuzdev/gro/pull/128))

## 0.8.3

- change type deps exposed to users to regular dependencies
  ([#126](https://github.com/fuzdev/gro/pull/126))

## 0.8.2

- change `Filer` to extend `EventEmitter` and emit a `'build'` event
  ([#125](https://github.com/fuzdev/gro/pull/125))

## 0.8.1

- fix build not filtering out `null` inputs
  ([#124](https://github.com/fuzdev/gro/pull/124))

## 0.8.0

- **break**: redesign prod build task `src/lib/build.task.ts`
  and remove support for CLI build inputs in favor of config
  ([#123](https://github.com/fuzdev/gro/pull/123))
- internal rename of `src/globalTypes.ts` to `src/globals.d.ts`
  now that they only declare module types
  ([#120](https://github.com/fuzdev/gro/pull/120))

## 0.7.2

- gracefully handle deprecated Gro frontends
  ([#118](https://github.com/fuzdev/gro/pull/118))
- detect default server build at `src/server/server.ts`
  ([#119](https://github.com/fuzdev/gro/pull/119))

## 0.7.1

- rename `src/types.ts` to `src/lib/types.ts`
  ([#115](https://github.com/fuzdev/gro/pull/115))
- add `unwrap` helper to `src/lib/types.ts`
  ([#116](https://github.com/fuzdev/gro/pull/116))

## 0.7.0

- **break**: change global types to root exports
  ([#114](https://github.com/fuzdev/gro/pull/114))

## 0.6.5

- improve the error message when a build config input is missing
  ([#113](https://github.com/fuzdev/gro/pull/113))

## 0.6.4

- add `args` hooks to `src/lib/dev.task.ts`
  ([#112](https://github.com/fuzdev/gro/pull/112))

## 0.6.3

- fix import path
  ([#111](https://github.com/fuzdev/gro/pull/111))
- restrict the dev server to development usage
  ([#107](https://github.com/fuzdev/gro/pull/107))

## 0.6.2

- allow deleting input files
  ([#105](https://github.com/fuzdev/gro/pull/105))

## 0.6.1

- temporarily pin `esinstall` version to fix a breaking regression

## 0.6.0

- replace Gro's internal testing library `oki` with
  [`uvu`](https://github.com/lukeed/uvu)
  ([#103](https://github.com/fuzdev/gro/pull/103))
- add http2 and https support to the dev server
  ([#104](https://github.com/fuzdev/gro/pull/104))

## 0.5.0

- change the `build/` directory to `.gro/` and support multiple builds
  ([#59](https://github.com/fuzdev/gro/pull/59))
- add support for a config file at `gro.config.ts` for custom builds
  ([#67](https://github.com/fuzdev/gro/pull/67),
  [#68](https://github.com/fuzdev/gro/pull/68),
  [#82](https://github.com/fuzdev/gro/pull/82),
  [#83](https://github.com/fuzdev/gro/pull/83),
  [#95](https://github.com/fuzdev/gro/pull/95))
- add `Filer` to replace `CachingCompiler` with additional filesystem capabilities
  ([#54](https://github.com/fuzdev/gro/pull/54),
  [#55](https://github.com/fuzdev/gro/pull/55),
  [#58](https://github.com/fuzdev/gro/pull/58),
  [#60](https://github.com/fuzdev/gro/pull/60),
  [#62](https://github.com/fuzdev/gro/pull/62),
  [#63](https://github.com/fuzdev/gro/pull/63),
  [#94](https://github.com/fuzdev/gro/pull/94),
  [#98](https://github.com/fuzdev/gro/pull/98),
  [#99](https://github.com/fuzdev/gro/pull/99),
  [#100](https://github.com/fuzdev/gro/pull/100),
  [#101](https://github.com/fuzdev/gro/pull/101))
- add Svelte compilation to the unbundled compilation strategies
  ([#52](https://github.com/fuzdev/gro/pull/52),
  [#56](https://github.com/fuzdev/gro/pull/56),
  [#65](https://github.com/fuzdev/gro/pull/65),
  [#66](https://github.com/fuzdev/gro/pull/66))
- bundle external modules for the browser
  ([#61](https://github.com/fuzdev/gro/pull/61),
  [#71](https://github.com/fuzdev/gro/pull/71),
  [#76](https://github.com/fuzdev/gro/pull/76),
  [#81](https://github.com/fuzdev/gro/pull/81),
  [#88](https://github.com/fuzdev/gro/pull/88),
  [#89](https://github.com/fuzdev/gro/pull/89))
- replace swc with esbuild
  ([#92](https://github.com/fuzdev/gro/pull/92))
- make `createBuilder` pluggable allowing users to provide a compiler for each file
  ([#57](https://github.com/fuzdev/gro/pull/57))
- rename `compiler` to `builder`
  ([#70](https://github.com/fuzdev/gro/pull/70))
- replace deep equality helpers with `dequal`
  ([#73](https://github.com/fuzdev/gro/pull/73))
- add a basic client to view project data
  ([#86](https://github.com/fuzdev/gro/pull/86),
  [#87](https://github.com/fuzdev/gro/pull/87),
  [#90](https://github.com/fuzdev/gro/pull/90))
- move terminal color module to src/lib/util
  ([#93](https://github.com/fuzdev/gro/pull/93))
- add server caching
  ([#77](https://github.com/fuzdev/gro/pull/77))

## 0.4.0

- add `swc` dependency along with a Rollup plugin and Svelte preprocessor
  ([#45](https://github.com/fuzdev/gro/pull/45))
- add the `compile` task and use `swc` for non-watchmode builds
  ([#46](https://github.com/fuzdev/gro/pull/46))
- add `CachingCompiler` which uses `swc` to replace `tsc` watchmode
  ([#51](https://github.com/fuzdev/gro/pull/51))
- add stop function return value to `Timings#start`
  ([#47](https://github.com/fuzdev/gro/pull/47))
- rename identifiers from "ext" to "extension" to follow newer convention
  ([#48](https://github.com/fuzdev/gro/pull/48))
- convert `AssertionOperator` from an enum to a union of string types
  ([#49](https://github.com/fuzdev/gro/pull/49))
- rename `AsyncState` to `AsyncStatus` and convert it from an enum to a union of string types
  ([#50](https://github.com/fuzdev/gro/pull/50))

## 0.3.0

- handle build errors in the deploy task and add the `--dry` deploy flag
  ([#42](https://github.com/fuzdev/gro/pull/42))
- upgrade dependencies
  ([#43](https://github.com/fuzdev/gro/pull/43),
  [#44](https://github.com/fuzdev/gro/pull/44))

## 0.2.12

- fix log message when listing all tasks
  ([#41](https://github.com/fuzdev/gro/pull/41))

## 0.2.11

- change the deploy task to delete `dist/` when done to avoid git worktree issues
  ([#40](https://github.com/fuzdev/gro/pull/40))

## 0.2.10

- add a default `gro deploy` task for GitHub pages
  ([#39](https://github.com/fuzdev/gro/pull/39))
- run the clean task at the beginning of the check task
  ([#37](https://github.com/fuzdev/gro/pull/37))

## 0.2.9

- sort CSS builds to make output deterministic
  ([#36](https://github.com/fuzdev/gro/pull/36))

## 0.2.8

- make Rollup build extensible
  ([#35](https://github.com/fuzdev/gro/pull/35))
- upgrade peer dependencies
  ([#34](https://github.com/fuzdev/gro/pull/34))

## 0.2.7

- enable sourcemaps for build in development mode
  ([#33](https://github.com/fuzdev/gro/pull/33))

## 0.2.6

- add `uuid` utilities
  ([#31](https://github.com/fuzdev/gro/pull/31))

## 0.2.5

- add `randomFloat` utility
  ([#30](https://github.com/fuzdev/gro/pull/30))

## 0.2.4

- add `Result` type helper to `src/globalTypes.ts`
  ([#29](https://github.com/fuzdev/gro/pull/29))

## 0.2.3

- fix external module type declarations by merging
  `src/lib/globalTypes.d.ts` into `src/globalTypes.ts`
  ([#28](https://github.com/fuzdev/gro/pull/28))

## 0.2.2

- export `kleur/colors` from `src/lib/terminal.js`
  ([#27](https://github.com/fuzdev/gro/pull/27))

## 0.2.1

- add type helpers `Branded` and `Flavored` for nominal-ish typing
  ([#23](https://github.com/fuzdev/gro/pull/23))

## 0.2.0

- **breaking:** upgrade `kleur` dep and remove color wrappers
  ([#26](https://github.com/fuzdev/gro/pull/26))

## 0.1.14

- correctly fix `.js` module resolution where
  [#24](https://github.com/fuzdev/gro/pull/24) failed
  ([#25](https://github.com/fuzdev/gro/pull/25))

## 0.1.13

- change assertions `t.is` and `t.equal` to use a shared generic type for extra safety
  ([#22](https://github.com/fuzdev/gro/pull/22))
- fix `.js` module resolution in the Rollup TypeScript plugin
  ([#24](https://github.com/fuzdev/gro/pull/24))

## 0.1.12

- add the `invoke_task` helper for task composition
  ([#20](https://github.com/fuzdev/gro/pull/20))
- add CLI flags to print the Gro version with `--version` or `-v`
  ([#21](https://github.com/fuzdev/gro/pull/21))

## 0.1.11

- fix `terser` import
- export `Unobtain` type from `util/obtainable.ts`

## 0.1.10

- add async `rejects` assertion
  ([#19](https://github.com/fuzdev/gro/pull/19))
- change the check task to run tests only if some exist
  ([#18](https://github.com/fuzdev/gro/pull/18))

## 0.1.9

- actually fix unbuilt project detection when invoking builtin Gro tasks
  ([#17](https://github.com/fuzdev/gro/pull/17))

## 0.1.8

- fix unbuilt project detection when invoking builtin Gro tasks
  ([#16](https://github.com/fuzdev/gro/pull/16))

## 0.1.7

- compile TypeScript if an invoked task cannot be found in `build/`
  ([#12](https://github.com/fuzdev/gro/pull/12))
- change the check task to look for stale generated files only if the project contains gen files
  ([#13](https://github.com/fuzdev/gro/pull/13))
- format files in the root directory, not just `src/`
  ([#15](https://github.com/fuzdev/gro/pull/15))

## 0.1.6

- change `gro clean` to delete directories instead of emptying them
  ([#11](https://github.com/fuzdev/gro/pull/11))

## 0.1.5

- add `gro format` and `gro format --check` and format generated code
  ([#8](https://github.com/fuzdev/gro/pull/8))
- add `prettier` and `prettier-plugin-svelte` as peer dependencies and upgrade to Prettier 2
  ([#8](https://github.com/fuzdev/gro/pull/8))

## 0.1.4

- ensure the project has been built when invoking tasks
  ([#5](https://github.com/fuzdev/gro/pull/5))

## 0.1.3

- upgrade TypeScript minor version
- rename `util/random.ts` functions, expanding "rand" prefix to "random"

## 0.1.2

- upgrade TypeScript dep
- add `util/obtainable.ts` for decoupled lifecycle management

## 0.1.1

- add `util/watch_dir.ts` for low level filesystem watching
- expose `remove` and `ensure_dir` in `util/node.ts`

## 0.1.0

- plant in the ground
