//! The project's policy file, `gro.policy.json`: the grants its packages are
//! accepted to hold, and the project's tasks a command of Gro's runs on gro.
//!
//! An embedder reads and parses it ([`read_policy`]) once, before a run's box
//! and any JS, finds each package ([`accepted_packages`]), and hands them to
//! the run ([`Authority::Confined`](crate::Authority)).
//! `src/docs/authority.md` §The policy file has the format, and §The policy
//! file's rules the rules;
//! this covers how the host holds them. Its parsing is [`parse`]'s; the rules
//! a key is held to ([`task_key_fault`], `name_fault`) are here.
//!
//! Its `packages` widen no run. A package it accepts holds the overlap of
//! what's accepted and what the run grants the project, checked as an import
//! links (`loader/grant.rs`): nothing but that check reads them, and, for a
//! package accepted `fs` or `net`, the instance of the row the run declares for
//! it (`bootstrap.rs`'s `Instances`) and what its handles reach, a view of the
//! project's files (`host/fs/roots.rs`) or a set of hosts
//! (`host/net/client.rs`), each the overlap again.
//!
//! Its `tasks` list the project's tasks `gro task <path>` runs on gro, each
//! by its path ([`task_key_fault`] has the keys it takes) with the builtins
//! it may invoke ([`LISTABLE`]), which only the verb's pre-pass reads: a
//! listed task's run holds the grants of the CLI's row and of those builtins.
//!
//! An entry of `packages` is one directory, the real root of the package
//! installed under its name in the project root's own `node_modules`, found
//! by the search resolution uses. The name alone would be impersonable: any
//! package can carry a directory of that name in a `node_modules` of its own.
//!
//! `gro policy` diffs the file against what the modules gro runs from the
//! project reach ([`inference`]), then lists its packages against the host
//! modules installed packages' files import ([`listing`]), reading it as a
//! run does.
//!
//! Kind: the link check the file feeds is a boundary, native, for obtaining a
//! host module by importing it (adversary: a package built to steal; asset:
//! the grant). What a package obtains another way, a handle or a module's
//! export handed to it, or one interposed on through a patched intrinsic, it
//! doesn't bound. A package's `fs` view is a guardrail until the intrinsics
//! are frozen (asset: the project's files): a patched intrinsic a project
//! handle passes through catches it. So is the set of hosts a package's `net`
//! reaches (asset: what the run can send, and where): the process that connects
//! for the run is sent the run's hosts alone. A listed task's grants are the
//! verb's closure's, a boundary whose bound is the union its entry chose. The
//! file itself, read in a diff, is a review signal. No boxed run of its project
//! writes it: the run's box gives it no rule, a boundary, the kernel's,
//! against every process in the run (a top-level file the run may write,
//! renamed onto its name by a process outside the run, outside the threat
//! model, is written), and one with a second name is refused before
//! anything runs, since a run could write that name; a command left to
//! the Node gro or run in no box (`gro run -A`), an editor, or a shell writes
//! it, and so does another project's boxed run granted a write on a
//! directory holding it, an outer project's write command among them, which
//! Landlock can't carve out. The run's mounts hold its mode, and where the
//! host refuses the run user namespaces it stays writable, which makes the
//! next run refuse a file it can't read.

pub mod inference;
pub mod listing;
pub mod parse;

use std::fmt;
use std::io::Read as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use parse::parse_policy;

use crate::host::net::hosts::HostList;
use crate::prose::{Conjunction, prose_list};
use crate::resolver::{Capability, GRO_PACKAGE, ResolveErrorKind, SourceTree, find_installed_root};
use crate::{ArgsGrant, ExitGrant, StderrGrant, StdinGrant, StdoutGrant};

/// The policy file's name, in a project's root.
pub const POLICY_FILE: &str = "gro.policy.json";

/// The most bytes the policy file may have.
pub const MAX_POLICY_SIZE: u64 = 1024 * 1024;

/// The policy file's key for its packages.
const PACKAGES: &str = "packages";

/// The policy file's key for the project's tasks.
const TASKS: &str = "tasks";

