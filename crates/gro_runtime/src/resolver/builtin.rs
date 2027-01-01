//! The builtin table: the host modules a bare specifier names on the
//! runtime, each implemented inside the binary rather than found on disk.
//!
//! The table is the single source of the builtin mechanism. [`builtin_rows!`]
//! hands each row to a macro of its caller's, so this module holds only
//! gro's own types (the resolver stays free of `deno_core`'s) while the
//! bootstrap names each builtin's backing script and synthetic module from
//! the same rows at compile time, and the loader reads [`BUILTINS`] for each
//! builtin's URL and grant.
//!
//! The table also reserves specifiers it doesn't serve ([`find_reserved`]):
//! the `.js` spelling of each row's specifier, the host modules not built
//! yet ([`UNBUILT_HOST_MODULES`]), the modules Gro has none of whose
//! members are host modules of their own ([`SPLIT_MODULES`]), and every
//! respelling of these or of a row's specifier that a package's `"exports"`
//! would turn into the same path. The resolver refuses one ahead of any
//! package lookup, so a host module's specifier never resolves to a
//! package, and none changes meaning when its builtin lands. A reserved
//! specifier is data only: it has no backing script, members, or
//! synthetic module.
//!
//! `tests/host_modules.txt` pins every host module the table holds, each
//! granted, grant-free, an error row, or unbuilt: the list Gro's TypeScript
//! tests read, so the table is the one place a host module's kind is
//! written.
//!
//! A builtin's URL is its specifier in the `builtin:` scheme, which the
//! resolver refuses from source like every scheme but `file:`
//! ([`ResolveErrorKind::UnsupportedScheme`](super::ResolveErrorKind::UnsupportedScheme)),
//! so only the bare specifier reaches one, and only through the table.

use std::borrow::Cow;
use std::fmt;
use std::sync::LazyLock;

use super::specifier::to_plain_spelling;

/// The name of Gro's package. A specifier of it past `@fuzdev/gro/` is a
/// module's path in Gro's `src/lib`, as a host module's specifier is its
/// file's ([`HostModule::file`]).
pub const GRO_PACKAGE: &str = "@fuzdev/gro";

/// The path in Gro's `src/lib` that a specifier of Gro's package names past
/// `@fuzdev/gro/`, or `None` for any other specifier.
pub fn gro_module_path(specifier: &str) -> Option<&str> {
    specifier.strip_prefix(GRO_PACKAGE)?.strip_prefix('/')
}

/// A host capability a builtin needs its importer to be granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// The args host module's: the script's arguments.
    Args,
    /// The exit host module's: how the run ends, and the code it ends with.
    Exit,
    /// The stdin host module's: reads of standard input.
    Stdin,
    /// The stdout host module's: raw writes to standard output.
    Stdout,
    /// The stderr host module's: raw writes to standard error.
    Stderr,
    /// The env host module's: the environment variables it names.
    Env,
    /// The fs host module's: the directories its root reaches.
    Fs,
    /// The spawn host module's: the programs its root makes handles of.
    Spawn,
    /// The net host module's: the hosts its root reaches.
    Net,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Args => "args",
            Self::Exit => "exit",
            Self::Stdin => "stdin",
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
            Self::Env => "env",
            Self::Fs => "fs",
            Self::Spawn => "spawn",
            Self::Net => "net",
        })
    }
}

/// A builtin module: a host module the runtime implements itself.
#[derive(Debug, PartialEq, Eq)]
pub struct Builtin {
    /// The bare specifier that names it, matched exactly.
    pub specifier: &'static str,
    /// Its URL, the specifier in the `builtin:` scheme: what a resolution
    /// returns and `import.meta.resolve` shows.
    pub url: &'static str,
    /// The grant its importer needs, or none for a grant-free module, which
    /// every importer of a run may import, the project's and a package's
    /// alike.
    pub grant: Option<Capability>,
    /// Its named exports, beside the `default` every builtin has.
    pub exports: &'static [&'static str],
}

