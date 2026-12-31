//! The builtin modules against their Node implementations: each case of
//! `tests/fixtures/host/cases.json` run under `gro run` and held to what
//! the Node implementation printed for it, `expected.json`, which
//! `oracle.js` there writes under Node and Gro's own tests check against
//! Node, so neither side needs the other's runtime. A value that differs
//! by design is named in the case's `differs`, with the builtin's value
//! and why; everything else, the exit code and stderr included, is equal.
//!
//! Then every builtin in a patched realm (`tests/fixtures/host/patched/`):
//! a builtin's backing script runs at its first import, which can be after
//! user code replaced the intrinsics, so each row of the table is imported
//! for the first time, and everything it exports or reaches exercised (a
//! function called, with hostile arguments too, a class constructed, a
//! getter read, a setter given a value), with every intrinsic a program can
//! reach a reporting trap, and must be what it is in a realm nothing
//! patched and use no trap. A run reports as it goes, a line of JSON for
//! each thing, a call before it's made, so a call that ended the process,
//! as `exit`'s do, left which it was and what it used: the entry is run
//! again without that call, to a run that gets to its end, and each call
//! that ended one is held to the code it exited with.
//!
//! And every builtin's first import started short of stack
//! (`tests/fixtures/host/forced/`): an `import()` runs the backing script on
//! its caller's stack, so one with too little left has the module built
//! from the event loop instead, whole, and every import of a builtin, in
//! whatever order its first ones interleave, gets the one module.
//!
//! And every builtin imported, deferred, and imported again: each import
//! gets the one module.
//!
//! And `fs`'s confinement, which no Node case can hold: every way out of a
//! handle and out of the run's roots refused, a special file stat'd without
//! waiting, a forged or borrowed handle refused, a polluted `then` adopted
//! by no record or handle a member settles with, and each refused reach failing the run, listed; the
//! rule that no remove or rename moves a root's directory or gains a
//! scope, and a copy's read judged by the handle's; and what no committed
//! tree or Node run can show: a FIFO's read refused at once, where Node's
//! waits, a name that isn't UTF-8, and listings holding no descriptor.
//!
//! And every copy a builtin makes of what a program passes, where memory
//! has no room for it, which Node shows only at sizes no case is run at.

// clippy's test allowance covers `#[test]` functions, not their helpers
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test's setup fails by panicking"
)]

#[path = "../support/mod.rs"]
mod support;

mod differential;
mod fs_hints;
mod fs_reads;
mod fs_roots;
mod fs_rule;
mod fs_temp;
mod imports;
mod patched;
mod spawn;
mod unallocated;

use std::path::PathBuf;

fn fixtures() -> PathBuf {
    support::fixtures("host")
}

/// The grant that lets a test import every row, `env` among them, with
/// the variables [`patched::run_entry`] sets and one named `hostile`, as a hostile
/// array's one name is.
const GRANT_ENV: &str = "--allow-env=GRO_PATCHED_SET,GRO_PATCHED_UNSET,hostile";

/// The grant to make the program `tool`, a `#!` script in the `bin` of
/// the project [`patched::patched_project`] makes, which [`patched::run_entry`]'s `PATH`
/// names, so the spawn root makes a handle of it and its methods get past
/// their grant, and one named `hostile`, as a hostile array's one name is,
/// which no `PATH` has; a run that finds neither grants names that are
/// missing, which a run may.
const GRANT_RUN: &str = "--allow-run=tool,hostile";

/// The grant that lets a test import `net`, of a host nothing asks.
const GRANT_NET: &str = "--allow-net=localhost:3000";

/// The hint closing the hints when any names a grant flag to add.
const HINT_GO: &str =
    "hint: grant flags go right after the command word, before any path or other arg";

/// The hint after an fs refusal that a grant to read lets through.
const HINT_READ: &str = "hint: add --allow-read naming the directory to grant what fs refused";

/// The hint after an fs refusal that a grant to write lets through, once
/// the directory granted is opened.
const HINT_WRITE: &str = "hint: add --allow-write naming the directory to grant what fs refused, \
                          then open it with fs.open_dir and write through that handle";

/// The hint after an fs refusal of the project's making an entry under a
/// new name at its root's top level, which the run's box keeps read-only
/// whatever the flags grant, in a build that runs in its box; with no box,
/// [`HINT_WRITE`].
const HINT_TOP_LEVEL: &str = if cfg!(feature = "snapshot") {
    "hint: a new entry at the project's top level stays read-only in the run's box, so add \
     --allow-write naming a directory already there, open it with fs.open_dir, and write \
     through that handle, or create the entry before the run"
} else {
    HINT_WRITE
};

/// The hint after an fs refusal through a handle whose scope lacks the op,
/// on a directory a root already grants it in.
const HINT_OPEN_DIR: &str = "hint: the run grants what fs refused, but a handle keeps the \
                             grant it was opened with, as fs.project keeps the project's: \
                             open the directory with fs.open_dir and use that handle";

/// The hint after an fs refusal of a path that left every root holding it
/// through a symlink whose target leaves the root by its text.
const HINT_LINK: &str = "hint: fs refused a symlink leaving its root \
                         (an absolute target, or a .. above the root, even one leading back in): \
                         keep the link relative within its root, or open its target's \
                         directory by its own path with fs.open_dir, under a flag naming it \
                         where no root already holds it";