/// A task entry's one key.
const INVOKES: &str = "invokes";

/// The builtins a listed task may invoke, by name: those of the grants table
/// that declare grants and invoke no other builtin, and run on gro.
/// `gro_cli`'s tests hold it to the table.
pub const LISTABLE: &[&str] = &["format", "gen", "lint", "test", "typecheck"];

/// [`LISTABLE`], as a message lists them.
fn listable_text() -> String {
    prose_list(LISTABLE, Conjunction::And)
}

/// The kinds of grant a package can be accepted ([`is_acceptable`]), in
/// [`CAPABILITIES`]'s order, as a message lists them.
fn acceptable_text() -> String {
    let acceptable: Vec<String> = CAPABILITIES
        .into_iter()
        .filter(|capability| is_acceptable(*capability))
        .map(|capability| capability.to_string())
        .collect();
    prose_list(&acceptable, Conjunction::And)
}

/// Whether a package can be accepted a grant of `capability`.
pub const fn is_acceptable(capability: Capability) -> bool {
    match capability {
        Capability::Args
        | Capability::Exit
        | Capability::Stdin
        | Capability::Stdout
        | Capability::Stderr
        | Capability::Fs
        | Capability::Net => true,
        Capability::Env | Capability::Spawn => false,
    }
}

/// Every kind of grant, in the order `gro policy` names them.
pub const CAPABILITIES: [Capability; 9] = [
    Capability::Args,
    Capability::Exit,
    Capability::Stdin,
    Capability::Stdout,
    Capability::Stderr,
    Capability::Env,
    Capability::Fs,
    Capability::Spawn,
    Capability::Net,
];

/// A set of kinds of grant, listed in [`CAPABILITIES`]'s order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities(u16);

impl Capabilities {
    /// The bit of `capability`.
    const fn bit(capability: Capability) -> u16 {
        match capability {
            Capability::Args => 1,
            Capability::Exit => 1 << 1,
            Capability::Stdin => 1 << 2,
            Capability::Stdout => 1 << 3,
            Capability::Stderr => 1 << 4,
            Capability::Env => 1 << 5,
            Capability::Fs => 1 << 6,
            Capability::Spawn => 1 << 7,
            Capability::Net => 1 << 8,
        }
    }

    /// Adds `capability`.
    pub const fn insert(&mut self, capability: Capability) {
        self.0 |= Self::bit(capability);
    }

    /// Whether it holds `capability`.
    pub const fn contains(self, capability: Capability) -> bool {
        self.0 & Self::bit(capability) != 0
    }

    /// Whether it holds none.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Each it holds, in [`CAPABILITIES`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Capability> {
        CAPABILITIES
            .into_iter()
            .filter(move |capability| self.contains(*capability))
    }
}

impl FromIterator<Capability> for Capabilities {
    fn from_iter<I: IntoIterator<Item = Capability>>(capabilities: I) -> Self {
        let mut set = Self::default();
        for capability in capabilities {
            set.insert(capability);
        }
        set
    }
}

/// The grants one package is accepted, each `None` when it isn't.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcceptedGrants {
    /// The args host module's.
    pub args: Option<ArgsGrant>,
    /// The exit host module's.
    pub exit: Option<ExitGrant>,
    /// The stdin host module's.
    pub stdin: Option<StdinGrant>,
    /// The stdout host module's.
    pub stdout: Option<StdoutGrant>,
    /// The stderr host module's.
    pub stderr: Option<StderrGrant>,
    /// The fs host module's.
    pub fs: Option<PackageFsGrant>,
    /// The net host module's.
    pub net: Option<PackageNetGrant>,
}

impl AcceptedGrants {
    /// Whether `capability` is accepted.
    pub const fn accepts(&self, capability: Capability) -> bool {
        match capability {
            Capability::Args => self.args.is_some(),
            Capability::Exit => self.exit.is_some(),
            Capability::Stdin => self.stdin.is_some(),
            Capability::Stdout => self.stdout.is_some(),
            Capability::Stderr => self.stderr.is_some(),
            Capability::Fs => self.fs.is_some(),
            Capability::Net => self.net.is_some(),
            Capability::Env | Capability::Spawn => false,
        }
    }

