# box

> The kernel layer under the runtime's own checks: what Landlock, seccomp, and namespaces each hold and can't,
> the box a run starts in, the narrower one each tool runs in inside it, this machine's trust of the directories outside a project a box reads, the terminal as a channel, and resource limits

> **status**: these boxes are built, all on Linux:
>
> - `gro eval`'s own ([eval](eval.md#the-box)).
> - The run's box, which every command of Gro's that gro runs and every `gro run` but `-A` starts in
>   ([below](#what-a-commands-box-admits), [`gro run`](#gro-run)).
> - A narrower box for each tool a run starts ([below](#a-box-for-each-tool)).
> - The [network helper](glossary.md#network-helper)'s, for a run granted a host ([below](#network)).
>
> What isn't built, the read-deny overlay among it, is under [designed](#designed).
> [status](status.md) has what's built across the runtime's docs.

The runtime checks authority twice:

- **Its own checks** are fine-grained: a file carved out of a tree, a hostname, an environment variable by name.
- **The kernel's** are coarse: directory hierarchies, TCP ports, syscall numbers.

The kernel layer is a coarser form of the grant set, installed under the runtime's checks and never in place of them.
An op-check bug, an engine escape, or a spawned tool lands in it.

The box keeps the user's uid, with no second account behind it.
So a gap in its rules reaches whatever the user can, and reading one credential file is a full escape.

The sections up to [case by case](#case-by-case) say what the box holds and what it leaves.
That section has each rule's cases, and [designed](#designed) has what isn't built and what's undecided.

## What Landlock holds

Landlock restricts the thread that installs its rules, and every process that thread starts. The rules are never widened.

A filesystem rule grants rights beneath a directory the process has opened, so what it covers is a hierarchy.
The kernel resolves each path the process opens, and the target's place in the tree is what counts.
So a symlink inside a granted hierarchy that points outside it is refused.

What Landlock can't do shapes the rest of the design:

- **It only adds.** There's no deny rule, so `.git` or `node_modules` can't be carved out of a granted project root.
  The run's box grants the writable subtrees one by one instead ([below](#writes-on-the-project)).
- **Metadata stays readable everywhere**: `stat`, a symlink's target, and so whether a path exists.
  An inotify watch also tells the names of entries made, changed, and removed in any directory the user can reach, one the box can't list among them.
- **A hard link is the file.** A link made outside the box, by a dependency's install script or an unconfined phase, can sit inside a granted hierarchy.
  It reads like any other file under whatever name it has, and is written like one where the rules write.
  So a deny by name (`.env*`, credential files) can't see it.
  A confined process can't link in a file from a hierarchy its rules don't let it write, since linking needs the `Refer` right on both sides.
- **Its network rules are TCP ports**, bind and connect, with no addresses, no hostnames, and no UDP.
- **Pathname unix sockets** aren't gated until the ninth ABI (Linux 7.1). Abstract ones are scoped from the sixth.
- **It only tightens.** A thread's domain can gain layers but never lose one, and a child inherits it.
  The box goes up from the one thread before V8 starts any, so an invocation with an unconfined phase ([designed](#designed)) is unboxed from start to finish.

The design leans on these ABIs, each with the kernel it arrived in:

1. filesystem rules (Linux 5.13)
2. linking and renaming across hierarchies (5.19)
3. truncation (6.2)
4. TCP bind and connect by port (6.7)
5. device ioctls (6.10)
6. signal and abstract-unix-socket scopes (6.12)
7. audit logging (6.15)
8. restricting every thread at once (7.0)
9. pathname unix sockets (7.1)

The sixth is the floor `gro eval` and the run's box require.
Below it a command of Gro's is refused, or under `GRO_FALLBACK=all` [falls back](#how-it-goes-up).

## What seccomp holds

seccomp filters system calls by number and by scalar arguments. A filter is inherited and never removed.

- **It sees** a socket's family and type, `clone`'s flags, a mapping's protection bits, an ioctl's request number, a socket option's name, and the resource-limit calls.
- **It can't read memory**, so it never sees a path, an address, a hostname, or a string.

That's why the two layers pair:

- **seccomp closes the gaps Landlock has, by family**, as each box needs:
  unix sockets, UDP where no namespace holds the network, netlink, forking and executable mappings in eval's box, and injecting terminal input.
- **Landlock does the per-hierarchy and per-port work** seccomp can't see.

Neither can tell one remote host from another.
So the run's box holds the network whole, by a namespace with only loopback or by refusing every internet socket ([below](#namespaces)).
Hosts are held by a process outside the box, which connects for a run that `--allow-net=` grants any ([network](#network)).

`gro eval`'s filters are the built example ([eval](eval.md#the-box)).
The first is a kill tripwire on the calls nothing in the runtime makes.
The second is an allowlist from a census of the calls it does make, and every other call returns `ENOSYS`.

## Namespaces

Landlock and seccomp hold every run in a box. Where the host allows it, the run's box adds namespaces, for what those two leave open.
Before its box goes up the run enters a private user namespace of its own, keeping its user and group ids, and with it:

- **A mount namespace**, since no Landlock right covers a file's mode, times, or attribute flags.
  In it every path the run's rules don't write is read-only, which also refuses a write there a second time ([the run's mounts](#the-runs-mounts)).
  Landlock stays the main wall for files, since it does three things the mounts don't:
  - It holds where the namespaces are refused.
  - It holds what a run reads and executes.
  - It holds each tool to its own directories among what the run writes.
- **A network namespace**, for a run that may start a program, since nothing else closes Landlock's port-only rule.
  It has only a loopback interface, which the run brings up,
  so a test that binds and connects to `127.0.0.1` passes and nothing outside the run is reached, in or out, by any program it starts.
  The run's own code reaches that loopback by a child's `net` ([spawn](spawn.md#a-childs-net)), over HTTP.
- **A pid namespace**, for a run that may start a program, or that reads `/proc`, by a grant flag or in a project whose root is `/`.
  It gives the run a process list of its own, with a `/proc` of its own,
  so the run and what it starts see the run and its programs and no other process of your user's ([the run's process list](#the-runs-process-list)).

A run that starts no program stays in the host's network with every internet socket refused, since only a program could listen on a loopback of its own.
The exception is one that reads `/proc`, by a grant flag or in a project whose root is `/`.
It takes a network of its own with its process list, since `/proc` shows the network the run is in.

### Where the machine refuses them

Some machines refuse the run its namespaces. [Below](#how-a-machine-allows-the-list) are the causes gro can name. Among them:

- Unprivileged user namespaces are restricted by a sysctl, by AppArmor's policy, or by a seccomp filter.
- No user, network, or mount namespace is left to make.
- The process is root without `CAP_SETFCAP`, as in a trimmed container.

There the run takes none of them, and this is what changes:

- **Network:** it stays in the host's network with every internet socket refused, loopback's included, so a test that binds `127.0.0.1` fails.
- **File metadata:** it keeps the host's mounts, so nothing holds the mode, times, and attribute flags of your files.
- **Processes:** it keeps the machine's process list, so a program reads the command line of every process your user can see.

A run that may start a program says so in a `note:` line once the box is up.
The note says why, that a test binding `127.0.0.1` fails (under `gro run`, a program binding it), that the modes and times aren't held, and that the command lines are readable.
A run that starts none prints nothing, though the modes, times, and attribute flags of your files aren't held there either.

gro reads AppArmor's restriction before it makes the namespaces.
Under that restriction they're made and then left unusable, which would strand the process.

**The process list alone.** A machine can allow the namespaces but not a new `/proc`, as in a container that masks part of its own, or have no pid namespace left to make.
There the run takes the others and keeps the machine's process list.
Its `note:` line says why, and that the programs read those command lines and the machine's network state.

A limit on processes, or no memory for one, isn't such a refusal.
The run ends there, exit 1, before any of its code, as `error: failed to make a process for the run's process list: <why>`.

### What's refused with no process list

Where the run gets no process list of its own, for either reason, two kinds of flag are refused, exit 2, before any of the run's code.
What lifts each `<why>` is [below](#how-a-machine-allows-the-list).

**A grant flag that reaches `/proc`**, by naming it, a directory in it, or one holding it like `/`.
Such a flag shows a run its own processes, never the machine's, so without a list it's refused:
`error: --allow-read=/proc reaches /proc, which needs a process list of the run's own, and this machine refuses one (<why>): -A runs it in no box, where /proc is the machine's`.
For a command of Gro's, which takes no `-A`, the message ends with how to run it on the project's Node gro.

**`--allow-net=`**, where the run could read the command line of every process your user can see and send it:

- **Beside a grant of a program**, which could read them:
  `error: --allow-net beside a grant of a program needs a process list of the run's own, and this machine refuses one (<why>)`, and the ways on.
  Every command of Gro's that may start a program counts as granted one, and its refusal names the command, like `--allow-net beside the programs gro gen starts`.
- **In a project whose root is `/`**, whose own code reads them with no other flag, so it's refused with no program too:
  `error: --allow-net in a project whose root is / needs a process list of the run's own, and this machine refuses one (<why>)`.

Both say to have this machine allow the list.
Any other run takes `--allow-net=` on any machine.

### Why Landlock and seccomp come first

The usual answer to "sandbox the process" is a namespace sandbox like bubblewrap:
a mount namespace with read-only binds, a network namespace with nothing in it, a pid namespace.
Gro holds files and the kernel's surface with Landlock and seccomp first, for these reasons:

- They need no privilege, no setuid helper, and no user namespace, which some distributions and container runtimes disable or restrict.
- A process installs them on itself, after it has done its unconfined setup and before it runs any code it doesn't trust, with no wrapper binary in the way.
- They inherit across `execve`, so every child is held with no cooperation from the child.
- They nest, so a child can tighten further under the parent's rules.

They have costs, since both need `no_new_privs`:

- A setuid or setcap program, like `sudo` or `ping`, runs without its privileges inside the box.
- A setuid helper in a child, like Chromium's setuid sandbox under a browser test, can't work there.

Chromium's other sandbox, its own user namespace, falls under the box's refusal of nested user namespaces.

### The run's process list

A run with a process list of its own can't see or name a process outside it. Neither can the programs it starts.
That's a [boundary](glossary.md#boundary), the kernel's, against those programs and an engine exploit.
A process outside the run has no pid in the list, so no call names one and `/proc` shows none:
not its command line, its environment, or its status, nor the network state of the machine it's in.

What it leaves:

- **The group the run was started in**, which a call can name as its own, like `setpriority`'s 0.
  A program that shares that group can lower the priority of what else is in it, like a pipeline's other commands. It can't signal it.
- **The run and its programs see each other's processes.** The list is no wall between them. Their own boxes are ([a box for each tool](#a-box-for-each-tool)).

Such a run is three processes where another is one, beside the [network helper](#network) of a run granted a host:

- the one you started, which waits outside the list, passes on the signals it's sent, and ends as the run ends, by the same code or the same signal
- the list's first process, which reaps what the programs leave
- the run, whose pid is random, so two runs that name a file by theirs are unlikely to name the same one

What changes for a run with a list:

- **What a program leaves in the background is killed when the run ends by itself.**
  A run with no list of its own leaves it running. To start one that stays, like a server, run with `-A`.
- **After a signal the list lives on.** A `SIGINT`, `SIGTERM`, or `SIGHUP` that ends the run ends it at once.
  The list lasts until the last process in it has ended, with no bound.
  - A program the signal was passed on to has the time it takes to shut down, and one that ignores it lives on.
  - So does a program that was never sent the signal.
    The run passes it on to the programs its own code started in its group, and kills the groups its other programs lead ([spawn](spawn.md#case-by-case)).
    It tells nothing else, like a daemon, or what one of those programs started in the background, though a terminal's Ctrl-C reaches whatever is still in the run's group.
  - With what lives on stay the list's first process and the list's own loopback. Nothing outside reaches that loopback, so a server left there answers no one else.
  - The run's temporary directory isn't kept for it. A later boxed run that makes its own beside it removes it.
- **A pid from outside names nothing in it.** `kill` and `pidfd_open` answer `ESRCH`, and `/proc/<pid>` isn't there.
  So a tool that checks the pid in a lock file reads a holder outside the run as gone.
- **From outside, `ps` shows three `gro` processes for the run**, and its network helper as `gro net-helper` where it's granted a host.
  A `SIGKILL` of the one you started ends the run and everything in it, but a `SIGSTOP` of it alone stops nothing else.
- **`time` can count less.** What the caller of the process you started reads of its time and memory counts the run's and that of each program that ended before it,
  not of one killed as the run ended.
  After a signal that ended the run it counts only that process's own, since the list may outlive it.
- **A program that takes the terminal's foreground can't hand it back itself**, as an interactive shell tries to when it ends.
  The group it took it from is outside the list, so its call fails with `ESRCH`, for which `dash -i` exits 2.
  The process you started gives the foreground back instead ([below](#giving-the-terminal-back)).

#### Giving the terminal back

Once a program that took the terminal's foreground has ended, with no process left in the group that holds it, and before the run goes on,
the process you started gives the foreground to the group that held it before.
That's the run's own, so Ctrl-C and Ctrl-Z reach the run again, or your shell's, for a run in the background.

It looks at who holds the foreground before each program that shares the run's streams, and as a stopped run goes on.
Two moments get past that look:

- **Something takes the foreground after the look and before the program does.** It isn't given the foreground back.
    For a run in the background, your shell gets it instead, even if `fg` had brought the run forward without its having stopped, or you had started another job.
  After such an `fg`, Ctrl-C doesn't reach the run.
- **A program takes the terminal the moment a stopped run goes on in the background**, which may be before the look.
  The foreground is then given to the run, which holds it from your shell.

It's a guard against an accident, not a wall: a program can hold the foreground for as long as it runs.

### How a machine allows the list

A refusal that needs the run's process list says why the machine makes none.
So does the `note:` line of a run that may start a program and goes on without one.
The cause is the likeliest one the machine's settings show, so with one lifted another can show.

These are the machine's to change:

- **`AppArmor restricts unprivileged user namespaces (kernel.apparmor_restrict_unprivileged_userns is 1)`**, as Ubuntu does by default.
  `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` lifts it until the machine restarts, as Gro's own CI does, for every program on the machine, not for gro alone.
  An AppArmor profile for gro's binary that allows `userns` is the narrower way ([below](#an-apparmor-profile-for-gro)).
- **`unprivileged user namespaces are off (kernel.unprivileged_userns_clone is 0)`**, a Debian kernel's switch. Set it to 1, which also lifts it for every program on the machine.
- **`no namespace is left to make (…)`**: raise whichever of `user.max_user_namespaces`, `user.max_net_namespaces`, `user.max_mnt_namespaces`, and `user.max_pid_namespaces` is 0 or used up.
  Each limits how many your user may have.
  Nested 32 deep, the kernel makes no more whatever they say, so start the run from fewer levels down.
- **`/proc/self can't be read to write the namespace's maps`**: mount a `/proc` where the run starts.

No setting of the machine lifts the next ones. What started the process decided them, most often a container's runtime.
Change how it starts the container, or run gro outside it:

- **`a seccomp filter on the process refuses new namespaces or the mount calls`**: a process can't take off a filter it was started under. The runtime's seccomp profile has to allow them.
- **`a new /proc is refused, as in a container that masks its own`**: the kernel makes no new `/proc` where the one in place is masked in part, or a filter refuses the mount. The runtime has to leave `/proc` unmasked.
- **`the process is root without CAP_SETFCAP, which a user namespace that maps root takes`**: start it with that capability, or as a user who isn't root.

Where none of these shows, the cause reads `the kernel refused the namespaces`, and gro can't say what lifts it.

#### An AppArmor profile for gro

Where AppArmor restricts user namespaces, a profile can allow them to gro's binary rather than to every program on the machine.
In bash, this writes one that names the `gro` on your `PATH`, any symlink followed to the file, prints it, and loads it:

```bash
gro="$(readlink -f "$(command -v gro)")"
sudo tee /etc/apparmor.d/gro <<EOF
abi <abi/4.0>,
include <tunables/global>

profile gro "$gro" flags=(unconfined) {
  userns,
}
EOF
sudo apparmor_parser --replace /etc/apparmor.d/gro
```

Check that the path it prints is the binary's, not a script's.

- **It holds from the next run on, and survives a restart** while the file stays in `/etc/apparmor.d`, whose profiles AppArmor loads as the machine starts.
- **It names a path.** Move the binary and gro loses the profile, until you write it again with the new path and load it.
- **Whoever can write that path gets what it allows.** In your home directory that's any program you run outside a box, which can put its own file there.
- **What gro starts outside its box keeps the profile.** So any program that can run gro can have user namespaces, through `gro run -A`.
  It narrows what gets them by accident, not what code written to get them can do.
- `sudo apparmor_parser --remove /etc/apparmor.d/gro` unloads it. Delete the file too, or it loads again at the next restart.

Gro's CI tests the profile with a debug build on GitHub's `ubuntu-24.04` runner, for the run's network and mounts:
a program the run starts sees only the loopback interface, and can't change the mode of a file the run doesn't write.

## The box for runs and children

Every command of Gro's that gro runs, like `gro check` or `gro gen`, starts in the run's box, and so does `gro run` ([below](#gro-run)).
Each program the run starts runs in a narrower box of its own inside the run's ([below](#a-box-for-each-tool)).
A command gro leaves to Node runs on the Node gro, which confines nothing ([fallback](glossary.md#fallback)).

The rules of a command's box come from the command's closure (the grants of the builtins it runs, [task](task.md#a-builtins-host-and-grants)) and the grant flags.
`gro run`'s come from its grant flags and its entry.
They're installed from the process's one thread before V8 starts, and every program the run starts inherits them.

A command's box in short ([what a command's box admits](#what-a-commands-box-admits) has each rule):

- **The project** is read whole, `.env*` and `.git` included. It's read-only to every process in the run, but for the write roots that follow.
- **Outside the project**, little under the home directory is readable.
- **Gro's own code's writes.** Gro's own code, which the project's config and genfiles run beside, writes the project's top-level entries only under `gen`, `format`, `sync`, and a task the policy file lists with `gen` or `format`,
  or under any command given a write flag naming the project root, like `--allow-write=.`.
  - It never writes `.git`, `node_modules`, another dot-entry, or the [policy file](authority.md#the-policy-file) there, though a write flag naming one of those directories itself is honored.
  - The tool directories the command's tools write are the exception. It writes those too where its `fs` scope covers the project ([tool directories](#tool-directories)).
- **A tool's writes.** Each tool writes only its own tool directories, its own temporary directory, and what `--allow-run-write=` names for it.
- **The network.** The network is the run's own loopback (or no internet socket at all where user namespaces are restricted), and the grant flags widen the rest.
  The hosts `--allow-net=` names are reached by Gro's own code and the project's modules alone, through a process outside the box ([network](#network)).

**What the programs a run starts see beyond that:**

- **`/proc`, whole.** A program sees the command line and status of every process in the run.
  Where the run has no process list of its own, it sees those of every process the user can see.
  The environment, memory, and working directory of a process outside its own box stay refused ([/proc](#proc)).
- **The environment a command passes its tools.** A secret kept in an environment variable reaches svelte-kit, vitest, eslint, svelte-check, and tsc, which get the whole of it ([task](task.md#a-command-on-gro)).
- **Git's, cargo's, and rustup's files outside the project** ([what git, cargo, and rustup read](#what-git-cargo-and-rustup-read)).
  A credential or token kept in one of these config files is readable with it.
  - A command of Gro's reads git's config files and its directories there, and so does a `gro run` when `--allow-run=` names `git`.
  - A run granted `cargo` by that name reads what cargo reads.
  - A run whose program is rustup's, like a rustup `cargo` or `rustc`, reads what rustup reads.

**What needs this machine's trust first.** A linked package outside the project, and the directory a symlinked `node_modules` leads to, are read whole,
so each needs this machine's trust for the project first. `gro trust` gives it.
A run whose box would read one not trusted is refused, exit 2.
A linked worktree needs none for its own main checkout's `node_modules` ([machine trust](#machine-trust)).

**The root of `gro run`** is the entry's project root.
For an entry in no project it's the entry's own directory, of which the box reads only what a flag names ([`gro run`](#gro-run)).

**On a kernel below Landlock's sixth ABI**, where the box can't go up, a command of Gro's and a `gro run` are each refused, exit 2.
Under `GRO_FALLBACK=all` the command runs on the project's Node gro instead, where there's one to run, and the `gro run` in no box, each after a `note:` line saying so.
`-A` is refused for a command of Gro's. `gro run -A` runs in no box, unconfined, and says nothing ([how it goes up](#how-it-goes-up)).

**What a refusal looks like.** A tool that meets the box fails with the kernel's own error.
Gro's own code fails with a `permission_denied` `FsError`, or with `io_error` for a `rename` the box refuses between two directories.
A run that fails after a tool it started did ends with a `note:` line naming the walls, since one may be why.
The note can't tell a wall from the tool's own failure ([when a command hits a wall](#when-a-command-hits-a-wall)).

### What it holds, and what it leaves

The box is a [boundary](glossary.md#boundary), the kernel's, against the project's code and tests, the tools and their children, and an engine exploit.
Opening each rule and tool directory with every symlink refused is part of it, against a link planted by an earlier run.

What defeats it:

- a write into a write root that a later unconfined command runs
- a change of a file's mode, times, or attribute flags: any file's where the host refuses the run user namespaces, and elsewhere only what [the run's mounts](#the-runs-mounts) leave open
- a hard link made outside the run
- a secret the rules let it read, like `.env*` in the project or in a package linked into it
- a `.git`, a `node_modules`, or a nested project's `gro.policy.json` inside an included directory, which Landlock can't carve out
- what the run prints
- a kernel bug

Every `note:` line and refusal message it prints is a [review signal](glossary.md#review-signal) the run's code can also print.
Inside the box Gro's per-builtin grants stay [guardrails](glossary.md#guardrail).

**An engine exploit** lands in the run's own box rather than a tool's, and so does every process it starts,
so it writes whatever the run's box writes, which is the command's write set, every tool directory of each tool the command may start, and the run's temp directory with each tool's own directory in it.
It also reads the run's whole environment, as the tools given all of it do, and signals the run itself, which a tool's own box refuses.

**What it stops** is the time-shifted write outside the write roots: a dependency's test running under a Node tool, planting code where the user's own tools execute it later.
Such places are `.git/config`'s `fsmonitor`, a hook, a shim in `node_modules/.bin`, and an editor task.
With the project read-only but for the write roots, they're out of reach even for code that holds the invocation's whole grant set.

What the project's own files already run, the box bounds as it bounds the tools.
That's the config and genfiles, and the commands a repository's own config names, like `core.fsmonitor`, which git runs on `status`, `ls-files`, and `diff`.

**What it leaves** is a write into any write root, one a flag names included, that something else then executes. Among the cases:

- **A tool directory another tool runs from.** `.svelte-kit/generated/dev` holds the modules a dev server loads.
  `.svelte-kit/generated/build` holds the ones a later `vite build` bundles, and svelte-check writes it.
  SvelteKit rewrites only the files it generates in either, so a file planted beside them, like a `nodes/0.mjs` Vite resolves before `nodes/0.js`, survives a `vite build` run on its own and every dev server's start.
  It stays once the package that planted it is gone, and no diff shows it where git ignores `.svelte-kit`.
  `gro build` deletes `.svelte-kit/generated/build` before its `vite build` ([the SvelteKit app plugin](gro_plugin_sveltekit_app.md)), so what svelte-check's code planted there before doesn't ship.
  A typecheck running beside the build can still plant there.
  `gro dev` deletes nothing, since a running dev server and Vitest share `generated/dev`. Removing `.svelte-kit` clears both.
- **Any included entry, under `gen`, `format`, or `sync`**, like `src`, `package.json`, or `vite.config.ts`, which the next unconfined command runs.
  That's why a check-mode command writes none of them.
- **A tool directory Gro's own code writes, under `gen` or `sync`**, like `node_modules/$app` ([tool directories](#tool-directories)).
- **An [exec root](glossary.md#exec-root) that is also a write root**, the same case for the run's own programs, so each is declared and reviewed as narrowly.
- **A directory cargo writes**, which is both a write root and an exec root for cargo's box.
  What cargo builds there is run again by the next `cargo run` or `cargo test` outside the box.
- **A tool directory two tools write.** Each tool runs in a box of its own and writes only its own tool directories, but a shared one is each one's, so one can plant there what the other reads:
  - svelte-check and Vitest share `.svelte-kit/generated/dev` and `.svelte-kit/types`.
  - `svelte-kit`, svelte-check, and Vitest share `node_modules/.vite-temp`.
  - `svelte-kit` writes all of `.svelte-kit`, svelte-check's and Vitest's directories in it among them.

## The terminal

A terminal is a channel in both directions, and code in a box can still write to it.
Escape sequences can set the clipboard, change the title, disguise a link, or redraw lines the host printed.
Plain text can imitate the host's own format: a denial, a diff, or a copyable fix.

What's built:

- **A console message to a terminal can't send it a control sequence but color and style**, in a run whose grants hold, in its box or under `GRO_FALLBACK=all`.
  Every other control character prints as its escape, like `\u{1b}`, a carriage return among them, and `console.clear()` does nothing ([run](run.md#the-console)).
  - It's a [boundary](glossary.md#boundary) against a package that isn't accepted `stdout` or `stderr`, isn't handed either's handle, and starts no program.
    The runtime decides it natively as the run starts, and no code of the run's changes it.
    It doesn't hold what the project's own raw writes send, whose text a package can change by patching a shared prototype.
  - It bounds control sequences, not text. So a message can still imitate any line gro prints, in any color.
    A format character, like a bidirectional override or a zero-width space, prints as it is, and an override can show a line's text in another order.
  - A style a message leaves on, like concealed text, applies to what the terminal shows next.
    So where the console sent one, gro resets the terminal's styles before the first line its native code prints as the run ends, like an uncaught error, a refusal, or a hint.
    - A command of Gro's reports its failures through the console, which the code it loads shares, like a failed task's error or each file `gro gen` failed on.
      There a message to stderr resets a style an earlier message left on, the code's own messages included.
      It's a guardrail, since that code can also change what the command prints.
      It doesn't cover what a command prints to stdout, like `gro gen`'s table of files.
    - The line gro prints when a signal ends the run with a program alive always starts with a reset on a terminal, whether or not a style was sent.
    - Apart from that line, gro doesn't reset a style sent only by a raw write or a child. A run that ends with no line from gro leaves the style on.
  - It holds for the stream the run was given. Output piped or saved, and shown on a terminal later, is as the run wrote it. It assumes a terminal that reads UTF-8.
  - Raw output is a grant of its own: [the `stdout` and `stderr` modules](process_modules.md#stdout-and-stderr) write what they're given, and a child that inherits the terminal does too.
- **Gro has no prompts.** A Deno-style permission prompt on the same terminal is the sharpest case of what output could forge.
- **A run's hints** of what would let a refusal through print as it ends. Each is made from what the host recorded of a refusal, never from a message's text.
  - A hint names a flag, with a variable's or a program's name, or, for what the [policy file](authority.md#the-policy-file) could accept, a package's name and the kind of grant.
  - Those names are the code's choice, or the installed directory's. So a name is printed only when it's made of plain characters, which no shell and no terminal reads as more ([run](run.md#a-refusal-fails-the-run)).
  - No hint names a path the code chose, and none names `-A`. An entry's own directory, which gro resolved, is named, quoted for a shell.
  - Code in the run could have printed a line like a hint, or asked for what made one.
    So a hint says what a refusal needed. Whether to grant it is the reader's, by the flag they type or the file's diff.
- **The policy file's diff** prints where no JS has run. `gro policy` diffs and lists the [policy file](authority.md#listing-it) against what packages import, outside any run and any box.
  `gro check` on gro prints the same diff in its box ([in `gro check`](authority.md#in-gro-check)).
  Each escapes every name and path and prints no fix to copy.
- **A child that inherits the terminal can't inject input**, by a [seccomp](#seccomp) rule.

`gro eval` keeps its machine channel apart already: the envelope alone goes to stdout, as JSON, and console output goes to stderr.
That separation is the runtime's, not the kernel's, since seccomp allows `write` on every open descriptor.
So after an engine escape the envelope is the attacker's, its graph included.
A cache over it trusts the run that wrote each entry, and no check of the files the graph names can replace that trust ([eval](eval.md#the-envelope)).

## Resource limits

Availability is outside the grant model: a confined run can spend CPU, memory, and file descriptors, and fill its writable roots.
Caps on a run's heap, time, and output are [designed](#designed).

- **A command of Gro's and `gro run`** lower their `core` hard limit to 0 in the box ([the core limit](#the-core-limit)) and cap nothing else.
- **`gro eval`** caps its heap, its process memory, its module and envelope sizes, and its wall-clock time ([eval](eval.md#the-engine)), and can't fork ([eval](eval.md#the-box)).
  Its timeout is cooperative: V8 is asked to stop, and a long builtin call finishes first.

## Case by case

### What a command's box admits

The rules come from one plan, derived from the command's closure, the grant flags, and what the run reads from the disk before the box:

- the project's top-level entries and its `node_modules`
- which system directories are real ones
- the packages linked into the project
- where `node` and the granted programs are
- what git, cargo, and rustup read outside the project

Each rule is a handle opened before the box goes up, in one of two ways:

- by its real path, which can read and execute only
- beneath a directory the run holds open, with every symlink on the path refused, the only way a rule writes

An optional rule whose path is absent, like a device a system lacks, is skipped and recorded. A required one refuses the run.
Anything else that keeps a rule from opening, like a symlink on its path, refuses the run either way.

#### Reads

Every command reads:

- The project, all of it (`.git` and `.env*` included).
- The packages linked into it from outside, each whole by its real path ([link closure](glossary.md#link-closure)).
  The project's own links choose them, committed ones included, and each is read only once this machine trusts it for the project ([below](#machine-trust)).
- The system files ([below](#system-files)).

A command that may start a program also reads:

- `/proc`, whole ([below](#proc)). A run that starts none reads only its own process's directory there, and what a flag names, or all of it in a project whose root is `/`.
- Each program it pins, by its real file. For a `node_modules/.bin` script, that's the `node` it runs under.
- What git reads outside the project.
- What cargo reads there, for a run granted `cargo` by that name, and what rustup reads, for one with a program on `PATH` whose file is rustup's ([below](#what-git-cargo-and-rustup-read)).

Nothing else under the home directory is readable but:

- the programs the run pins (`node`'s file among them, where a version manager like fnm or nvm installed it there)
- what a grant flag names
- the project's own trees wherever they sit (the project, its linked packages, a linked `node_modules`)
- the run's temp directory where `TMPDIR` puts it there

#### Writes on the project

A command whose closure writes the project, like `gen`, `format`, `sync`, or a task listed with either of the first two, gets a rule per top-level entry, never one on the project root.
Each existing directory and regular file gets one, except `.git`, `node_modules`, every other dot-entry (`.env*`, `.github`, and `.gro` among them), and:

- every symlink, so an `AGENTS.md` that links `CLAUDE.md` stays read-only
- a regular file with more than one link
- a FIFO, a socket, or a device
- the project's policy file, `gro.policy.json`, found by its device and inode rather than its name, so no process in the run writes the file the policy was as the run started

A top-level entry the command would make, like a genfile's new output beside `src`, has no rule, so it's refused.

**A rule holds the file its entry was as the run started, not the name.**
So a top-level file the run may write that a process outside the run renames onto `gro.policy.json` is written under that name.
The next run then accepts and lists what the run wrote there.
Renaming the project's top-level entries takes a process [outside the model](authority.md#outside-the-model).

A check-mode command, like a plain `check`, `gen --check`, or `format --check`, gets no write on the project from its grants,
and neither do `test`, `typecheck`, and `lint`.

#### Tool directories

The project's tools write some directories on their own.
Each is a write root of the tools whose grant in the grants table names it (their `write`),
when the command's closure grants such a tool and the project declares a dependency that calls for it:

| directory                     | what it holds                                                  | the tools that write it            | called for by      |
| ----------------------------- | -------------------------------------------------------------- | ---------------------------------- | ------------------ |
| `.svelte-kit`                 | all of what `svelte-kit sync` writes, which `vite build` reads | `svelte-kit`                       | `@sveltejs/kit`    |
| `.svelte-kit/generated/build` | the modules SvelteKit generates for a build                    | svelte-check                       | `@sveltejs/kit`    |
| `.svelte-kit/generated/dev`   | the modules SvelteKit generates for a dev server               | svelte-check, Vitest               | `@sveltejs/kit`    |
| `.svelte-kit/types`           | the route types                                                | svelte-check, Vitest               | `@sveltejs/kit`    |
| `node_modules/$app`           | the tsconfig and types SvelteKit generates                     | `svelte-kit`                       | `@sveltejs/kit`    |
| `node_modules/.vite-temp`     | the bundled config Vite's config loader writes                 | `svelte-kit`, svelte-check, Vitest | `vite` or `vitest` |
| `node_modules/.vite/vitest`   | Vitest's own cache, and its module cache                       | Vitest                             | `vitest`           |

Some directories are kept from the tools:

- **`node_modules/$app`** is written by no tool's box but `svelte-kit`'s, short of an `--allow-run-write=` that covers it.
  A later typecheck, `dev`, `build`, and the editor trust what's there.
  A file planted beside the generated ones, like a `package.json` whose `exports` redirect `$app/tsconfig`, survives every sync.
  `gro test` syncs first ([test](test.md#sveltekits-files-synced-first)), so Vitest finds nothing there to write.
- **`node_modules/.vite`** is written by none beside Vitest's cache. A later `dev` loads its optimized dependencies there.
- **fuz_css's `.fuz/cache`** is written by none. A later `dev` or `build` trusts its entries.
  fuz_css only reads it in Vite's `test` mode, Vitest's default, and in another mode skips a refused write quietly.
- **`node_modules/.vitest-cache`**, Vitest's default module cache, is no tool's.
  On gro, where Vitest's box is the grants table's alone, Vitest keeps its module cache in its own directory, where no Vitest reads it by default ([test](test.md#vitests-module-cache)).
  Code a test writes there runs in later `test` and `check` runs, in Vitest's box.

**They're written plain**: no symlink, no FIFO, and no entry moved or linked in.
No tool makes a symlink or FIFO in a tool directory, even its own, or moves or links an entry in from another directory,
which could bring a symlink from its own temporary directory or a directory `--allow-run-write=` names.
The same holds, for Gro's own code and every tool, in a directory `--allow-write=` or `--allow-run-write=` names
that is a tool directory (made or not) or a linked `node_modules`'s target, or that lies in or holds one.
Every other directory either flag names keeps those rights, like `src` for `eslint --fix` or a snapshot directory for `test -u`.

Without that rule a later unconfined tool that rewrites its files there by name, as SvelteKit's `vite dev` rewrites its generated files,
would follow a planted link out of the project or block reading a FIFO.

**How each is made.** A tool directory that's absent is made before the box as a real directory, every directory on its path opened with symlinks refused.
One already there as a symlink, or as anything but a directory, refuses the run, exit 2, so a link planted by an earlier run can't send it elsewhere.
One that can't be made fails the run, exit 1.

**What a command writes in the project this way:**
A plain `check` writes the tool directories and nothing else in the project, and `format --check`, which starts no tool, writes nothing at all.
A step the command line turns off takes its tool out of the closure, so `check --no-test` grants no Vitest, and with it none of the directories only Vitest writes.

Gro's own code writes a command's tool directories too, where its `fs` scope covers the project,
since the run's box holds a rule on each for the tools' own boxes to nest in:
under `gen` and `sync`, and under any command that may start such a tool given `--allow-write=.`, like `check --allow-write=.`.
It writes them plain, as the tools do: no symlink, FIFO, or moved-in entry.

- A task the policy file lists with `gen` or `format` writes the tool directories of the builtins it invokes the same way.
  So one listed with `gen` and `test` writes Vitest's too, `node_modules/.vite/vitest` among them.
- `gen --check` and `check`, `test`, `typecheck`, and `lint` write none of them from Gro's own code without a write flag that covers one, and neither does `format`, whose closure starts no tool.
  Nor does a `gro run` in its box, which has no tool directories.

So the project's config or a genfile, or a package that either of them hands `fs.project`, can plant a file in `node_modules/$app`, which survives every sync.
A `package.json` there that redirects `$app/tsconfig` to a file turning type checking off hides a type error from every later `typecheck` and `check`, even once the genfile that wrote it is gone.
No diff shows it where git ignores `node_modules`.
Removing `node_modules/$app` and syncing again clears it.
A write-deny overlay that would refuse Gro's own code that write is [designed](#designed).

#### The run's temp directory

A command that may start a program, or that `--allow-temp` grants, gets a directory private to the run.
It's made in the OS's temporary directory before the box, and the run may read, write, and execute in it.
A run with none keeps the variables below as they were.

- **The run's variables.** `TMPDIR` names the directory for the run, and so do `TMP` and `TEMP` where the process had them set.
  `XDG_DATA_HOME`, `XDG_CACHE_HOME`, and `XDG_STATE_HOME` name directories inside it.
- **Each program gets a directory of its own inside it.** Its `TMPDIR`, its `TMP` and `TEMP` where its environment has them, and its XDG variables name that directory,
  over whatever its environment asked for, and no program reads the run's or another program's,
  so a tool that keeps state there gets a fresh, private place. Vitest keeps a token there, and won't start without one.
  Nothing under the home directory is read or written for that state, so a tool that caches there or in its own directory starts cold every run.
- **A file Gro's own code makes in the run's temp directory**, like one `fs.temp_dir` makes, is unreadable to every tool.
- **A later start cleans up.** The run holds its directory by a lock, and a later start removes one no running process holds.
  It never follows a link inside it and never removes one inside the project. This keeps leftovers from piling up and is no wall.

Two placements of the OS temporary directory are refused for a run that gets one, exit 2, before anything is made:

- **Inside the project**, by its path or by its identity (a bind mount counts), since the run's tools would write an entry there that later commands read.
  The refusal names the variable that set it, or says it's the default.
- **Held by a rule a program's box takes**, for a command that may start a program, like `--allow-read=/tmp`, `--allow-run-in=/tmp`, `--allow-read=/`, or `--allow-run-write=vitest:/tmp`.
  Through that rule each program could read the whole of the run's temp directory, the others' temporary directories in it included.
  `--allow-write=` never does, since no program's box takes its directories.
  The refusal names the flag or rule, and says to narrow the flag or to point the variable that set the directory elsewhere.

#### Execute

For a command that may start a program, the box executes:

- the system's programs
- each pinned program's file (`node`'s among them)
- each program's own temporary directory, where test suites run scripts they write
- the project's `node_modules` and the linked packages, each on its real tree, for a native binary a tool may run, like TypeScript's `tsc`
- the directories `--allow-run-in=` names

Two programs' boxes execute more:

- A granted `cargo` alone also executes the directories `--allow-run-write=cargo:` names, where its build scripts and test binaries are.
- A rustup `cargo` or `rustc` alone also executes rustup's `toolchains`.

The rest of the project isn't executable, so a script there run by its path fails with `EACCES`.
A tool runs one only through its interpreter (`node scripts/x.js`).
The right bounds `execve` alone: a native library loads from anywhere the box reads.

A pinned `.bin` script runs as `node`'s argument, by the script's real path.
So it needs no rule of its own, and nothing runs `/usr/bin/env`.

#### System files

- `/usr`, read and executed
- `/etc`, read
- `/bin`, `/sbin`, `/lib`, `/lib32`, and `/lib64`, only where they're real directories rather than links into `/usr`
- the devices `/dev/null` (read and written), `/dev/zero`, `/dev/urandom`, and `/dev/random`

The binary carries this list as data, and no rule names the binary's own file.

#### The grant flags

The grant flags widen the box as they widen the realm, and `--allow-run-write=` widens the box alone:

- `--allow-read=` reads a directory by its real path.
- `--allow-write=` reads and writes one, opened beneath `/` by its real path, with every symlink refused.
- `--allow-run-in=` reads and executes one.
- `--allow-run=` pins a program, whose file is read and executed.
- `--allow-temp` grants the run's temp directory.

What a write flag may name:

- **The project root**, by any spelling, adds the same rule per top-level entry a write on the project gets.
  It also lets Gro's own code write the tool directories of a command that may start their tools, as above.
- **An entry the box leaves out**, like `--allow-write=.git`, is honored, the command line's own choice.
- **A directory that holds the project root**, like `--allow-write=..`, is refused, exit 2.
  A rule there would cover `.git` and every entry the box leaves out, and Landlock can't carve them back out.

Two directories written by separate rules are [separate mounts](#the-runs-mounts) where the host allows the run its own.
A rename or hard link from one to the other then fails with `EXDEV`, so copy instead.

A directory any of these flags lists can lie inside the project, by its text (relative or absolute) or through a link to the project.
What a symlink on the way does to it:

- **It leads out of the project**, like `--allow-read=src` with a committed `src -> ~`. The flag is refused, exit 2, naming the real path to type instead.
  So a flag typed as documented never grants what a link in the tree points at.
- **It stays inside.** The flag is noted, as `gro run` notes every one ([run](run.md#the-grant-flags)).
- **It lands in a dot-entry or `node_modules` the path doesn't name**, like `src/fixtures -> ../.git`. The flag is refused, exit 2, naming that entry's path to type instead.
  A path typed outside the project through a link of your own into such an entry is refused the same way.
  So an entry the box leaves out is written only when a flag names it.

#### A program's write directories

`--allow-run-write=<program>:<dirs>` reads and writes directories for one program the command starts.
Name the program as the tool is called, like `vitest`, as `--allow-run=` names it, or by its name in the run, like `node_modules/.bin/vitest`.
Each directory is opened as a write flag's is, a rule of its own, and the root gets the same per-entry set.

- Only the program it names writes there, and Gro's own code gains nothing:
  `--allow-read=`, `--allow-run=`, and `--allow-run-in=` widen every program's box, `--allow-write=` none of them.
  So a tool's own write, like a test updating its snapshots or `eslint --fix`, takes `--allow-run-write=`.
- These are refused, exit 2:
  - A name the command may start no program by. The refusal names those it may start.
  - A plain name that both the project's own tool and an `--allow-run=` grant have. Name the project's own by `node_modules/.bin/<name>`.
  - A program's directory under a dot-entry or `node_modules`, where gro's own code writes the whole project, as under `gen`, `format`, or `sync`, or with `--allow-write=.`.
    The box alone keeps gro's code out of those. `--allow-write=` naming the directory too lifts the refusal.
  - A directory holding the project root.
  - For a command that may start a program, a directory holding the OS temporary directory.

#### A linked node_modules

A `node_modules` can be a symlink, as agent worktrees and scratch copies make.
The box follows it only to another checkout's: a directory named `node_modules` outside the project, neither inside it nor holding it.
A link to any other directory, like `~/.ssh` or `.git`, is refused, exit 2.
Another checkout's is read only once this machine trusts it for the project, except a linked worktree's own main checkout's, which needs no trust ([below](#machine-trust)).

**What reads it:**

- The box reads it on its real path, and executes it for a command that may start a program. One `note:` line names where it leads.
- Gro's own code reads through it too, as a read-only root of the run's `fs` on the same resolution the box follows.
  So a read the box allows there isn't refused as a symlink leaving the project.
- A package there resolves its imports within that `node_modules`.
  The resolver reads nothing of the checkout holding it, its `package.json` included ([resolver](resolver.md#departures-from-node)).

**What writes it:**

- No tool directory is made there, since that checkout's own unconfined commands run what a tool writes there.
- A tool writes there only what `--allow-run-write=` names for it, by the path it leads to.
- `--allow-write=` naming it lets only Gro's own code write there.
- Both write plain: no symlink, FIFO, or moved-in entry.

A tool that needs a directory there fails without the flag.
So the `note:` line names the tools that write there, if any, and for the rest of the command's tools says that the checkout's own commands run what they write.
For those it gives the whole command again, with the flags that let each write its directories there.
Each flag is quoted for a shell, after the command's own grant flags and before its args, so a paste can't put one where the command reads it as an arg.

Under `gro check` in a worktree linking a SvelteKit project's `node_modules` at `<target>`, that is
`gro check '--allow-run-write=svelte-check:<target>/.vite-temp' '--allow-run-write=svelte-kit:<target>/$app,<target>/.vite-temp' '--allow-run-write=vitest:<target>/.vite-temp,<target>/.vite/vitest'`.

- It names only the directories the project's dependencies call for.
- It names `<target>` itself for a tool one of whose directories isn't a directory there yet (a symlink counts as none), which lets that tool write all of that `node_modules`.
- It gives the flag's shape alone for a `<target>` with no `package.json` beside it, so no checkout's, like a global npm prefix's `lib/node_modules`.
  It does the same for one a shell or the flag would read otherwise: a quote, a backslash, a comma, or anything but printable ASCII.

#### Network

A run that may start a program, or that reads `/proc` as [namespaces](#namespaces) says, has a network namespace of its own, whose only interface is its loopback.
Any other run, and every run where the machine refuses the namespaces, has the host's network with every internet socket refused.
So a test that connects to a service outside the run, like a database on the host, fails, its connection refused or its network unreachable.

`--allow-net=` changes none of that.
It gives the project's modules, and Gro's own code under a command, `net.fetch`, whose connections the [network helper](glossary.md#network-helper) makes ([net](host_modules.md#net-on-gro)):

- **It's a second process of gro's**, started before the run's box goes up and only for a run granted a host. It ends with the run.
- **The run asks it for a connection to a host** over one socket pair, and sends it an end of another to relay over.
  The helper checks the host and each address itself, and its box can send the run no descriptor.
- **Its own box** reads the files a name's lookup reads, with the certificate authorities opened before it goes up.
  It writes nothing, starts nothing, and binds nothing.
  It connects by TCP only to the ports the grant names and DNS's, or to any port where a host is granted with none.

Both are [boundaries](glossary.md#boundary): the helper's checks against code that has taken over the run, and its box, the kernel's, against code that has taken over the helper.

What they leave:

- A port is all the helper's box knows of where TCP goes. So it leaves code that has taken over the helper every address on those ports, and UDP to anywhere ([what a server that takes it over reaches](host_modules.md#net-on-gro)).
- A run's socket to the helper is one of the host's network, so it still tells whether the machine has an interface of a guessed name ([seccomp](#seccomp)).

#### The run's mounts

Where the host allows the run user namespaces, no process in the run changes the mode, times, or attribute flags of a file outside what the run writes, but for the cases below, a [boundary](glossary.md#boundary), the kernel's:
the run has mounts of its own, read-only but where its rules write.
Where the host refuses them ([namespaces](#namespaces)), Landlock still refuses each write, and nothing holds the mode, times, and attribute flags of a file your user owns.

- **A run that writes the project's top-level entries** gets the project's root writable.
  Each entry it leaves out is mounted read-only over itself: `.git`, `node_modules`, the dot-entries, hard-linked files, the policy file, a FIFO, and a socket.
- **Every other directory a rule writes** is a mount of its own, unless it lies in one the run already writes.
  So a rename or hard link between two directories the run writes separately fails with `EXDEV`, where a copy works.
- **A filesystem the host mounts once the run has started** isn't seen in the run.

In each of these cases the mode, times, or attribute flags stay changeable, and a write is Landlock's to refuse or allow as anywhere:

- whatever the run writes, by every program in it, so one program changes the mode of a file in another's directory, which it can't write
- a file outside the run's write roots with a hard link in one, since both names are one file, which a write by that name changes too
- where the run writes the top-level entries, the root directory's own, a top-level symlink's own times,
  and an entry something outside the run adds there after the start
- a top-level entry the run leaves out, like `gro.policy.json`, once something outside the run replaces it, since the read-only mount goes with the file it covered
- what the launcher opened on stdin, stdout, or stderr, like a regular file or a FIFO, but a terminal, which gro opens again on the run's mounts
- the `gro` binary itself, from gro's own process, so by an engine exploit and never by a program the run starts

What a terminal on stdin, stdout, or stderr leaves:

- **A terminal that can't be opened again.** A terminal that can't be opened again as the same one stays as the launcher opened it, with nothing printed.
  One its mode doesn't let you open is such a terminal, and so is one of another `/dev/pts`.
  Where your user owns it, a run can so open it to the machine's other accounts.
- **One opened as `/dev/tty` or `/dev/console`** stays too, since that name can lead to another terminal. The mode a run could change by it is that file's.
- **One set exclusive (`TIOCEXCL`) before the run**, which only a program in no box can do ([seccomp](#seccomp)).
  It's opened again with the flag off for that moment, when another process its mode allows can open it, then set back.
  Where such a program sets the flag again at that moment, or any program clears it, the terminal can stay as the launcher opened it.

A terminal opened again shares no status flags with the launcher's, so a program that makes it non-blocking doesn't change your shell's.

#### seccomp

A denylist classifies every call number. It refuses by family:

- **Sockets:** unix sockets but a stream or sequenced-packet pair connected to itself, which a child's pipes use, and every socket family but IPv4 and IPv6.
  IPv4's and IPv6's TCP and UDP reach only the namespace, and in the host's network are refused too.
  Any other type or protocol of theirs, like a raw socket, is refused.
  So listing the network interfaces, which the C library asks netlink for, fails with `EPERM` (Node's `os.networkInterfaces()` throws).
- **What a socket tells of its network:** two kinds of call, since a socket answers for the network it was made in.
  A unix socket the launcher put on stdin, like Node's `spawn` makes, would tell a program in the box the machine's own.
  - The `ioctl` requests that list interfaces, or read or change their addresses, hardware addresses, settings, routes, and the ARP table, with the wireless ones, and any a newer kernel adds of either type.
  - The socket option that binds to an interface by number (`SO_BINDTOIFINDEX`), which would tell its name.
- **Namespaces and shared kernel objects:** new namespaces of any kind, and mounts; the keyrings, System V IPC, and POSIX message queues.
- **Files:** changing a file's owner, group, or extended attributes.
- **The terminal:** injecting input (`TIOCSTI`, `TIOCLINUX`), and setting it exclusive (`TIOCEXCL`), which would last past the run.
- **Other processes:** another process's memory (`ptrace`, `process_vm_*`), descriptors (`pidfd_getfd`, `kcmp`), and resource limits, its scheduling left a stated gap.
- **The process's own execution domain:** setting a flag of it (`personality`).
- **The kernel's wider surface**, as defense in depth:
  - BPF, performance counters, `io_uring`, loading a kernel or module, and opening a file by handle
  - the calls no command in the box was seen to make, like Linux asynchronous I/O, NUMA memory placement, and fanotify
  - the machine's administration
- **Every number above the table's**, so a call a newer kernel adds is refused until it's classified.

What passes:

- **An interface's number by its name**, since the C library asks for it (`if_nametoindex`).
  So a socket of the machine's network still tells whether the machine has an interface of a guessed name, and an interface's alternative name can hold its hardware address.
  The name by its number doesn't pass, so `getnameinfo` prints a link-local address's scope as a number (`fe80::1%1`).
- **Mode and time changes, and attribute flags** set by `ioctl` or `file_setattr`. [The run's mounts](#the-runs-mounts) refuse them where the host allows those.
- **Another process's scheduling**, since a filter can't tell a process's own threads from another's.
  A program can lower the priority of any process of your user's where the run has no process list of its own,
  and otherwise of the run's processes and the group it was started in.
- **Clearing a terminal's exclusive flag**, so a run can undo one set before it.
- **The uprobe trampoline's `uretprobe` and `uprobe`**, which a kernel may run without consulting any filter.
  Each fails with an error or ends the process with `SIGILL` when code in the box makes it anywhere but where the kernel makes it itself.

#### /proc

`/proc` is readable, whole and read-only, in a run that may start a program, so Node's process APIs (like `process.memoryUsage()`) behave as they do on Node.
A rule can't name `/proc/self` for a child, since the handle names whichever process opened it.
So for a child the choice is all of `/proc` or none.

**With a process list of its own**, the run has [that list's](#the-runs-process-list) `/proc`, which shows no process outside the run.
Boxed code sees the command line and status of every process in the run.
What it can't read:

- **The run's own environment and memory.** The run marks itself not dumpable before its box goes up, so no program in the box reads either.
  Attaching to the run (`perf -p`, `gdb -p`) is refused too, while starting the binary under `perf` or `gdb` works.
- **Another tool's environment, memory, or working directory.** The programs a run starts are dumpable, but each runs in a box of its own.
  Landlock restricts tracing a process outside one's own domain, so no tool reads another's, though each still sees the others' command line and status.

**Without one** ([namespaces](#namespaces)), `/proc` is the machine's:

- there boxed code sees the command line and status of every process your user can see, as any unconfined `dev` does
- it gets a handle from `pidfd_open` on one outside the run, which can't signal it
- the environment, memory, and working directory of a process outside the box stay refused, by the same restriction
- it reads the machine's own network state, though the box reaches none of it: `/proc/<pid>/net` is the network of the process it names,
  so for one outside the box it lists the machine's interfaces, addresses, routes, neighbors, and open connections

**The run's own code** reads `/proc` only in two cases:

- A grant flag names it, which gives the run a process list of its own or is refused ([what's refused](#whats-refused-with-no-process-list)).
- The project's root is `/`.

**A run that starts no program** can read its own process's directory there and nothing else of `/proc`, but for those two cases.
In a project whose root is `/` it reads the whole of it, the machine's where the run gets no process list of its own.
Where the run has no process list of its own, its directory's `net` is the machine's network state (interfaces, addresses, routes, neighbors, and open connections), since the run stays in the host's network.
No host module reads that directory but where the project's root is `/`, so elsewhere only an engine exploit would.

#### The core limit

The run sets its `core` hard limit to 0 before the box, the only limit it lowers, and every program it starts inherits it.
So a crash writes no memory or environment to disk.
It's a guardrail against that accident and not a wall, since deliberate code writes what it holds into a write root.
A process changes only its own limits, since the denylist refuses a limit set on another.

#### The environment

The run changes its own environment in two ways:

- It points the temp and XDG variables into its [temp directory](#the-runs-temp-directory), where it has one.
- It removes the vendored `deno_core`'s diagnostic variables, `DENO_STARTUP_PHASES`, `DENO_LOG_LAZY_LOAD`, and `DENO_SNAPSHOT_IMPORT_GRAPH`, for itself and its tools ([run](run.md#the-process)).

Every other variable it started with stays there, a `gro run`'s too, where an engine exploit reads it ([above](#what-it-holds-and-what-it-leaves)).
Only `gro eval` clears its environment ([eval](eval.md#before-the-box-goes-up)).

Each program the run starts gets a cleared environment with the base set and what it's passed ([spawn](spawn.md)):

- **svelte-kit, vitest, eslint, svelte-check, and tsc** are passed all of the run's.
- **The rest of the builtins' programs** are passed the variables their grant names, like git's under `check`.
- **A program a flag grants** is passed what its `pass_env` names, within what `--allow-run-env=` and the program's own defaults allow ([run](run.md#the-grant-flags)).

#### Where the realm and the box differ

The realm and the box are derived from the same run.
The box's plan feeds the realm one root back, the linked `node_modules` above.

The realm's roots are directories, and its write on the project is the project root.
The box is narrower on the project and wider for the tools.
So a write can pass the realm and be refused by the box, like a genfile's new top-level output, or a write under `.git`, `node_modules`, or another dot-entry outside the tool directories.
It fails as an `FsError` of kind `permission_denied`.
A tool's own such write fails with the kernel's `EROFS` or `EACCES`.
The Node gro writes each ([below](#when-a-command-hits-a-wall) has what each failure says).

### What git, cargo, and rustup read

A command that may start a program reads what git reads outside the project, each file that exists, by its real path.

**Git's global config:**

- `~/.gitconfig`, and `config` in git's directory, `~/.config/git`.
- `config` in `$XDG_CONFIG_HOME/git` too, when `XDG_CONFIG_HOME` is set to an absolute path, and the file `GIT_CONFIG_GLOBAL` names, when it's set.
  A program the run starts is given neither variable unless it's passed on, and git then reads its defaults.
  So even with either set, a default config the box can't read refuses a run that may start git, as it does with neither set.
- `ignore` and `attributes` in each of git's directories.
- The files those configs include (`include.path`, and `includeIf.<condition>.path` whatever its condition)
  and name as `core.excludesFile` and `core.attributesFile`, read from the configs as git reads them.

A dotfile manager often links these, so each is read where it really is.
Nothing inside the project's repository, or reached through it, is granted this way, so the project can't plant a path here.

Any credential or token kept in the config files themselves is readable.
Git's credential store (`~/.git-credentials`, or `credentials` in git's directories) stays unreadable, unless your own git config names it as one of those files.

**Git's own directories**, when they sit outside the project:

- a linked worktree's git directory and the common one it shares
- a submodule's git directory
- the `.git` of a repository the project sits inside

The worktree's and the submodule's are each held to lead back to this checkout.
A `.git` at the home directory or above, like a dotfiles repository's, gets no rule, and git run inside the box fails there.

**What git's files can refuse.** A command that may start a program is refused before the box, exit 2, for any of:

- a git config the box can't read as git does
- an include nested past git's limit
- a config naming a directory, or a path the box can't resolve (`~user/`)
- a `.git` file that isn't a linked worktree's or a submodule's leading back to this checkout

A git that couldn't read them would fail every command, or drop a global ignore unseen.
The refusal says whether the file is the project's `.git`'s, the home config's, or a default config a set variable overrides, which a program reads when the variable doesn't reach it.

**Cargo's files.** A run granted `cargo` by that name, which only `--allow-run=cargo` does, reads what cargo reads outside the project too, each that exists, by its real path:

- Its config files, `config.toml` and the legacy `config`, in the `.cargo` of every directory above the project and in cargo's home, with any registry token kept in them.
- The `registry` and `git` directories of cargo's home, whole, the crates and checkouts it builds from.
  Nothing in the box writes them, so a crate must be unpacked there already.

Cargo's home is `~/.cargo`, and `$CARGO_HOME` too when it's an absolute path, since cargo falls back to the default where the variable isn't passed on.
The rest of it stays unreadable, its `credentials.toml` among it.
The box doesn't follow a config's `include`: cargo fails on an included file it can't read, naming it.

**Rustup's files.** Where the file a program on `PATH` pins is rustup, as a rustup `cargo` or `rustc` is, the run also reads:

- rustup's `settings.toml` and its `toolchains` directory, in `~/.rustup` and an absolute `$RUSTUP_HOME`
- the `rust-toolchain.toml` or `rust-toolchain` of every directory above the project

**What cargo's and rustup's files can refuse.** The run is refused before the box, exit 2, naming the file, for one of these files that isn't a regular file (a FIFO, a directory) or can't be opened.
Cargo drops a legacy `config` it can't read, and rustup a toolchain file, each without a word.
A directory of theirs that is or holds the home directory refuses the run too.

**No link a repository commits picks what cargo or rustup reads outside the project.** A repository can hold the project in a directory of its own, and so write the files above it too. So the run is refused in either case:

- One of their files above the project, outside their own homes, links out of the directory there that holds it, itself or its `.cargo` a link.
- Any path they read, their homes' included, leads out of the project or a directory above it by a link in it.
  `/` and the directories that are or hold the home directory are set aside.

The directories set aside are taken as yours.
So a `HOME` set inside a repository that holds the project lets that repository's links lead git's, cargo's, and rustup's home files anywhere.
A link that stays within the directory holding it is followed, and the file it leads to is read.
A home's own link that stays clear of the project and the directories above it, but those set aside, is the user's, and followed.

The directory of an entry in no project, and the directories above a `cwd` outside the project, aren't read for these files.
So rustup takes its default toolchain there unless `--allow-read=` names them.

### Machine trust

A repo's committed links could otherwise choose which of the machine's other checkouts its runs and their programs read, `.env*` and `.git` included, with no install.
Every directory outside the project the box would read whole, a package linked into the project or into a linked package in turn, and where a symlinked `node_modules` leads,
needs this machine's trust for the project before the box goes up, a [boundary](glossary.md#boundary), a native check before it.
A run whose box would read one not trusted is refused, exit 2, naming each and how it's linked:

```
error: the kernel box would read directories outside the project, whole, .env* and .git included, that this machine doesn't trust for it, so gro refuses the run:
  /home/you/dev/sibling (linked as node_modules/sibling)
  /home/you/dev/far (linked from /home/you/dev/sibling/node_modules/far)
hint: trusting them is for whoever owns this machine, with `gro trust` in /home/you/dev/project
```

**The commands:**

- `gro trust`, run in the project's root, trusts each directory its boxed runs read that isn't trusted yet, and prints each, or one line when there's none.
- `gro untrust` drops everything trusted for the project at the working directory, and writes nothing where there's nothing to drop.
- `gro policy` lists each directory with whether it's trusted, or says the box refuses the project's `node_modules` link ([authority](authority.md#listing-it)).

Neither `gro trust` nor `gro untrust` asks for a terminal, and gro can't tell an agent from a person.
So a harness driving an agent can deny it `gro trust`, a [guardrail](glossary.md#guardrail).

Their exit codes:

- `0` for what they trusted or dropped, and for nothing to do
- `1` for what fails to read or write
- `2` for no store, or a store refused as it's read, and for `gro trust` also:
  - no project there
  - a `node_modules` link the box refuses
  - a store inside the project or a directory its runs read
  - a directory holding the home directory, or whose path isn't UTF-8
  - a filesystem with no file handle

**The [trust store](glossary.md#trust-store)** is one file, `trust.json`, in `$XDG_STATE_HOME/gro` where that is an absolute path, else in `~/.local/state/gro`, the home directory as `HOME` names it.

- **A project's entry** is keyed by its root's real path and its root directory's file handle, which changes when the directory is removed and made again.
  So a project cloned again at its path, or moved, is asked again.
- **Each trusted directory** is matched by its real path exactly. A directory the closure gains later is refused alone, and one it loses is passed over.
- **A linked worktree** whose `node_modules` links its own main checkout's needs no trust for it, its backlinks checked as git's directories are. The packages linked there do.
- **A directory holding the home directory** is never trusted, and is refused first, since the default store lies beneath it.
- **With no store**, or no file handle for the project's directory, a run reading a directory that needs trust is refused, naming why.
- **The store is read** only for a run whose box reads such a directory, with the policy file's care: no symlink at its name, no other link, the user's own and no one else's to write, at most 4 MiB.
  It's written under a lock by a fresh file renamed over it.

**No run's box may write the store.** A run is refused, exit 2, in either case:

- A rule of its box that writes holds the store's directory or lies in it, like `--allow-write=$HOME/.local/state`, `--allow-run-write=` naming it, or the project's own tool directories and entries.
- The store lies in the project or a directory it reads.

That check is taken only where the box has a rule that writes beyond its private directory and `/dev/null`, or a directory outside to trust.
So a plain `gro run` pays nothing for it, and a store lying in such a run's project isn't flagged.

What defeats it:

- whoever trusts
- a command run outside the box writing the store (an install, `dev`, `-A`, the Node gro, a shell or an editor), which holds for every project
- a project made again at its path on a filesystem whose file handles don't change when a directory is made again

What skips it:

- Runs in no box (`-A`, a fallback), since they read what they're granted anyway.
- An entry in no project, whose box reads no linked directory.
- `gro eval`'s box. Eval imports no host module that reads, and its loader loads only what a linked package's `exports` name.
  So a linked directory no one trusted is still read by an exploit of eval's engine, and by an `exports` pattern that reaches a JSON file in it.

### `gro run`

`gro run` starts in the same box, its rules derived from its grant flags and its entry rather than a closure.
Its root is the entry's project root, the directory of the first project's `package.json` at or above the entry ([resolver](resolver.md)).

- **The flags** widen it as a command's grant flags do.
  - A write flag naming the root gets the root's top-level entries as the run started, but `.git`, `node_modules`, the dot-entries, symlinks, hard-linked files, and the policy file.
    So `--allow-write=.` writes neither `.git` nor a new top-level entry.
  - A write flag holding the root is refused.
  - A relative flag path through a symlink is noted, never refused, the command line being the person's ([run](run.md#the-grant-flags)).
- **Linked packages**, and where a symlinked `node_modules` leads, need this machine's trust as a command's do ([above](#machine-trust)).
- **A run that may start a program** gets the pinned files, `node_modules`, and its private directory.
  Outside the root it reads these only when a flag asks for them ([above](#what-git-cargo-and-rustup-read)):
  - git's home config and the project's git directories, when `--allow-run=` names `git`
  - what cargo reads, when it names `cargo`
  - what rustup reads, when a program it names is rustup's

  Each program runs in a box of its own ([below](#a-box-for-each-tool)), writing what `--allow-run-write=` names for it.
- **`--allow-temp`** gets the private directory too, where `fs.temp_dir` makes its directories.

An entry in no project has its own directory as its root, of which the box reads only what a flag names:

- **The import graph is read before the box goes up.** That's each module an import names by a string literal, static or `import()`, with the `package.json` files resolving it (the type markers above it among them).
  It never reads a JSON module this way.
  It reads nothing outside that directory but those type markers and what `--allow-read=` names.
  So it reads no package that a project nested there links from elsewhere. The refusal names `--allow-read=` for the package's directory as the fix.
- **The loader serves those bytes** by each file's identity, never reading the directory again.
  Anything else loads only from a directory `--allow-read=` names: a module outside that graph, an `import()` of a name built at run time, a JSON module, or a file that appeared since.
- **A program reads that directory**, its working directory among it, only as `--allow-read=` or `--allow-run-in=` names it (`--allow-read=.` from there), or all of it as `--allow-run-write=` names it for that program.
- **A `node_modules` there**, or the one it links to, gets no rule of its own.
  The run reads such an entry's modules before the box goes up, a project nested in its directory and that project's packages included, and only beneath that directory or one `--allow-read=` names.
- **An entry in the OS's temporary directory itself** has its private directory made in its own root, which no project holds.
  So `gro run --allow-temp /tmp/x.ts` runs, and so does a run there that may start a program, whose programs read nothing of that directory.
  A flag that gives a program that directory is refused there, since the program would read the others' temporary directories through it.

`gro run`'s box goes up as a command's does ([below](#how-it-goes-up)), with two differences.
Its entry is resolved first on the main thread and its pins made beneath the root.
Then an entry in no project's import graph is read, on a thread joined before the box.

What refuses a command's box refuses it too, exit 2, like a directory on stdin or a linked directory this machine doesn't trust ([exit codes](#exit-codes)).
So do these:

- **A root that is or holds the home directory**, found by a `package.json` or a `node_modules` at or above the entry, before anything changes.
- **A box that can't go up**, with the kernel below the floor or a build with no snapshot. Under `GRO_FALLBACK=all` it runs in no box after a `note:` line saying so.

`-A` runs in no box, unconfined, and says nothing.

What it leaves, beside what a command's box leaves ([above](#what-it-holds-and-what-it-leaves)):
an exploit of the engine under an entry in no project reads the modules of the import graph the run read before the box, which the process holds in memory.
It reads nothing else of that directory but what a flag names.

### How it goes up

`gro` takes the box's steps on its one thread, before V8 or any other thread starts, in an order that keeps a fallback an unchanged process:

1. **The pre-pass** reads the command's closure, the grant flags, and the project.
   For `gro task <path>`, and every command it doesn't send to the Node gro, it also reads the [policy file](authority.md#the-policy-file).
   It holds no descriptor when it returns.
   - It refuses a name that's no builtin itself in a project that installs no Gro, exit 1, listing the builtins.
   - A [fallback](glossary.md#fallback) the command line alone decides runs the Node gro here, in the process the Node gro would have.
     One the project's files decide is refused unless `GRO_FALLBACK=all` ([authority](authority.md#what-the-first-release-is-for)).
   - `-A` before the command word is refused as `-A comes before the command, and gro runs each command of Gro's in a kernel box, which -A can't lift: …`,
     ending with the whole command on the project's Node gro, or that it installs none.
     An `--allow-net=` list in that command prints as `…`, and a grant flag there that takes a list and has no `=` is refused as that instead.
   - Before `run`, as in `gro -A run x.ts`, the refusal says grant flags go after the command word, like `gro run -A`.
   - Before any other word of gro's own, like `eval` or `policy`, which takes no grant flags,
     any grant flag is refused before the pre-pass, reading no project, as ``-A comes before the command, and `gro eval` takes no grant flags``.
2. **It refuses what can't run boxed**, before anything changes:
   - A binary built without its snapshot, which would read its own sources from its build tree, exit 1.
   - `-A` after the command word, whose unconfined spelling is the Node gro, exit 2, as
     `error: -A would run a command of Gro's unconfined, and gro runs each in a kernel box: the project's Node gro is the unconfined spelling (node_modules/.bin/gro format --check)`.

   Each message naming the Node gro names the project's:
   - `node_modules/.bin/gro` for the Gro it installed.
   - `./dist/src/gro.js` in Gro's own checkout (its `package.json` names `@fuzdev/gro`), its build's Node CLI.
     It's named by its path since a `gro` on `PATH` may be gro rather than a Node gro.
     It runs only in a built checkout: with no `dist/`, the shell finds nothing to run, exit 127.
   - Where it has neither, the message says this project installs none, most with `npm i -D @fuzdev/gro`.
3. **It probes the kernel and the standard streams, checks the project root, and finds the policy file's packages**, changing nothing.
   - **The kernel.** There's no box where its Landlock is missing, off, or below its sixth ABI, or a seccomp filter the process inherited refuses its calls.
     That's a fallback the host decides, which is refused, exit 2, naming `GRO_FALLBACK=all` ([authority](authority.md#what-the-first-release-is-for)).
     Under it the command runs on the Node gro after a `note:` line saying so.
     A project with no Node gro to run, none installed and, in Gro's own checkout, none built, is refused too.
   - **The streams.** A socket on stdin, stdout, or stderr that isn't a connected unix stream is refused, exit 2, since a box can't hold where it leads, so an inetd-style launch fails.
     So is a directory there, which would lead past the run's mounts.
     A pipe, a file, a terminal, `/dev/null`, and a connected socket pair, like Node's `spawn` makes, pass.
   - **The project root.** One that is or holds the home directory `HOME` names, each read by its real path, is refused, exit 2.
     The box reads the root whole, so a stray `~/package.json` would hand the run all of the home directory.
     The root is the working directory, so run the command from a project of its own, or remove that `package.json`.
     A fallback to the Node gro, which no box holds, is never refused for it.
   - **The policy file's packages.** It finds each package the file accepts in the project's `node_modules`.
     It refuses, exit 2, an entry whose package is the project itself or a link to a directory holding it, or two entries naming one package.
4. **Then the first change**: it closes every descriptor it inherited above stderr, and from here nothing falls back. Then it:
   - enters its namespaces, the network's and the process list's for a run that may start a program or reads `/proc` as [namespaces](#namespaces) says, from where the run is another process than the one you started
   - drops its capabilities but the one that makes the run's mounts
   - marks itself not dumpable
   - lowers the `core` limit, and raises its open-files soft limit, as Node does
5. **It opens the OS's temporary directory** by its real path.
6. **It resolves once what the run and its box both use**: the directories the grant flags list, the programs it pins, `node` among them, and the working directory.
   It refuses, exit 2, a directory listed inside the project that leads out of it through a symlink, or through one into a dot-entry or `node_modules` it doesn't name.
7. **It derives the box's plan** from that resolution and the disk's facts, read once, checks this machine's trust of the directories outside the project the plan reads ([above](#machine-trust)), and prints the plan's note.
   The plan refuses, exit 2, the flags, links, and files the list below names.
   - A `node` on `PATH` that's a script, like an asdf or nodenv shim, reads its manager's tree under the home directory. So its refusal names the shim and the fix:
     the real `node` first on `PATH`, or `--allow-run-in=` naming a directory that holds the shim, like the version manager's, which lifts the refusal.
   - A native shim, like volta's, can't be told apart from `node`, and its tools fail inside the box.
8. **It refuses**, exit 2, an OS temporary directory inside the project, and then a grant flag's directory that reaches `/proc` where the run got no process list of its own.
   Then it removes the stale private directories and makes its own, where it has one, then the tool directories.
9. **It sets the run's environment**, the temp and XDG variables pointed into the private directory and the vendored `deno_core`'s diagnostic variables removed.
   It puts `SIGCHLD` back at its default, so each tool it starts is reaped by its own handle.
10. **The box goes up.**
    1. It opens the rules from the same plan, so a rule and the pin it admits can't name different files.
    2. It makes [the run's mounts](#the-runs-mounts) from them, drops the last capability, and opens a terminal on stdin, stdout, or stderr again on those mounts.
    3. It refuses, exit 1, a process holding a socket above stderr, an `io_uring`, or a file above stderr open for writing.
       Such a file would stay writable past the walls, since Landlock checks a file only when it's opened.
       A correct run holds none of them but its ends of up to two socket pairs: the one it asks the [network helper](#network) by,
       and, where it has a process list of its own and was started in a terminal, the one it asks [for the terminal back](#giving-the-terminal-back) by.
    4. It installs Landlock and the denylist.
    5. It prints the `note:` line when a run that may start a program got no namespaces, or no process list of its own.
    6. It starts V8 on a thread of its own.

From the first change on, a path planted where the box opens a rule or makes a tool directory refuses the run, exit 2, as the plan's refusals do,
and a step that fails ends the run, exit 1.
A program that preloads a library starting a thread (`LD_PRELOAD`) can leave the process with more than one, which the box refuses, naming the count, exit 1.

**A bare `gro` and `gro -v`** are answered natively, running no JS ([task](task.md#a-command-on-gro)), and print their answer in no box. They take only:

- step 1, which reads the policy file
- of step 3, the kernel's probe: below the floor they're refused, or under `GRO_FALLBACK=all` sent to the Node gro, as any command is
- of step 3, the finding of the policy file's packages, refused as any command's is

No other step runs, so none of its refusals or notes applies.
A build with no snapshot answers them, their standard streams aren't held to the box's, and their project root may be or hold the home directory, which a command run on gro refuses.

#### Exit codes

A command of Gro's on gro exits with Gro's code, as a run does.
It exits `2` when it's refused before anything runs:

- its grant flags, `-A` before or after the command word among them
- a write flag or a program's write directory naming a directory that holds the project root
- a write on the project's top-level entries where the project's root is `/`, which the run's mounts can't make writable
- a directory a grant flag lists inside the project that leads out of it through a symlink, or through one into a dot-entry or `node_modules` it doesn't name
- a directory a grant flag lists that is, lies in, or holds `/proc`, where the machine refuses the run a process list of its own
- `--allow-run-write=` naming a program the command may start by no name, or by one two programs share
- a program's write directory under a dot-entry or `node_modules` where gro's own code writes the whole project and no `--allow-write=` names it too
- `GRO_FALLBACK`'s value, a working directory with no project's `package.json`, or a project's `package.json` or installed Gro's that can't be read
- a policy file it doesn't take, read in the pre-pass, or an entry of it naming a package that is the project or holds it, or two naming one package
- a forwarded section turning off a check the command's invoke runs, like `-- gro gen --no-check` after `check` ([task](task.md#a-forwarded-section-that-turns-off-a-check))
- a `node` on `PATH` that's a script
- a `node_modules` symlink to anything but another checkout's `node_modules`, or git's files the box can't read for a command that may start a program, or cargo's or rustup's for one granted them
- a directory outside the project the box reads, a linked package or another checkout's `node_modules`, that this machine doesn't trust for the project, or one holding the home directory, or none can be trusted, with no store or no file handle for the project's directory (`1` where the store or the handle can't be read)
- a rule that writes holding this machine's trust store or lying in it, or the store inside a directory the box reads, where the box has a rule that writes or a directory outside the project to read
- a socket on stdin, stdout, or stderr that isn't a connected unix stream, or a directory there, or an OS temporary directory inside the project
- a project root, the working directory, that is or holds the home directory
- a flag or rule a program's box takes holding the OS temporary directory for a command that may start a program (`--allow-read=/tmp`, `--allow-read=/`, `--allow-run-write=vitest:/tmp`, never `--allow-write=`)
- a path planted where the box opens a rule or makes a tool directory, like a symlink
- a fallback the project's files or the host decide without `GRO_FALLBACK=all`, the one the host decides where Landlock can't hold the box among them, or a fallback with no installed or built Node gro or no `node` to run it

It exits `1` when:

- the pre-pass refuses a name that's no builtin
- the grants table or the working directory can't be read
- `node` fails to start
- the binary was built without its snapshot
- a step of the box fails once the first has changed the process, like:
  - a namespace left unusable
  - a mount or a tool directory that can't be made
  - a linked `node_modules` whose target can't be looked at
  - a process with more than one thread

When it falls back it exits with the Node gro's code.
That includes the fallback `GRO_FALLBACK=all` allows where Landlock can't hold the box.

### When a command hits a wall

A tool that meets the box fails with the kernel's own error:

- **`EROFS`** ("Read-only file system") for a write anywhere the run doesn't write, where it has [mounts of its own](#the-runs-mounts).
  A read-only mount answers before the kernel looks for the entry, so removing or renaming one that isn't there says `EROFS` too.
- **`EACCES`** for any other path its rules leave out, like a read, or a write in a directory another tool writes.
  It takes precedence over `EXDEV` where the box also refuses writing at either end of a move, or making the entry where it lands, like a symlink in a plain directory.
- **`EXDEV`** for a move or hard link:
  - between two directories the run writes separately
  - between two directories where either is or lies in a directory the box writes plain and lies in none it writes whole.
    Those are a tool directory, and a directory `--allow-run-write=` names that is, lies in, or holds one or a linked `node_modules`'s target.
  - into a directory that grants more than where the entry is, like a tool's temporary directory, which is executable, from the project
- **`ESRCH`** for a signal to a process outside the run, like an editor, or a dev server it didn't start. Where the run has no process list of its own it's `EPERM`.
- **`EPERM`** for:
  - a change of a file's owner
  - setting a terminal it was handed exclusive (`TIOCEXCL`), as some serial tools lock their line
  - a socket of a family the box refuses, like netlink, which lists the network interfaces
  - a socket's `ioctl` for an interface's address or settings, as `ifconfig` makes, for the run's own loopback too
- **`ENOSYS`** for a call family the box refuses.

Gro's own code fails with a `permission_denied` `FsError`.
A `rename` the box refuses between two directories fails with `io_error`, its cause the kernel's words ([fs, case by case](fs.md#case-by-case)).

#### What the error and the note say

The `FsError`'s cause gains what the box lets the command write and what stays read-only, as in

```
Permission denied (os error 13): the run's kernel box lets gro gen write only to the top-level entries the project had as it started (but .git, node_modules, the dot-entries, symlinks, hard-linked files, gro.policy.json) and a temporary directory of the run's; .git, node_modules, the other dot-entries, gro.policy.json, and a new top-level entry stay read-only
```

It gains that when the path the write reaches lies under none of the box's write rules, resolved within the run's roots as Landlock checks each op:

- **For a `remove`, either end of a `rename`, a `symlink`, or a `mkdir`**, the path is the directory the entry sits in, which is what the kernel checks.
  So removing or renaming a top-level entry names the box, since the project's root itself isn't writable.
- **For a file written or a copy's destination**, it's the whole path, a final symlink followed.
- **For a mode or time change**, the cause is gained only where [the run's mounts](#the-runs-mounts) refused it, since Landlock checks neither.

A refusal of a path the box writes, like a file's own mode refusing it, gains nothing.
These refusals print no cause either:

- a write through a dangling symlink, resolved only to its own parent
- a recursive `mkdir` or copy through a symlink on the way

A run can exit nonzero after a tool it started ended other than by exiting 0, and not by the run's own signal.
Such a run ends with a `note:` line naming the box's network, writes, and what each tool may run, as in

```
note: a tool the run started ended other than by exiting 0, which may be its own failure and not a wall; gro test's tools each ran in a kernel box of their own inside the run's, which lets them reach no network but the run's own loopback, write only to a temporary directory of their own and to their own directories (svelte-kit: .svelte-kit, node_modules/$app, node_modules/.vite-temp; vitest: .svelte-kit/generated/dev, .svelte-kit/types, node_modules/.vite-temp, node_modules/.vite/vitest, src), and run only the system's programs, the programs the run grants, and what node_modules and their temporary directory hold: a tool that hits a wall fails with EROFS ("Read-only file system") for a write anywhere else (ENOENT from Node's recursive mkdir), or with EACCES, EXDEV, EPERM, or ENOSYS, or finds no network (ENETUNREACH, or EAI_AGAIN for a host name); --allow-run-write=<program>:<dirs> lets one of them (svelte-kit or vitest) write more, --allow-read=, --allow-run=, and --allow-run-in= widen every box, --allow-write= widens only what Gro's own code writes, and --allow-net= only what it reaches
```

The note can't tell a wall from the tool's own failure, so it says the failure may be the tool's own.
A tool that exits nonzero by design, like `git diff --quiet` or a `grep` that finds nothing, ends as one at a wall does.

Both the cause and the note are built from the rules the box installed, and both are review signals, which the run's code can print as well.

**The cause** names tool and flag directories.

- It leaves out the directories `--allow-run-write=` gives a program, as gro's own code can't write there.
- It names the top-level entries only where gro's code writes the project, and the policy file as read-only only there, where the project has one.

**The note**, here for `gro test --allow-run-write=vitest:src -- -u`, never names what `--allow-write=` names. It names:

- Each tool's own directories: the tool directories the box made for it and what `--allow-run-write=` gives it.
- The programs the command may start.
- What the tools may run, which is the [Execute](#execute) rules the box installed:
  `node_modules` (or a linked package), their temporary directories, and the directories `--allow-run-in=` names, each only where the box has one.
  Then in parentheses comes what some programs run besides: rustup's toolchains for one of rustup's programs, and for `cargo` what `--allow-run-write=` lets it write.

Where the host refuses the namespaces the note's clause reads "reach no network".
It names no `EROFS` and no `ENETUNREACH` there, since the run's denylist refuses the socket itself, with `EPERM`.
A lookup of a host name still fails with `EAI_AGAIN` there, which the note names.

#### An interrupted run

A tool that meets a wall can retry rather than fail, like `cargo` reaching for a registry the box doesn't reach.
A run that captured its output shows nothing until it's interrupted.
So an interrupted run prints one `note:` line instead,
saying a boxed tool that looked stuck may have been waiting on the network or an unreadable directory (`--allow-read=`).
It's a review signal, and one line, since Ctrl-C is how a watch mode is quit.

- **A run that a `SIGINT`, `SIGTERM`, or `SIGHUP` ends** while a tool it started is alive prints the line before it ends, on a line of its own where stderr is a terminal.
  The handler writes it after it kills the tools. A stderr not writable within a tenth of a second is given up on.
- **A run that fails after a tool was interrupted**, ended by one of those signals or exiting with its code (129, 130, or 143), prints it last.
  If another of its tools failed, it prints that one's walls note instead.
  This covers a watch mode that reads the terminal raw, like `gro test -- --watch`, which takes Ctrl-C itself and exits 130, so gro gets no signal.
- **A `SIGKILL`** prints nothing.

#### Widening the box

The grant flags, right after the command word, widen the box for one run:

- **A read outside the project**, like a tool's config or cache under the home directory, takes `--allow-read=<dir>`.
  Without it the tool finds the path unreadable, and fails with `EACCES` or runs as though there's none.
- **A write of Gro's own code outside the write roots** takes `--allow-write=<dir>`, naming the directory itself, never one that holds the project root.
- **A tool's own write**, like a test updating its snapshots or `eslint --fix`, takes `--allow-run-write=<program>:<dirs>`, like `gro test --allow-run-write=vitest:src -- -u`.
- **A program run from a directory outside `node_modules` and the system's** takes `--allow-run-in=<dir>`.
- **A host the project's config or a genfile fetches through `net`** takes `--allow-net=<hosts>`, like `gro gen --allow-net=api.example.com`.

What no flag reaches:

- **A new top-level entry.** `--allow-write=.` adds a rule for each entry the project has as the run starts, so make the entry before the run.
- **A dot-entry, by the root's flag.** A dot-entry stays read-only made or not, unless it's a directory a flag names, like `--allow-write=.github`.
- **A top-level file, by an atomic `write`.** It makes its fresh file beside the one it replaces, so it replaces only a file in a directory the box writes.
- **The policy file.** A flag names a directory, and one naming the root leaves the file out.
- **A tool's network past the run's own loopback.** `--allow-net=` widens only what Gro's own code and the project's modules reach.

What no flag reaches runs on the Node gro, `node_modules/.bin/gro <command>`, or `./dist/src/gro.js <command>` in Gro's own checkout, which confines nothing.

### A box for each tool

Each program the run starts runs in a box of its own, nested in the run's, at every launch of a command of Gro's or of `gro run`.
A `gro run` in no box (`-A`, or under `GRO_FALLBACK=all` where the box can't go up) launches its programs in none.

**What it stops:**

- A test or an ESLint plugin can't plant in these, which something later runs or trusts:
  - what `vite build` runs, `.svelte-kit/generated/build` (svelte-check's own code can, [above](#what-it-holds-and-what-it-leaves))
  - the optimized dependencies a later `dev` loads from `node_modules/.vite`
  - the tsconfig and types `node_modules/$app` hands every later checker
  - fuz_css's `.fuz/cache`
- No tool leaves a symlink in a tool directory or a linked `node_modules` for a later one to write through.
- The nested boxes also keep a tool from signalling Gro or another tool and from reading another's environment, memory, or working directory through `/proc`.

**What it leaves:**

- The project's own config, which runs in every tool and which `dev` runs unconfined.
- A write into a tool's own directory that something else picks up:
  a dev server already running, like a test's write into `.svelte-kit/generated/dev`, or a later run of the same tool, like a test's into Vitest's module cache.
- A tool's view of the others, and the terminal. It still reads what they write in the project, sees their command line, status, and descriptor numbers in `/proc`,
  gets a handle from `pidfd_open` on another or on the run, one that can't signal, and can take the terminal's foreground.
- What a flag names for a tool, written by everything that tool runs: its config, plugins, and tests.
    Code in the run can start the tool with arguments of its own.

**What it writes:**

- Each has a temporary directory of its own, named by the program's place among the run's programs, never by its name.
- A program of the grants table writes the tool directories its grant's `write` names, of those the run made, with no symlink, FIFO, or moved-in entry ([tool directories](#tool-directories)).
  One of the table whose grant names none writes only its own temporary directory: tsc, ESLint, and git.
  So does any other program, like one a flag grants.
- Each also writes what `--allow-run-write=` names for it, and nothing another program's flag names.
- No program's box takes anything `--allow-write=` names, not even its read. A tool that must read what Gro's code wrote outside the project takes `--allow-read=`.

**No command's closure grants npm.** Installing is never a grant inside a run, so a command that installs, like `sync --install` or `check --install`, runs on the Node gro.
A boxed `gro sync` refuses npm to its config and genfiles unless a flag grants it, as a flag would any program.

**What a program needs from outside the project**, whatever run starts it, is a row of gro's program needs, for git, cargo, and rustup. A row says:

- the variables the program may be passed with no flag ([run](run.md#the-grant-flags))
- what the run's box then reads, which every program's box reads with it ([above](#what-git-cargo-and-rustup-read))
- what the program's own box alone executes

Each row is a [boundary](glossary.md#boundary), the kernel's rules with gro's native checks on what its own realm reads and starts.

- **Cargo's box executes what cargo writes**, so a `build.rs`, a proc macro, or a test reads what cargo's box reads, the project, the registry, and a token in a config file among it, and writes what cargo writes.
  No other program's box executes those directories, nor does Gro's own code find a program in them without `--allow-run-in=`.
- **Rustup's toolchains** are executed by the boxes of rustup's programs alone.

**How it's made** (`gro_runtime`'s `confine/program.rs` and `host/spawn/launch.rs`):

- A program's box is built at its first launch and kept for every launch after.
  There's one for each name the run grants a program by, and one for each program found beneath an exec root.
- A box that can't be built fails each launch of its program, `launch_failed`, as the first did.
- Landlock restricts the thread that installs its rules. So a launch starts a short-lived thread, which restricts itself with that box and then spawns the program.
  The program inherits the narrower box. Nothing re-executes the binary.
  - A child that sets `PR_SET_PDEATHSIG` while the short-lived thread that started it still runs is killed when that thread ends.
  - A signal sent to that thread alone as it ends is lost.

## Designed

What the box doesn't have yet, and what's undecided. [status](status.md) has what's built and what isn't across the runtime's docs.

- **A write-deny overlay** would refuse Gro's own code a write into `node_modules/$app` ([tool directories](#tool-directories)).
  The project's Vite config, which `svelte-kit` runs, would still make it.
- **A copyable fix** under the grant diffs ([the terminal](#the-terminal)), which the host prints only from its own commands (`gro check`, `gro policy`), never inside a run's output stream.
  It would be a fixed command with no arguments, which recomputes the diff itself.
  So copying a forged one would widen nothing beyond the real diff.
- **Resource limits** ([what's built](#resource-limits)): a heap cap, a wall clock, and output caps per run kind, and a hard deadline behind eval's cooperative stop.
- **An unconfined phase** ([runtime](runtime.md#gros-workflow-on-the-runtime)), like Gro's `publish` and `deploy`, would unbox the whole invocation, including the build it runs.
  Confining the build and unboxing only the pinned git and npm commands is the lean.

### Open

- **A code cache for unconfined runs.** A cache entry is code to V8, so whoever writes one runs code in the next run that reads it.
  The confined process is the one that compiles, so an entry it wrote can't be trusted, and confined runs read no code cache a run wrote.
  The only one they read is the build's, carried in the binary as its snapshot is.
  It holds Gro's own embedded code and the files of its peers that code loads, and a peer's entry is handed only to a file whose code is the code the build compiled.

  If a measurement shows one worth it for a project's code, the route is a writer outside the box compiling from source itself.
  Whether runs under `-A` get a cache is undecided, and none is built.
- **Secrets in the project.** The run's box reads the whole project, so `.env*` and any credential kept in the tree stay readable to every process in it.
  The read-deny overlay is designed, not part of the first release.
  As a check of the runtime's own `fs` it would refuse them to Gro's own code and the project's beside it, never to a tool, which opens a file itself ([authority](authority.md#what-the-first-release-is-for)).
- **Browser tests.** Chromium's sandboxes need a setuid helper or a user namespace, neither of which works inside the box.
  How a browser-driven test runs under a task is open: a named grant that spawns it outside the box, or an unconfined phase.
- **Hard links** in the read-deny overlay. Refusing a confined read of any file with more than one link closes the gap but breaks pnpm's hard-linked `node_modules`.
  Matching a read's inode against the denied files is the alternative. Undecided.
- **Platforms:** all of this is Linux's. macOS and Windows get their own designs, never a translation of these rules.
