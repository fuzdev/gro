//! What each subject of an instance's box may do at a path, listed from the
//! instance alone, never from its plan.
//!
//! The list is the box's promises and what each grant asks for, written out
//! as one set of reasons, each a directory and the rights it gives a
//! subject: the system's directories, the run's private directory, the
//! project and what its `node_modules` leads to, what a program needs (the
//! pinned `node`, cargo's file and rustup's toolchains, git's home config),
//! the tools' directories, the root's entries the closure writes, and each
//! grant flag. A subject's rights at a path are the union of every reason
//! on it or a directory above it, as the box's rules join.
//!
//! The plan's properties (`confine/tests/properties.rs`) hold the model to
//! it over the whole product, and `gro_cli`'s `run_box` holds the kernel to
//! it over the sample, so a mistake the plan and the model share still
//! fails, and the list needs no fault of its own: a wrong reason fails
//! both. The promises stay their own statements in the properties, so a
//! reason the list gets wrong can fail one of them too.
//!
//! Its limits are the model's (`confine::model`): no refer rule, no
//! symlink followed, a program's own temporary directory in no plan.

use std::path::Path;

use super::instance::{
    Cargo, Instance, LINKED_NM, Layout, NODE, PACKAGE, POLICY_FILE, Place, ROOT, RUSTUP, ToolSet,
    VITEST,
};
use crate::confine::tool_dirs::ToolDir;

/// The run's private directory, where the properties anchor it.
pub const PRIVATE: &str = "/tmp/run";

/// Whose box is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject<'a> {
    /// The run's.
    Run,
    /// A program's the run starts that writes nothing of its own.
    WritesNothing,
    /// A program's, by its name in the run (`node_modules/.bin/vitest`,
    /// `cargo`).
    Program(&'a str),
}

/// Every subject of `instance`'s box: the run's, and, where it may start a
/// program, one writing nothing, each tool of its closure, and a granted
/// cargo, a proxy of rustup's that executes its toolchains.
pub fn subjects(instance: &Instance) -> Vec<Subject<'static>> {
    let mut all = vec![Subject::Run];
    if instance.may_start() {
        all.push(Subject::WritesNothing);
        all.extend(
            instance
                .tools
                .tools()
                .keys()
                .map(|name| Subject::Program(name)),
        );
        if instance.cargo != Cargo::No {
            all.push(Subject::Program("cargo"));
        }
    }
    all
}

/// What a subject may do at a path.
///
/// The rights are grouped as the model's (`Rights`) are: read (a file, or a
/// directory's entries), write (a file, or make and remove an entry), make
/// a symlink or a FIFO or move an entry in, and execute. It's a type of its
/// own, not `Rights`, so a mistake in how `Rights` groups them is one the
/// list doesn't share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a right asked apart, as the kernel is"
)]
pub struct Listed {
    /// Reads.
    pub read: bool,
    /// Writes.
    pub write: bool,
    /// Makes a symlink or a FIFO, or moves an entry in.
    pub special: bool,
    /// Executes.
    pub execute: bool,
}

impl Listed {
    const NONE: Self = Self {
        read: false,
        write: false,
        special: false,
        execute: false,
    };
    const READ: Self = Self {
        read: true,
        ..Self::NONE
    };
    const READ_EXECUTE: Self = Self {
        execute: true,
        ..Self::READ
    };
    /// Writing whole: every entry, a symlink among them.
    const WRITE: Self = Self {
        write: true,
        special: true,
        ..Self::NONE
    };
    /// Writing plain: no symlink, no FIFO, no entry moved in.
    const WRITE_PLAIN: Self = Self {
        write: true,
        ..Self::NONE
    };

    /// Every right `self` or `other` gives.
    const fn and(self, other: Self) -> Self {
        Self {
            read: self.read || other.read,
            write: self.write || other.write,
            special: self.special || other.special,
            execute: self.execute || other.execute,
        }
    }

    /// The four rights, in [`RIGHTS`]' order.
    pub const fn each(self) -> [bool; 4] {
        [self.read, self.write, self.special, self.execute]
    }
}

/// The rights' names, in [`Listed::each`]'s order.
pub const RIGHTS: [&str; 4] = ["reads", "writes", "makes links in", "executes"];