    /// Whether the package imports `capability`'s host module as an
    /// instance of its own, a namespace whose handles act as the package:
    /// a grant with a scope, accepted.
    pub const fn has_instance(&self, capability: Capability) -> bool {
        matches!(capability, Capability::Fs | Capability::Net) && self.accepts(capability)
    }
}

/// The fs grant a package is accepted: directories it reads and writes, and
/// temporary ones.
///
/// Each directory is the project's, `.` for its root or names joined by `/`
/// beneath it. Every written one is at or beneath a read one, so no rename
/// moves what the package can't read into what it can.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageFsGrant {
    /// The directories read.
    pub read: Vec<String>,
    /// The directories written.
    pub write: Vec<String>,
    /// Whether `fs.temp_dir` makes it temporary directories, where the run
    /// grants them.
    pub temp: bool,
}

/// The net grant a package is accepted: the hosts it reaches, where the run
/// reaches them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageNetGrant {
    /// The hosts accepted, at least one.
    pub hosts: HostList,
}

/// A policy file, parsed: no packages and no tasks for a project with none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Policy {
    /// What each package is accepted, by name, in the file's order.
    packages: Vec<(String, AcceptedGrants)>,
    /// Each task listed, by its path, in the file's order.
    tasks: Vec<(String, PolicyTask)>,
}

impl Policy {
    /// The entry of the task whose path, relative to the project's root, is
    /// `path`, by its text, none when the file doesn't list it.
    pub fn task(&self, path: &str) -> Option<&PolicyTask> {
        self.tasks
            .iter()
            .find_map(|(key, task)| (key == path).then_some(task))
    }

    /// Each task it lists, by its path, in the file's order.
    pub fn tasks(&self) -> impl Iterator<Item = (&str, &PolicyTask)> {
        self.tasks.iter().map(|(key, task)| (key.as_str(), task))
    }
}

/// A task the policy file lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyTask {
    /// The builtins it may invoke, each of [`LISTABLE`], in the file's order.
    pub invokes: Vec<String>,
}

/// A package a run's policy file accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedPackage {
    /// The name its entry has.
    pub name: String,
    /// Where it's installed.
    pub installed: Installed,
    /// What it's accepted.
    pub accepted: AcceptedGrants,
}

/// Where the package an entry names is, as the run started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// In the project root's own `node_modules`, with this real root.
    At(PathBuf),
    /// Not there.
    Nowhere,
    /// It couldn't be looked for, held until a package of that name imports
    /// what needs it: an entry no import meets fails nothing.
    Unread(Box<ResolveErrorKind>),
}

impl AcceptedPackage {
    /// Whether it's the package at the real root `root`.
    pub fn is_at(&self, root: &Path) -> bool {
        matches!(&self.installed, Installed::At(at) if at == root)
    }
}

/// Why a project's policy file is refused, before anything runs.
#[derive(Debug, thiserror::Error)]
#[error("{}: {fault}", .path.display())]
pub struct PolicyError {
    /// The file's path.
    pub path: PathBuf,
    /// What's wrong with it.
    #[source]
    pub fault: PolicyFault,
}

/// What's wrong with a policy file.
#[derive(Debug, thiserror::Error)]
pub enum PolicyFault {
    /// It's a symlink.
    #[error("it's a symlink, and gro follows none to a policy")]
    Symlink,
    /// It's a directory, a FIFO, a socket, or a device.
    #[error("it isn't a regular file")]
    NotAFile,
    /// It has more than one link: the run's box leaves the file out of what
    /// it writes by its identity, but its other names lie in directories a
    /// run may write.
    #[error(
        "it has another name (a hard link), and a run that can write that name could change the \
         policy"
    )]
    Linked,
    /// Its link count reads 0, as for a file unlinked between its open and
    /// its `fstat`, or one on a filesystem that counts no links, so whether
    /// another name holds it is unknown.
    #[error("its link count reads 0, so gro can't tell whether it has another name")]
    ZeroLinks,
    /// It's over [`MAX_POLICY_SIZE`].
    #[error("it's larger than {} MiB, the most a policy may be", MAX_POLICY_SIZE / (1024 * 1024))]
    TooLarge,
    /// Its directory is world-writable.
    #[error("its directory is world-writable, so any user could have put it there")]
    WorldWritableDir,
    /// It couldn't be read.
    #[error("it can't be read: {0}")]
    Unreadable(std::io::Error),
    /// It isn't JSON.
    #[error("it isn't valid JSON: {0}")]
    Json(serde_json::Error),
    /// The value at the JSON path isn't what's needed there.
    #[error("{0}")]
    Shape(String),
}