/// The table's rows, each handed to `$row`, a macro taking
/// `($specifier:literal, $grant:expr, [$($export:literal),*])`, the results
/// in an array.
macro_rules! builtin_rows {
    ($row:ident) => {
        [
            $row!(
                "@fuzdev/gro/args.ts",
                Some($crate::resolver::Capability::Args),
                ["args"]
            ),
            $row!(
                "@fuzdev/gro/exit.ts",
                Some($crate::resolver::Capability::Exit),
                ["exit", "set_exit_code"]
            ),
            $row!(
                "@fuzdev/gro/env_error.ts",
                None,
                ["EnvError", "is_env_error"]
            ),
            $row!(
                "@fuzdev/gro/env.ts",
                Some($crate::resolver::Capability::Env),
                ["env"]
            ),
            $row!("@fuzdev/gro/cwd.ts", None, ["cwd"]),
            $row!("@fuzdev/gro/pid.ts", None, ["pid"]),
            $row!("@fuzdev/gro/runtime_version.ts", None, ["runtime_version"]),
            $row!(
                "@fuzdev/gro/blake3.ts",
                None,
                [
                    "hash",
                    "create_hasher",
                    "create_keyed_hasher",
                    "create_derive_key_hasher"
                ]
            ),
            $row!(
                "@fuzdev/gro/fs_error.ts",
                None,
                ["FsError", "is_fs_error", "is_own_fs_error"]
            ),
            $row!(
                "@fuzdev/gro/fs.ts",
                Some($crate::resolver::Capability::Fs),
                ["fs"]
            ),
            $row!(
                "@fuzdev/gro/spawn_error.ts",
                None,
                ["SpawnError", "is_spawn_error"]
            ),
            $row!(
                "@fuzdev/gro/spawn.ts",
                Some($crate::resolver::Capability::Spawn),
                ["spawn"]
            ),
            $row!(
                "@fuzdev/gro/tsv.ts",
                None,
                [
                    "format_typescript",
                    "format_svelte",
                    "format_css",
                    "parse_imports_typescript",
                    "parse_imports_svelte",
                    "create_ignore_stack"
                ]
            ),
            $row!(
                "@fuzdev/gro/stdio_error.ts",
                None,
                ["StdioError", "is_stdio_error"]
            ),
            $row!(
                "@fuzdev/gro/stdin.ts",
                Some($crate::resolver::Capability::Stdin),
                ["stdin"]
            ),
            $row!(
                "@fuzdev/gro/stdout.ts",
                Some($crate::resolver::Capability::Stdout),
                ["stdout"]
            ),
            $row!(
                "@fuzdev/gro/stderr.ts",
                Some($crate::resolver::Capability::Stderr),
                ["stderr"]
            ),
            $row!(
                "@fuzdev/gro/net_error.ts",
                None,
                ["NetError", "is_net_error"]
            ),
            $row!(
                "@fuzdev/gro/net.ts",
                Some($crate::resolver::Capability::Net),
                ["net"]
            ),
        ]
    };
}
pub(crate) use builtin_rows;

/// The URL of the builtin named `$specifier`, a literal.
macro_rules! builtin_url {
    ($specifier:literal) => {
        concat!("builtin:", $specifier)
    };
}
pub(crate) use builtin_url;

/// A [`Builtin`] of a row.
macro_rules! builtin_row {
    ($specifier:literal, $grant:expr, [$($export:literal),*]) => {
        Builtin {
            specifier: $specifier,
            url: builtin_url!($specifier),
            grant: $grant,
            exports: &[$($export),*],
        }
    };
}

/// Every builtin, in the table's order.
pub const BUILTINS: &[Builtin] = &builtin_rows!(builtin_row);

/// The builtin `specifier` names, if any.
pub fn find_builtin(specifier: &str) -> Option<&'static Builtin> {
    BUILTINS
        .iter()
        .find(|builtin| builtin.specifier == specifier)
}

/// The host modules not built as builtin modules yet, each by its specifier
/// without the extension, reserved under `.ts` and `.js`.
///
/// None resolves to the package's copy before its row lands. A module joins
/// the table's rows when it's built, and leaves this list.
pub const UNBUILT_HOST_MODULES: &[&str] = &["@fuzdev/gro/watch"];

/// A host module: a row of the table, or one it reserves unbuilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostModule {
    /// A builtin, a row of the table.
    Builtin(&'static Builtin),
    /// A host module not built yet, by its specifier without the extension
    /// ([`UNBUILT_HOST_MODULES`]).
    Unbuilt(&'static str),
}

impl HostModule {
    /// Its file's path in Gro's `src/lib`: its `.ts` specifier past
    /// `@fuzdev/gro/`, which an unbuilt one's stem takes `.ts` for. A
    /// specifier outside Gro's package, which no row has, stays whole, so
    /// it names no file of `src/lib`.
    pub fn file(self) -> Cow<'static, str> {
        match self {
            Self::Builtin(builtin) => {
                Cow::Borrowed(gro_module_path(builtin.specifier).unwrap_or(builtin.specifier))
            }
            Self::Unbuilt(stem) => {
                Cow::Owned(format!("{}.ts", gro_module_path(stem).unwrap_or(stem)))
            }
        }
    }
}

/// Every host module: the table's rows in its order, then the unbuilt ones.
pub fn host_modules() -> impl Iterator<Item = HostModule> {
    BUILTINS.iter().map(HostModule::Builtin).chain(
        UNBUILT_HOST_MODULES
            .iter()
            .map(|stem| HostModule::Unbuilt(stem)),
    )
}

