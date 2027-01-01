# publish

Here's how to publish a new version of a repo with Gro, including for Gro itself.

## svelte-package

Gro uses SvelteKit's [`@sveltejs/package`](https://svelte.dev/docs/kit/packaging)
with the task `gro publish` to publish packages to npm.
Gro's default config enables [`@fuzdev/gro/gro_plugin_sveltekit_library.ts`](../lib/gro_plugin_sveltekit_library.ts)
if it detects `@sveltejs/package` ([the full rule](gro_plugin_sveltekit_library.md#detection)).

```bash
# enable `gro publish` to publish to npm:
npm i -D @sveltejs/package # enables `@fuzdev/gro/gro_plugin_sveltekit_library.ts`
gro sync # updates package.json "exports"
git commit -am "..."
# `gro publish` calls `svelte-package`
```

## login to npm

```bash
npm whoami # check if you're logged in

# not logged in?
npm login # and follow the instructions
```

> more about [`npm login`](https://docs.npmjs.com/v6/commands/npm-adduser)

## using changesets

The `gro publish` task ([its body](https://github.com/fuzdev/gro/blob/main/src/lib/internal/publish_task_run.ts))
integrates with [Changesets](https://github.com/changesets/changesets)
to publish packages to [npm](https://npmjs.com/). Internally the task calls both
[`changeset version`](https://github.com/changesets/changesets/blob/main/packages/README.md#version)
and
[`changeset publish`](https://github.com/changesets/changesets/blob/main/packages/README.md#publish).

Gro does not include Changesets as a dependency.
Install it globally or local to your repo
(I prefer global, it's not a light dependency):

```bash
npm i -g @changesets/cli # install globally
npm i -D @changesets/cli # or install local to your repo
```

To [init Changesets](https://github.com/changesets/changesets/blob/main/packages/README.md#init)
in a repo or [add](https://github.com/changesets/changesets/blob/main/packages/README.md#add)
a changeset to an already-inited repo, use `gro changeset`:

```bash
gro changeset # inits if needed and prompts for a changeset
gro changeset "message" # inits if needed and writes a changeset, a patch unless `--minor` or `--major`
gro changeset --help # view the args docs

# `gro changeset` is equivalent to:
changeset init # if needed -- prefix with `npx ` if installed only locally
gro sync --install # without --install right after an init that installed the changelog package
changeset # with a message, `changeset add --message=<message> --patch=<package>`
```

A message needs Changesets 3 or later, and the prompt runs on any version.
Gro runs no git either way, on a first run too,
so staging, committing, and pushing what it wrote is up to you.

After initing, optionally configure and install a custom changelog package
in the `"changelog"` property of the newly created `.changeset/config.json`:

```diff
# .changeset/config.json
- "changelog": "@changesets/changelog",
+ "changelog": "@changesets/changelog-git",
```

```bash
npm i -D @changesets/changelog-git  # a minimal package that requires no GitHub auth
```

Gro inits `"access"` based on the package.json `"private": true` value.
To manually configure the `access` property:

```diff
# .changeset/config.json
- "access": "public",
+ "access": "restricted",
```

See [the Changesets docs](https://github.com/changesets/changesets) for more.

## GitHub API setup

Changelogs are generated with Changesets and need a GitHub repo.
Gro starts from the output of `@changesets/changelog-git` and links commit hashes and PRs.
Unlike `@changesets/changelog-github`, it needs no token for public repos.

Gro reads a [GitHub token](https://github.com/settings/tokens) from `SECRET_GITHUB_API_TOKEN`:
in the environment, then the project's `.env`, then the parent directory's `.env`, so one token can serve a whole workspace.
Only this key is read from the parent's file.
For public repos the token is optional and needs no permissions, and private repos need one that can read them.
Prefer the narrowest one that works.

You'll get a warning if the token is unavailable, but for light usage you won't hit rate limits.

## `gro publish`

The publish task bumps the version, commits the release, builds the project,
publishes to npm, which tags the release commit, and then pushes the commit and tag.

Ensure `"dist"` is in the `"files"` property of `package.json`:

```json
"files": [
  "dist"
],
```

Then publish:

```bash
gro publish
gro publish --help # view the options
gro publish -- svelte-package --types # forward options
```

See [the SvelteKit packaging docs](https://svelte.dev/docs/kit/packaging) for more.

With no changesets `gro publish` fails, and with `--optional` it builds and stops,
which is how `gro release` passes over a package with nothing to publish.

Nothing reaches npm until the release is committed and built,
so what a failure leaves behind depends on the step that failed:

- Before the commit, the version bump is uncommitted in the working tree.
  Undo it with `git reset --hard`, and delete the untracked files that leaves, like a first release's `CHANGELOG.md`.
  If the tree already had uncommitted changes, as `--no-pull --no-check` allows, undo the bump by hand,
  because the reset discards those in tracked files too.
- At the build or `changeset publish`, the release commit has no tag yet.
  A common failure is not being logged into npm. (see the instructions above)
  Fix it and run `gro publish` again, which resumes from a release commit whose tag is neither here nor on the remote.
  Or undo it with `git reset --hard HEAD~1`, which restores the changesets.
- At the push, the version is on npm and the commit and tag are local only.
  Resolve the failure and run `git push --follow-tags`.