/// Reads the policy file of the project whose root is `root`, a real path:
/// `None` where there's none, which accepts no package and lists no task,
/// as `Policy::default()` does.
///
/// It's opened without blocking and without following a symlink at its name,
/// and read only where that finds a regular file with one link, of at most
/// [`MAX_POLICY_SIZE`], in a directory that isn't world-writable. A process
/// outside the run that replaces it decides it, as it decides `package.json`,
/// and so does code an earlier run on the Node gro or in no box ran, or
/// another project's boxed run granted a write on a directory holding it: no
/// boxed run of its project writes it, since that run's box gives it no rule
/// (`confine::plan`).
///
/// # Errors
///
/// Returns why a file that's there isn't one ([`PolicyFault`]).
pub fn read_policy(root: &Path) -> Result<Option<Policy>, PolicyError> {
    let path = root.join(POLICY_FILE);
    let read = match read_file(&path, root) {
        Ok(None) => return Ok(None),
        Ok(Some(bytes)) => parse_policy(&bytes),
        Err(fault) => Err(fault),
    };
    read.map(Some).map_err(|fault| PolicyError { path, fault })
}

/// The bytes of the policy file at `path`, in the directory `dir`, `None`
/// where there's no file.
fn read_file(path: &Path, dir: &Path) -> Result<Option<Vec<u8>>, PolicyFault> {
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            return Err(PolicyFault::Symlink);
        }
        // a socket, or a device with no driver
        Err(error) if error.raw_os_error() == Some(libc::ENXIO) => {
            return Err(PolicyFault::NotAFile);
        }
        Err(error) => return Err(PolicyFault::Unreadable(error)),
    };
    let metadata = file.metadata().map_err(PolicyFault::Unreadable)?;
    if !metadata.is_file() {
        return Err(PolicyFault::NotAFile);
    }
    check_links(metadata.nlink())?;
    let holder = std::fs::metadata(dir).map_err(PolicyFault::Unreadable)?;
    if holder.permissions().mode() & 0o002 != 0 {
        return Err(PolicyFault::WorldWritableDir);
    }
    let mut bytes = Vec::new();
    file.take(MAX_POLICY_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(PolicyFault::Unreadable)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_POLICY_SIZE {
        return Err(PolicyFault::TooLarge);
    }
    Ok(Some(bytes))
}

/// Whether a policy file whose link count reads `links` may be read: with
/// one link, its name in the root alone, which the run's box leaves out.
const fn check_links(links: u64) -> Result<(), PolicyFault> {
    match links {
        1 => Ok(()),
        0 => Err(PolicyFault::ZeroLinks),
        _ => Err(PolicyFault::Linked),
    }
}