/// The host module whose file is `path` in Gro's `src/lib`, if any
/// ([`HostModule::file`]), by a binary search, since a resolution from
/// Gro's library asks for each relative import.
pub fn find_host_module_file(path: &str) -> Option<HostModule> {
    HOST_MODULE_FILES
        .binary_search_by(|(file, _)| (**file).cmp(path))
        .ok()
        .and_then(|index| HOST_MODULE_FILES.get(index))
        .map(|(_, module)| *module)
}

/// A host module and its file ([`HostModule::file`]).
type HostModuleFile = (Cow<'static, str>, HostModule);

/// Every host module by its file, in the files' order, made once.
///
/// Of two modules with one file, the first in [`host_modules`]' order
/// stays: the sort is stable and the later is dropped.
static HOST_MODULE_FILES: LazyLock<Box<[HostModuleFile]>> = LazyLock::new(|| {
    let mut files: Vec<_> = host_modules()
        .map(|module| (module.file(), module))
        .collect();
    files.sort_by(|(a, _), (b, _)| a.cmp(b));
    files.dedup_by(|(later, _), (kept, _)| later == kept);
    files.into_boxed_slice()
});

/// A module Gro has none of, whose members are modules of their own.
#[derive(Debug, PartialEq, Eq)]
pub struct SplitModule {
    /// Its specifier without the extension, reserved under `.ts` and `.js`.
    pub stem: &'static str,
    /// The modules that hold its members, each by its `.ts` specifier.
    pub modules: &'static [&'static str],
}

/// The modules Gro has none of whose members are modules of their own.
///
/// `process` is one host module per kind of authority, and its errors one
/// grant-free module per family. Each is reserved so it never resolves to
/// a package, its refusal naming the modules to import instead.
pub const SPLIT_MODULES: &[SplitModule] = &[
    SplitModule {
        stem: "@fuzdev/gro/process",
        modules: &[
            "@fuzdev/gro/env.ts",
            "@fuzdev/gro/args.ts",
            "@fuzdev/gro/exit.ts",
            "@fuzdev/gro/stdin.ts",
            "@fuzdev/gro/stdout.ts",
            "@fuzdev/gro/stderr.ts",
            "@fuzdev/gro/cwd.ts",
            "@fuzdev/gro/pid.ts",
            "@fuzdev/gro/runtime_version.ts",
        ],
    },
    SplitModule {
        stem: "@fuzdev/gro/process_error",
        modules: &["@fuzdev/gro/env_error.ts", "@fuzdev/gro/stdio_error.ts"],
    },
];

/// A specifier the table reserves without serving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reserved {
    /// The `.js` spelling of a builtin's specifier, which is its `.ts` one.
    JsSpelling(&'static Builtin),
    /// A builtin's specifier respelled: with a query or fragment,
    /// percent-encoding, or what else URL parsing drops, which a package's
    /// `"exports"` would turn into the same path.
    Respelled(&'static Builtin),
    /// A host module not built yet, by its specifier without the extension
    /// ([`UNBUILT_HOST_MODULES`]).
    Unbuilt(&'static str),
    /// A module Gro has none of, whose members are modules of their own
    /// ([`SPLIT_MODULES`]).
    Split(&'static SplitModule),
}

/// What the table reserves `specifier` as, if anything: a builtin's
/// specifier is no reserved one, since [`find_builtin`] names it.
///
/// A respelling of a builtin's specifier or a reserved one is reserved
/// too: a specifier whose subpath URL parsing and the path's decoding turn
/// into the subpath of one, the same two steps a package's `"exports"`
/// target takes, whatever the package's patterns.
pub fn find_reserved(specifier: &str) -> Option<Reserved> {
    // every reserved specifier is one of gro's, which most bare ones aren't
    gro_module_path(specifier)?;
    if let Some(reserved) = find_reserved_exact(specifier) {
        return Some(reserved);
    }
    let plain = to_plain_spelling(specifier)?;
    find_builtin(&plain)
        .map(Reserved::Respelled)
        .or_else(|| find_reserved_exact(&plain))
}

/// What the table reserves `specifier`, one of gro's, as, spelled exactly.
fn find_reserved_exact(specifier: &str) -> Option<Reserved> {
    if let Some(stem) = specifier.strip_suffix(".js")
        && let Some(builtin) = BUILTINS
            .iter()
            .find(|builtin| builtin.specifier.strip_suffix(".ts") == Some(stem))
    {
        return Some(Reserved::JsSpelling(builtin));
    }
    let stem = specifier
        .strip_suffix(".ts")
        .or_else(|| specifier.strip_suffix(".js"))?;
    UNBUILT_HOST_MODULES
        .iter()
        .find(|unbuilt| **unbuilt == stem)
        .map(|unbuilt| Reserved::Unbuilt(unbuilt))
        .or_else(|| {
            SPLIT_MODULES
                .iter()
                .find(|split| split.stem == stem)
                .map(Reserved::Split)
        })
}