/// A flag that writes a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WriteFlag {
    /// `--allow-write=`.
    Write,
    /// `--allow-run-write=vitest=`.
    Vitest,
    /// `--allow-run-write=cargo=`.
    Cargo,
}

/// Where a write flag's directory lies, which decides how it's written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lies {
    /// At the root, which writes the root's entries alone.
    Root,
    /// In a tool directory or holding one, written plain.
    ToolDir,
    /// Where a linked `node_modules` leads, or holding it, written plain.
    Link,
    /// Elsewhere, written whole.
    Elsewhere,
}

/// Why a subject may do something at a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    /// A system directory, or `/dev/null`.
    System(&'static str),
    /// The run's private directory, for `--allow-temp` or a run that may
    /// start a program.
    Private,
    /// A project's root, read.
    Project,
    /// The project's `node_modules`, executed where it's a directory and
    /// the run may start a program.
    NodeModules,
    /// The package linked into `node_modules`.
    LinkedPackage,
    /// Where a linked `node_modules` leads.
    LinkedNodeModules,
    /// The pinned `node` a tool runs under.
    Node,
    /// Cargo's file, a proxy of rustup's.
    CargoFile,
    /// Git's home config, for a run whose tools may start a program.
    GitHome,
    /// Cargo's config.
    CargoConfig,
    /// Rustup's toolchains, executed by the run and by cargo.
    Toolchains,
    /// A tool directory, for the run and for the tool that writes it.
    ToolDir(ToolDir),
    /// The root's entries, where the closure writes the root.
    WritesRoot,
    /// A write flag's directory, by where it lies.
    WriteFlag(WriteFlag, Lies),
    /// What `--allow-read=` names.
    Read,
    /// What `--allow-run-in=` names.
    RunIn,
}

/// A reason a subject holds, at a directory.
#[derive(Debug, Clone)]
pub struct Grant {
    /// Why.
    pub reason: Reason,
    /// The directory, as under `/`.
    pub dir: String,
    /// What it gives at `dir` and beneath it.
    pub rights: Listed,
}

/// Whether `path` is `dir` or lies in it.
fn under(path: &str, dir: &str) -> bool {
    Path::new(path).starts_with(dir)
}

/// Whether one of `a` and `b` lies in the other.
fn meets(a: &str, b: &str) -> bool {
    under(a, b) || under(b, a)
}