/// The packages `policy` accepts, each found in the `node_modules` of the
/// project whose root is `root`, a real path, as resolution finds a package
/// imported there.
///
/// # Errors
///
/// Returns why an entry is refused: its package is the project itself or
/// holds it, so the entry would grant the project's own modules, or two
/// entries name one package.
pub fn accepted_packages(
    tree: &impl SourceTree,
    root: &Path,
    policy: &Policy,
) -> Result<Vec<AcceptedPackage>, PolicyError> {
    let refused = |text: String| PolicyError {
        path: root.join(POLICY_FILE),
        fault: PolicyFault::Shape(text),
    };
    let mut packages: Vec<AcceptedPackage> = Vec::new();
    for (name, accepted) in policy.packages.iter().cloned() {
        let installed = match find_installed_root(tree, root, &name) {
            Ok(Some(at)) => Installed::At(at),
            Ok(None) => Installed::Nowhere,
            Err(kind) => Installed::Unread(Box::new(kind)),
        };
        if let Installed::At(at) = &installed {
            if at == root {
                return Err(refused(format!(
                    "{} is the project itself, whose own modules a run grants",
                    package_path(&name)
                )));
            }
            if root.starts_with(at) {
                return Err(refused(format!(
                    "{} is linked to {}, which holds the project",
                    package_path(&name),
                    at.display()
                )));
            }
            if let Some(other) = packages.iter().find(|package| package.is_at(at)) {
                return Err(refused(format!(
                    "{} and {} are one package, at {}: keep one",
                    package_path(&other.name),
                    package_path(&name),
                    at.display()
                )));
            }
        }
        packages.push(AcceptedPackage {
            name,
            installed,
            accepted,
        });
    }
    Ok(packages)
}

/// What [`Unnameable::Unread`] says, before why: the link check's message
/// follows it with the resolver's, `gro policy`'s note with a short reason.
pub const UNREAD_NAME: &str = "an entry names a package by its name in the project root's own \
                               node_modules, and the one there by that name couldn't be found";

/// Why no entry of a project's policy file can name a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unnameable {
    /// It's an installed copy of Gro's own package.
    Gro,
    /// Its name is none a key takes.
    Name,
    /// Its directory holds the project.
    HoldsProject,
    /// The project root's `node_modules` holds nothing under its name, or
    /// another package: it's installed elsewhere, or there under another name
    /// than it was first imported by.
    NotAtName,
    /// What the project root's `node_modules` holds under its name couldn't
    /// be looked for.
    Unread(Box<ResolveErrorKind>),
}

impl fmt::Display for Unnameable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gro => f.write_str("no entry can name the package, because it's Gro itself"),
            Self::Name => write!(f, "no entry can name the package, because {KEY_IS}"),
            Self::HoldsProject => f.write_str(
                "no entry can name the package, because its directory holds the project",
            ),
            Self::NotAtName => f.write_str(
                "an entry names a package by its name in the project root's own node_modules, \
                 and this one isn't there by that name",
            ),
            Self::Unread(kind) => write!(f, "{UNREAD_NAME}: {kind}"),
        }
    }
}

/// Checks that an entry of the policy file of the project at `project`, a real
/// path, can name the package at the real root `root` as `name`.
///
/// It can when that's the one installed under the name in the project root's
/// `node_modules`, and the name and the directory are ones an entry takes.
///
/// # Errors
///
/// Returns why it can't.
pub fn check_nameable(
    tree: &impl SourceTree,
    project: &Path,
    name: &str,
    root: &Path,
) -> Result<(), Unnameable> {
    match name_fault(name) {
        Some(NameFault::Gro) => return Err(Unnameable::Gro),
        Some(NameFault::Name) => return Err(Unnameable::Name),
        None => {}
    }
    if project.starts_with(root) {
        return Err(Unnameable::HoldsProject);
    }
    match find_installed_root(tree, project, name) {
        Ok(Some(at)) if at == root => Ok(()),
        Ok(_) => Err(Unnameable::NotAtName),
        Err(kind) => Err(Unnameable::Unread(Box::new(kind))),
    }
}

/// The JSON path of the entry for the package `name`, as a message names it,
/// the name quoted as JSON quotes it.
pub fn package_path(name: &str) -> String {
    format!("{PACKAGES}[{}]", serde_json::Value::from(name))
}

/// What's wrong with a task's path as a key of the policy file's `tasks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKeyFault {
    /// A name of it is `node_modules`: it's a package's task, which runs on
    /// the Node gro.
    Package,
    /// It's no key the file takes: not names joined by `/` ending in a task
    /// suffix, or one a shell or a glob would read otherwise.
    Path,
}

