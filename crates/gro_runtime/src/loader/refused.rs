//! What a run refused by one of gro's rules, which fails the run whether
//! or not the program caught it: an `import()` the loader refused
//! ([`FailureReason::guards_a_boundary`](super::graph::FailureReason::guards_a_boundary)),
//! and a host function's call refused for a grant its handle doesn't hold (an
//! environment variable outside an env handle's names, an `fs` path outside
//! every root the call may use, an `fs` op its handle's scope lacks, a
//! program, or a variable to pass one, outside a spawn handle's grant, or a host
//! outside a net handle's). One
//! record holds both, so both are listed, cut, and counted alike. A refused
//! call that a grant of the run would have allowed also records that grant
//! ([`NeededGrant`]), as data, never parsed from a message, so a report can
//! say what to grant. What a program can make it keep outside V8's heap is
//! bounded: a few messages, each cut at a fixed length, a few grants, and a
//! count.

use std::borrow::Cow;

use super::grant::{GrantRefusal, PackageRefusal};
use crate::host::error_class::{ENV_ERROR, FS_ERROR, NET_ERROR, SPAWN_ERROR};
use crate::host::net::addresses::AddressRefusal;
use crate::resolver::Capability;

/// The most refusals listed.
///
/// A program meets one by importing what a rule refuses, a handful of times
/// when a library tries each host module it could use, and its reader fixes
/// the first and runs again; past these it's a loop, which the count stands
/// for.
pub const MAX_LISTED_REFUSALS: usize = 8;

/// The bytes of a refusal's message a listing keeps.
///
/// A message names the specifier, the importer, and the reason with its
/// fix, in a few hundred bytes unless the program made the specifier long,
/// as a `data:` URL is, and then its head says what it is.
pub const MAX_LISTED_MESSAGE: usize = 2048;

/// What refused something by one of gro's rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedBy {
    /// The loader refused an `import()`, which rejected with a `TypeError`.
    Import,
    /// `env` refused a call for a variable outside the names of the handle
    /// it was called on, throwing `EnvError` `not_granted`. The grant that
    /// would have allowed it, when one would, is the variable, which the
    /// message names, so the listing keeps no need.
    Env,
    /// `fs` refused a call for a path outside every root the call may use,
    /// or an op its handle's scope lacks, throwing `FsError` `not_granted`,
    /// with the kind of fs grant that would have allowed it, `None` when
    /// none would.
    Fs(Option<FsNeed>),
    /// `spawn` refused a call for a program outside the set of the handle
    /// it was called on, variables its program's grant doesn't forward,
    /// or what no grant of the run allows, throwing `SpawnError`
    /// `not_granted` naming the program. The grant that would have allowed
    /// it, when one would, is kept apart ([`NeededGrant`]).
    Spawn,
    /// `net` refused a call for a host its handle doesn't hold, or a URL that's
    /// neither http nor https, throwing `NetError` `not_granted` naming it, with
    /// the address where that is what's refused.
    Net(Option<AddressRefusal>),
}

impl RefusedBy {
    /// The name of the class of the error JS saw the refusal as.
    pub const fn error(self) -> &'static str {
        match self {
            Self::Import => "TypeError",
            Self::Env => ENV_ERROR.name,
            Self::Fs(_) => FS_ERROR.name,
            Self::Spawn => SPAWN_ERROR.name,
            Self::Net(_) => NET_ERROR.name,
        }
    }
}

/// The kind of the error a host module's call throws when it's refused for
/// a grant the handle it was called on doesn't hold: its message is
/// `not_granted: target`, as the family's class makes it.
pub const NOT_GRANTED: &str = "not_granted";

/// The kind of the error an `fs` call throws for a path that leaves the
/// handle it was called on, by its text or through a symlink.
const OUTSIDE_ROOT: &str = "outside_root";

/// A host module's call refused for a grant the handle it was called on
/// doesn't hold, as [`Refusals::record_not_granted`] takes it, with what
/// would have allowed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotGranted {
    /// `env` refused the variable the target names; `needed` when
    /// granting it would have let the call through, as for a refusal by
    /// the run's root handle.
    Env {
        /// Whether a grant of the variable would have allowed the call.
        needed: bool,
    },
    /// `fs` refused the path the target names, with the kind of fs grant
    /// that would have allowed it, `None` when none would, through a handle
    /// or a namespace of `holder`'s.
    Fs {
        /// The kind of grant that would have allowed it.
        need: Option<FsNeed>,
        /// Whose handle or namespace it was.
        holder: FsHolder,
    },
    /// `spawn` refused a call about the program the target names, with
    /// what would have allowed it, `None` when nothing the run can be
    /// granted would.
    Spawn(Option<SpawnNeed>),
    /// `net` refused what the target names, for its address where that's given.
    Net {
        /// The address the program named, by itself or as `localhost`.
        address: Option<AddressRefusal>,
        /// Whose handle it was, and what would have allowed it, if a grant would.
        needs: NetNeeds,
        /// Whether it was the machine's loopback, asked for in a run whose
        /// programs listen on its own.
        apart: bool,
    },
}