/// Every reason `subject` holds in `instance`'s box, each written once.
pub fn grants(instance: &Instance, subject: Subject<'_>) -> Vec<Grant> {
    let run = subject == Subject::Run;
    let is = |program: &str| subject == Subject::Program(program);
    let bounded = !instance.unbounded;
    let starts = instance.may_start();
    let cargo = instance.cargo != Cargo::No;
    let linked = bounded && instance.layout == Layout::Linked;
    let mut all = Vec::new();
    let mut grant = |on: bool, reason: Reason, dir: &str, rights: Listed| {
        if on {
            all.push(Grant {
                reason,
                dir: dir.to_owned(),
                rights,
            });
        }
    };
    // the system's
    for (dir, rights) in [
        ("/usr", Listed::READ_EXECUTE),
        ("/lib64", Listed::READ_EXECUTE),
        ("/etc", Listed::READ),
        ("/dev/null", Listed::READ.and(Listed::WRITE)),
    ] {
        grant(true, Reason::System(dir), dir, rights);
    }
    // all of `/proc` where the run may start a program, whose own directory there
    // no rule can name, and otherwise the run's own
    let proc = if starts { "/proc" } else { "/proc/self" };
    grant(true, Reason::System(proc), proc, Listed::READ);
    grant(
        run && (instance.temp || starts),
        Reason::Private,
        PRIVATE,
        Listed::READ_EXECUTE.and(Listed::WRITE),
    );
    // the project, and what its `node_modules` leads to, executed where the
    // run may start a program
    let packages = if starts {
        Listed::READ_EXECUTE
    } else {
        Listed::READ
    };
    grant(bounded, Reason::Project, ROOT, Listed::READ);
    grant(
        bounded && starts && instance.layout == Layout::Directory,
        Reason::NodeModules,
        Place::NodeModules.path(),
        Listed::READ_EXECUTE,
    );
    grant(
        bounded && instance.layout != Layout::Absent,
        Reason::LinkedPackage,
        PACKAGE,
        packages,
    );
    grant(linked, Reason::LinkedNodeModules, LINKED_NM, packages);
    // what programs need
    grant(
        instance.tools != ToolSet::None,
        Reason::Node,
        NODE,
        Listed::READ_EXECUTE,
    );
    grant(cargo, Reason::CargoFile, RUSTUP, Listed::READ_EXECUTE);
    grant(
        instance.tools_start(),
        Reason::GitHome,
        "/h/.gitconfig",
        Listed::READ,
    );
    grant(
        cargo,
        Reason::CargoConfig,
        "/h/.cargo/config.toml",
        Listed::READ,
    );
    grant(
        cargo,
        Reason::Toolchains,
        "/h/.rustup/toolchains",
        if run || is("cargo") {
            Listed::READ_EXECUTE
        } else {
            Listed::READ
        },
    );
    // the tools' directories, those in `node_modules` only where it's a
    // directory: an absent one holds none, and a linked one's lie where it
    // leads
    for (program, tool) in instance.tools.tools() {
        let tool_dirs = tool
            .tool_dirs
            .iter()
            .filter(|dir| !dir.in_node_modules() || instance.layout == Layout::Directory);
        for dir in tool_dirs {
            grant(
                run || is(program),
                Reason::ToolDir(dir),
                &format!("{ROOT}/{}", dir.path()),
                Listed::READ.and(Listed::WRITE_PLAIN),
            );
        }
    }
    // the root's entries: two directories and the file an instance has
    // there, `package.json`, or for an entry in no project, which has none,
    // its `gro.policy.json`, an ordinary file
    let entries = [
        "/h/dev/p/src",
        "/h/dev/p/dist",
        if bounded {
            "/h/dev/p/package.json"
        } else {
            POLICY_FILE
        },
    ];
    for entry in entries {
        grant(
            run && instance.writes_root,
            Reason::WritesRoot,
            entry,
            Listed::WRITE,
        );
    }
    // the write flags: the root's entries where one names the root, which
    // an entry in no project reads beside them; plain where one touches a
    // tool directory or where a linked `node_modules` leads; whole
    // elsewhere; executed for cargo
    let flags = [
        (WriteFlag::Write, run, instance.write, false),
        (
            WriteFlag::Vitest,
            run || is(VITEST),
            instance.run_write_of(VITEST),
            false,
        ),
        (
            WriteFlag::Cargo,
            run || is("cargo"),
            instance.run_write_of("cargo"),
            true,
        ),
    ];
    for (flag, on, place, executes) in flags {
        let Some(dir) = place.map(Place::path) else {
            continue;
        };
        let execute = Listed {
            execute: executes,
            ..Listed::NONE
        };
        if dir == ROOT {
            let reason = Reason::WriteFlag(flag, Lies::Root);
            grant(on && !bounded, reason, ROOT, Listed::READ);
            for entry in entries {
                grant(on, reason, entry, Listed::WRITE.and(execute));
            }
            continue;
        }
        let lies = if ToolDir::ALL
            .iter()
            .any(|tool| meets(dir, &format!("{ROOT}/{}", tool.path())))
        {
            Lies::ToolDir
        } else if linked && meets(dir, LINKED_NM) {
            Lies::Link
        } else {
            Lies::Elsewhere
        };
        let write = if lies == Lies::Elsewhere {
            Listed::WRITE
        } else {
            Listed::WRITE_PLAIN
        };
        grant(
            on,
            Reason::WriteFlag(flag, lies),
            dir,
            Listed::READ.and(write).and(execute),
        );
    }
    // the read flags, for every subject
    for (reason, place, rights) in [
        (Reason::Read, instance.read, Listed::READ),
        (Reason::RunIn, instance.run_in, Listed::READ_EXECUTE),
    ] {
        if let Some(place) = place {
            grant(true, reason, place.path(), rights);
        }
    }
    all
}

/// The rights `grants` give at `path`: the union of each on it or a
/// directory above it.
pub fn at(grants: &[Grant], path: &str) -> Listed {
    grants
        .iter()
        .filter(|grant| under(path, &grant.dir))
        .fold(Listed::NONE, |all, grant| all.and(grant.rights))
}

/// What `subject` may do at `path` in `instance`'s box.
pub fn listed(instance: &Instance, subject: Subject<'_>, path: &str) -> Listed {
    at(&grants(instance, subject), path)
}