/// What's wrong with `key` as a key of the policy file's `tasks`, none when
/// it's a task's path one takes.
///
/// A key is names joined by `/`, relative to the project's root, ending in
/// `.task.ts` or `.task.js`, as a directory an entry's `fs` takes
/// (`directory_fault`) but `.`, and with no name `node_modules`, so it
/// names one file of the project's own by its text.
pub fn task_key_fault(key: &str) -> Option<TaskKeyFault> {
    if key == "."
        || directory_fault(key)
        || !(key.ends_with(".task.ts") || key.ends_with(".task.js"))
    {
        return Some(TaskKeyFault::Path);
    }
    key.split('/')
        .any(|name| name == "node_modules")
        .then_some(TaskKeyFault::Package)
}

/// The JSON path of the entry for the task `key`, as a message names it, the
/// key quoted as JSON quotes it.
pub fn task_entry_path(key: &str) -> String {
    format!("{TASKS}[{}]", serde_json::Value::from(key))
}

/// Whether `dir` is no directory an entry's `fs` takes: `.`, or names joined
/// by `/`, none empty, `.`, or `..`, none holding a control character, `\`,
/// or a glob character (`*`, `?`, `[`, `{`), and none starting with `~`, so
/// it names one directory beneath the project's root by its text, whatever a
/// shell or a glob would make of it, and no name holds a NUL byte, which no
/// path can, or a character a terminal acts on. A control character is
/// Unicode's: C0 and DEL, and C1 too, which no directory a project names
/// holds and some terminals act on. Spaces are taken.
fn directory_fault(dir: &str) -> bool {
    if dir == "." {
        return false;
    }
    dir.split('/').any(|name| {
        matches!(name, "" | "." | "..")
            || name.starts_with('~')
            || name.contains(['\\', '*', '?', '[', '{'])
            || name.contains(char::is_control)
    })
}

/// What a key of an entry is, as a message says it.
const KEY_IS: &str = "a key is a package's whole name in npm's ASCII form, of letters, digits, \
                      '.', '_', '~', and '-', each part starting with a letter or a digit, \
                      scoped or not";

/// What's wrong with a name as an entry's.
enum NameFault {
    /// It's Gro's own package, whose library holds no grant.
    Gro,
    /// It's no name in npm's ASCII form ([`is_npm_name`]).
    Name,
}

impl NameFault {
    /// What a refused key's message says of it.
    fn text(&self) -> String {
        match self {
            Self::Gro => {
                "is Gro itself, whose library holds no grant, whatever a policy accepts".to_owned()
            }
            Self::Name => format!("names no package: {KEY_IS}"),
        }
    }
}

/// What's wrong with `name` as an entry's, or none.
///
/// An entry names one whole package by an [`is_npm_name`], never Gro's own.
fn name_fault(name: &str) -> Option<NameFault> {
    if name == GRO_PACKAGE {
        return Some(NameFault::Gro);
    }
    (!is_npm_name(name)).then_some(NameFault::Name)
}

/// Whether `name` is a package's whole name in npm's ASCII form: letters of
/// either case, digits, `.`, `_`, `~`, and `-`, starting with a letter or a
/// digit, after a scope of the same and `/` or none.
///
/// It's the one set of names a policy key takes and a hint prints, so what a
/// reader sees is what it names: no subpath, no character a shell, a glob,
/// or a wider form of key would read otherwise, and nothing that reads as
/// another name by a non-ASCII character (a bidi control, a homoglyph, a
/// blank filler); ASCII lookalikes like `I` and `l` are the reader's.
/// Resolution takes each such name and more
/// ([`is_package_name`](crate::resolver::is_package_name)); npm's other
/// legacy characters (`!`, `'`, `(`, `)`, `*`) are left out, each part
/// starts with a letter or a digit so none reads as a flag or a hidden
/// name, and uppercase, which older packages still carry, is taken.
pub fn is_npm_name(name: &str) -> bool {
    let part = |part: &str| {
        part.bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
    };
    name.strip_prefix('@').map_or_else(
        || part(name),
        |scoped| {
            scoped
                .split_once('/')
                .is_some_and(|(scope, name)| part(scope) && part(name))
        },
    )
}

#[cfg(test)]
mod tests;