/// Whose handle a refused `net` call was made on, and what it needed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetNeeds {
    /// The package's whose handle it was, `None` for the project's.
    pub package: Option<PackageNetNeed>,
    /// What the run's own grant would need.
    pub run: Option<NetNeed>,
}

/// The package whose `net` was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageNetNeed {
    /// Its name in the policy file.
    pub name: String,
    /// What its entry in the file would need.
    pub entry: Option<NetNeed>,
}

impl NetNeeds {
    /// Whether nothing would have allowed it.
    pub fn is_empty(&self) -> bool {
        self.run.is_none()
            && self
                .package
                .as_ref()
                .is_none_or(|package| package.entry.is_none())
    }

    /// The grants it needed, a package's entry's before the run's.
    fn into_grants(self) -> impl Iterator<Item = NeededGrant> {
        let entry = self.package.and_then(|PackageNetNeed { name, entry }| {
            entry.map(|need| NeededGrant::PackageNet { name, need })
        });
        entry.into_iter().chain(self.run.map(NeededGrant::Net))
    }
}

/// What a refused `net` call needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetNeed {
    /// The host, which the root handle lacks.
    Host,
    /// Every host, `*`, which the root handle was asked to narrow to and lacks.
    Every,
    /// An address, or `localhost`, named: only `*` holds it.
    Named,
    /// Nothing: a granted name came to an address no grant of a name reaches.
    Address,
    /// The host a redirect led to, which the run isn't granted, or the package
    /// accepted.
    Redirect,
    /// A child's own `net`, not a grant: the program asked for the machine's
    /// loopback, where the programs it started listen on the run's.
    Child,
}

/// Whose handle or namespace a refused `fs` call was made through: the
/// project's, whose grants are the run's, or a package's, whose are what
/// the policy file accepts it where the run grants it too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsHolder {
    /// The project's.
    Project,
    /// The package's of this name in the policy file.
    Package {
        /// Its name.
        name: String,
        /// What its entry in the file would need, where the entry lacks
        /// what was refused, or a handle it already holds would do it.
        entry: Option<FsNeed>,
        /// What the run's own grants would need, where they lack what was
        /// refused, so a report names each half of the overlap that's
        /// missing.
        run: Option<FsNeed>,
    },
}

/// What would have let a refused `spawn` call through: a grant of the
/// run's, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpawnNeed {
    /// The program, by the name it was asked for ([`NeededGrant::Run`]).
    Program(String),
    /// The variables to forward to a granted program, each by its name or
    /// the glob a program's `pass_env` gave ([`NeededGrant::RunEnv`]): every
    /// pattern of one call's `pass_env` the program's grant doesn't hold, in
    /// that order, each once, so one refusal names them all.
    Forward(Vec<String>),
    /// An exec root holding the directory a program was asked for beneath
    /// ([`NeededGrant::RunIn`]), by kind alone, as an fs grant's directory.
    ExecRoot,
}

impl SpawnNeed {
    /// The grants it needs: the program's, each variable's, or the exec
    /// root's.
    fn into_grants(self) -> Vec<NeededGrant> {
        match self {
            Self::Program(name) => vec![NeededGrant::Run(name)],
            Self::Forward(names) => names.into_iter().map(NeededGrant::RunEnv).collect(),
            Self::ExecRoot => vec![NeededGrant::RunIn],
        }
    }
}

/// What would have allowed a refused call, so a report can say what to
/// grant.
///
/// An environment variable, by the name an embedder's flag lists; a kind
/// of fs grant, by kind alone, since a path a program chose, shown back,
/// can name another directory than the one the refusal needed; a handle
/// on a directory the run already grants; or a symlink kept within its
/// root, or its target opened by its own path.
///
/// Recorded only where the refusal is the run's own grant's, so granting
/// it lets the call through: a call refused by `env`'s root handle, which
/// holds what `--allow-env=` granted the project; a program refused by
/// `spawn`'s, which holds the programs `--allow-run=` granted; a variable
/// to pass that a granted program's grant doesn't forward, which
/// `--allow-run-env=` widens whichever root the call was made on; a
/// directory no exec root of the scope the root names holds, which
/// `--allow-run-in=` grants; an fs
/// reach no root holds; one that left every root holding it through a
/// symlink, which the link or the path the program opens lets through,
/// where a grant of the target's directory needn't; and an op a handle's
/// scope lacks, a grant of the kind it lacks, unless a root the op's
/// target is in already grants it, since a handle's scope never widens;
/// a builtin module the project's own module imported, or one the policy
/// file accepts for a package that did, that the run's grants lack the row
/// of, which an embedder's flag grants; and a grant the policy file could
/// accept for the package that imported a builtin, and doesn't. Never a name
/// refused by a handle the program narrowed, which no grant widens, and
/// never a builtin refused to Gro's library, or to a package that neither
/// the run's grants nor the file's entries would let through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NeededGrant {
    /// A builtin module's row, by the capability it needs: the run's
    /// grants lack it, and a module whose import nothing else refuses
    /// imported the builtin.
    Module(Capability),
    /// A grant the policy file could accept for a package and doesn't, whose
    /// module imported the builtin that needs it.
    Package {
        /// The package's name.
        name: String,
        /// The capability.
        capability: Capability,
    },
    /// An fs grant of a package's, by its kind: what the policy file would
    /// accept it, or, for [`FsNeed::OpenDir`], a handle `fs.open_dir` makes
    /// on what it's accepted already.
    PackageFs {
        /// The package's name.
        name: String,
        /// The kind.
        need: FsNeed,
    },
    /// What a package's `net` call needed of its entry in the policy file, by kind
    /// alone, as the run's is, never [`NetNeed::Child`].
    PackageNet {
        /// The package's name.
        name: String,
        /// The kind.
        need: NetNeed,
    },
    /// An environment variable to read, by its name.
    Env(String),
    /// An fs grant, by its kind.
    Fs(FsNeed),
    /// What a `net` call needed, by kind alone, since the program or a server
    /// chose the host.
    Net(NetNeed),
    /// A program to run, by the name it was asked for.
    Run(String),
    /// A variable to forward to a granted program, by its name, or the
    /// glob a program's `pass_env` gave.
    RunEnv(String),
    /// An exec root holding the directory a program was asked for
    /// beneath, by kind alone, as an fs grant's directory is.
    RunIn,
    /// A directory to read modules from, past the import graph read before
    /// the run started for an entry in no project, whose own directory the
    /// embedder names in its hint, never a path the program chose.
    EntryDirImport,
}

impl NeededGrant {
    /// The kind of name it is, when it's one.
    const fn name_kind(&self) -> Option<NameKind> {
        match self {
            Self::Env(_) => Some(NameKind::Env),
            Self::Run(_) => Some(NameKind::Run),
            Self::RunEnv(_) => Some(NameKind::RunEnv),
            Self::Package { .. } | Self::PackageFs { .. } | Self::PackageNet { .. } => {
                Some(NameKind::Package)
            }
            Self::Module(_) | Self::Fs(_) | Self::Net(_) | Self::RunIn | Self::EntryDirImport => {
                None
            }
        }
    }
}

/// A kind of grant needed by name, each bounded on its own in a record
/// ([`Refusals::needed`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    /// An environment variable to read ([`NeededGrant::Env`]).
    Env,
    /// A program to run ([`NeededGrant::Run`]).
    Run,
    /// A variable to forward to a program ([`NeededGrant::RunEnv`]).
    RunEnv,
    /// A package to accept a grant for ([`NeededGrant::Package`],
    /// [`NeededGrant::PackageFs`], [`NeededGrant::PackageNet`]).
    Package,
}

/// The kind of fs grant a refused call needed, which a listed fs refusal
/// names, so a hint of a kind pairs with the listed refusals of that kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsNeed {
    /// A directory to read.
    Read,
    /// A symlink kept within its root, or its target opened by its own
    /// path: a reach left every root holding it by its text through a
    /// symlink whose target leaves the root by its text, an absolute one or
    /// one climbing above the root by `..`, which a grant of the target's
    /// directory needn't let through, since a root holds a path by its
    /// text.
    LinkTarget,
    /// A directory to write, through a handle `fs.open_dir` makes on it
    /// once it's granted: a handle made from another root never gains the
    /// scope.
    Write,
    /// A directory a root already reads or writes as the refused op
    /// needed: a handle `fs.open_dir` makes on it does the op, where the
    /// handle that refused it, made from another root's, never gains the
    /// scope.
    OpenDir,
    /// A fresh temporary directory, which `fs.temp_dir` makes under the
    /// OS's temporary directory once it's granted.
    Temp,
    /// A read in the project's root where it's the entry's own directory,
    /// with no project's `package.json` at or above it, which a run reads
    /// only by a flag naming it: the embedder, which resolved that root,
    /// names it in its hint, never a path the program chose.
    EntryDirRead,
    /// A write there, as [`FsNeed::EntryDirRead`] is for a read.
    EntryDirWrite,
    /// A write of a new entry at the top level of the project's root, a
    /// name the root's directory doesn't hold: the run's kernel box writes
    /// only the top-level entries the project had as the run started, so
    /// a grant of the root wouldn't let it through. Internal to the
    /// report: the error the program sees is `not_granted`, as for
    /// [`FsNeed::Write`].
    TopLevelEntry,
    /// A write of a top-level name beginning with `.` itself, a file, a
    /// link, or a directory made at that name, nothing there or anything
    /// but a directory: the box writes no top-level dot-entry but a
    /// directory a flag names, so neither a grant nor making the entry
    /// first would let it through. Internal to the report, as
    /// [`FsNeed::TopLevelEntry`] is.
    TopLevelDotEntry,
}

/// One refusal, as a run's record lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// What refused it, with the kind of fs grant an `fs` refusal needed.
    pub by: RefusedBy,
    /// The message of the error JS saw, cut past [`MAX_LISTED_MESSAGE`]
    /// bytes and marked there with its whole length: `cannot resolve
    /// 'data:… (4096 bytes)`. A refused op's names its target and never a
    /// value: `not_granted: HOME`.
    pub message: String,
    /// The package by its name in the policy file whose `fs` handle or
    /// namespace, or `net` handle, was refused, none for the project's and every
    /// other kind.
    pub package: Option<String>,
}

/// What one of gro's rules refused during a run: the `import()`s, a
/// refused import in a module an `import()` loaded among them, and the host
/// ops' calls refused for a grant.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Refusals {
    /// The first [`MAX_LISTED_REFUSALS`] distinct refusals, in the order
    /// each first happened. Two refusals are one when what refused them is
    /// the same, an `fs` refusal's need included, and their messages, cut,
    /// are the same text, as a retry's are.
    pub listed: Vec<Refusal>,
    /// How many more refusals there were than `listed` lists: each that
    /// isn't listed, a retry of one included.
    pub unlisted: u64,
    /// The grants that would have allowed the refused calls that one
    /// would have, distinct, in the order each was first needed: every fs
    /// kind, and, of each kind of name ([`NameKind`]), the first
    /// [`MAX_LISTED_REFUSALS`], each at most [`MAX_LISTED_MESSAGE`] bytes
    /// long. Kept apart from `listed`, so the refusal that is the run's
    /// uncaught error, which isn't listed, still has its grant here.
    pub needed: Vec<NeededGrant>,
    /// Each kind of name a refused call needed one of that `needed`
    /// doesn't name, past its bound or longer than a name it keeps, once.
    pub more_names: Vec<NameKind>,
    /// The messages, cut, of the first [`MAX_LISTED_REFUSALS`] distinct
    /// `fs` errors `outside_root` about a path a root of the run already
    /// grants the call, which a handle `fs.open_dir` makes there does. Not
    /// refusals: such an error fails nothing caught, so it's only told
    /// when it's the run's uncaught error.
    pub outside_granted: Vec<String>,
    /// The messages, cut, of the first [`MAX_LISTED_REFUSALS`] distinct `net`
    /// refusals another machine's answer brought, a redirect or a name's
    /// address, with whose handle each was of and what it needed. They fail
    /// nothing caught, so one is only told when it's the run's uncaught error.
    pub net_answers: Vec<(String, NetNeeds)>,
}

impl Refusals {
    /// Whether nothing was refused.
    pub const fn is_empty(&self) -> bool {
        self.listed.is_empty() && self.unlisted == 0
    }

    /// The listed refusals' messages, in order.
    #[cfg(test)]
    pub fn messages(&self) -> Vec<&str> {
        self.listed
            .iter()
            .map(|refusal| refusal.message.as_str())
            .collect()
    }

    /// Records an `import()` the loader refused, its `TypeError` carrying
    /// `message` ([`Self::list`]).
    pub(crate) fn record_import(&mut self, message: &str) {
        self.list(RefusedBy::Import, message, None);
    }

    /// Records what would have let through an import of a builtin needing
    /// `capability` refused for `refusal`, static or an `import()`, if a grant
    /// of the run's, an acceptance in the policy file, or both would have; a
    /// static import isn't listed, since it's the run's failure.
    pub(crate) fn need_grant(&mut self, capability: Capability, refusal: &GrantRefusal) {
        match refusal {
            GrantRefusal::Run
            | GrantRefusal::Package {
                missing: PackageRefusal::Run,
                ..
            } => self.need(NeededGrant::Module(capability)),
            GrantRefusal::Package {
                name,
                missing: PackageRefusal::Unaccepted { run },
            } => {
                self.need(NeededGrant::Package {
                    name: name.clone(),
                    capability,
                });
                if !run {
                    self.need(NeededGrant::Module(capability));
                }
            }
            GrantRefusal::Eval
            | GrantRefusal::Library
            | GrantRefusal::Package {
                missing:
                    PackageRefusal::Unacceptable
                    | PackageRefusal::Unnameable { .. }
                    | PackageRefusal::OtherCopy { .. }
                    | PackageRefusal::Unread(_)
                    | PackageRefusal::Late
                    | PackageRefusal::NoInstance,
                ..
            } => {}
        }
    }

    /// Records that the loader refused a module or a `package.json` an
    /// entry in no project's run didn't read before it started, which a
    /// directory `--allow-read=` names would let through, whether the import
    /// was static or an `import()`.
    pub(crate) fn need_entry_dir_import(&mut self) {
        self.need(NeededGrant::EntryDirImport);
    }

    /// Records an `fs` call's `outside_root` about `target`, a path a
    /// root of the run already grants the call, its error's message
    /// `outside_root: target`, while there's room.
    pub(crate) fn record_outside_granted(&mut self, target: &str) {
        let message = cut(&format!("{OUTSIDE_ROOT}: {target}")).into_owned();
        if self.outside_granted.len() < MAX_LISTED_REFUSALS
            && !self.outside_granted.contains(&message)
        {
            self.outside_granted.push(message);
        }
    }

    /// Records a `net` call's `not_granted` about `target` that another
    /// machine's answer brought, with what it needed, if a grant would have allowed
    /// it, while there's room.
    pub(crate) fn record_net_answer(&mut self, target: &str, needs: NetNeeds) {
        if needs.is_empty() {
            return;
        }
        let answer = (cut(&format!("{NOT_GRANTED}: {target}")).into_owned(), needs);
        if self.net_answers.len() < MAX_LISTED_REFUSALS && !self.net_answers.contains(&answer) {
            self.net_answers.push(answer);
        }
    }

    /// Keeps the grant the run's uncaught error needed when the error isn't
    /// a refusal that fails the run: an `FsError` `outside_root` about a path a
    /// root already grants the call ([`Self::record_outside_granted`]), a handle
    /// opened there with `fs.open_dir` ([`FsNeed::OpenDir`]), or a `NetError` a
    /// server's answer brought ([`Self::record_net_answer`]), the error being of
    /// the class named `error` and carrying `message`.
    pub(crate) fn need_for_uncaught(&mut self, error: &str, message: &str) {
        if error == FS_ERROR.name
            && self
                .outside_granted
                .iter()
                .any(|kept| *kept == cut(message))
        {
            self.need(NeededGrant::Fs(FsNeed::OpenDir));
        }
        if error == NET_ERROR.name {
            // the error doesn't say whose handle it was, so each holder refused it is told
            let answers = std::mem::take(&mut self.net_answers);
            for (_, needs) in answers.iter().filter(|(kept, _)| *kept == cut(message)) {
                for grant in needs.clone().into_grants() {
                    self.need(grant);
                }
            }
            self.net_answers = answers;
        }
    }

    /// Records a host module's call refused about `target`, its error's
    /// message `not_granted: target`, the text the family's class gives the
    /// error it throws, which [`Self::unlist`] finds the run's uncaught
    /// error by; and the grant that would have allowed it, if one would
    /// have, kept unless it's kept already, while there's room.
    pub(crate) fn record_not_granted(&mut self, refused: NotGranted, target: &str) {
        let by = match refused {
            NotGranted::Spawn(needed) => {
                for grant in needed.into_iter().flat_map(SpawnNeed::into_grants) {
                    self.need(grant);
                }
                RefusedBy::Spawn
            }
            NotGranted::Env { needed } => {
                if needed {
                    self.need(NeededGrant::Env(target.to_owned()));
                }
                RefusedBy::Env
            }
            NotGranted::Net {
                address,
                needs,
                apart,
            } => {
                if apart {
                    self.need(NeededGrant::Net(NetNeed::Child));
                }
                let package = needs.package.as_ref().map(|package| package.name.clone());
                for grant in needs.into_grants() {
                    self.need(grant);
                }
                let message = format!("{NOT_GRANTED}: {target}");
                self.list(RefusedBy::Net(address), &message, package);
                return;
            }
            NotGranted::Fs {
                need,
                holder: FsHolder::Project,
            } => {
                if let Some(need) = need {
                    self.need(NeededGrant::Fs(need));
                }
                RefusedBy::Fs(need)
            }
            NotGranted::Fs {
                need,
                holder: FsHolder::Package { name, entry, run },
            } => {
                if let Some(entry) = entry {
                    self.need(NeededGrant::PackageFs {
                        name: name.clone(),
                        need: entry,
                    });
                }
                if let Some(run) = run {
                    self.need(NeededGrant::Fs(run));
                }
                let message = format!("{NOT_GRANTED}: {target}");
                self.list(RefusedBy::Fs(need), &message, Some(name));
                return;
            }
        };
        self.list(by, &format!("{NOT_GRANTED}: {target}"), None);
    }

    /// Lists a refusal by `by` whose error carries `message`, through the
    /// handle of `package` where it's a package's, unless it's listed
    /// already, while there's room, and counts it after.
    fn list(&mut self, by: RefusedBy, message: &str, package: Option<String>) {
        let message = cut(message);
        if self.listed.iter().any(|listed| {
            listed.by == by && *listed.message == message && listed.package == package
        }) {
            return;
        }
        if self.listed.len() == MAX_LISTED_REFUSALS {
            self.unlisted += 1;
        } else {
            self.listed.push(Refusal {
                by,
                message: message.into_owned(),
                package,
            });
        }
    }

    /// Keeps `needed` among the grants the refused calls needed, unless
    /// it's kept already: an fs kind always, there being few, and a name
    /// while there's room for its kind's and it's short enough to keep,
    /// else marks that there are more of its kind.
    fn need(&mut self, needed: NeededGrant) {
        if self.needed.contains(&needed) {
            return;
        }
        if let (
            Some(kind),
            NeededGrant::Env(name)
            | NeededGrant::Run(name)
            | NeededGrant::RunEnv(name)
            | NeededGrant::Package { name, .. }
            | NeededGrant::PackageFs { name, .. }
            | NeededGrant::PackageNet { name, .. },
        ) = (needed.name_kind(), &needed)
        {
            let names = self
                .needed
                .iter()
                .filter(|kept| kept.name_kind() == Some(kind))
                .count();
            if names == MAX_LISTED_REFUSALS || name.len() > MAX_LISTED_MESSAGE {
                if !self.more_names.contains(&kind) {
                    self.more_names.push(kind);
                }
                return;
            }
        }
        self.needed.push(needed);
    }

    /// Drops the listing of the refusal that is the run's uncaught error,
    /// which its report shows: the one listed refusal whose error is of the
    /// class named `error` and carries `message`. The error carries no
    /// need, so `fs`'s refusals of one path that needed different grants
    /// carry the same class and message; when more than one is listed,
    /// each stays, the uncaught one beside the others, each naming its
    /// need, since which one the report shows is out of reach. When any
    /// refusal was counted, not listed, the uncaught one may be among
    /// those, so every listed one stays.
    pub(crate) fn unlist(&mut self, error: &str, message: &str) {
        if self.unlisted > 0 {
            return;
        }
        let message = cut(message);
        let mut matching = self
            .listed
            .iter()
            .enumerate()
            .filter(|(_, listed)| listed.by.error() == error && *listed.message == message);
        if let (Some((index, _)), None) = (matching.next(), matching.next()) {
            self.listed.remove(index);
        }
    }
}

/// `message`, when it's longer than [`MAX_LISTED_MESSAGE`] bytes, cut to at
/// most that many at a character boundary and marked with its whole length.
fn cut(message: &str) -> Cow<'_, str> {
    if message.len() <= MAX_LISTED_MESSAGE {
        return Cow::Borrowed(message);
    }
    let head = &message[..message.floor_char_boundary(MAX_LISTED_MESSAGE)];
    Cow::Owned(format!("{head}… ({} bytes)", message.len()))
}

#[cfg(test)]
mod tests;
