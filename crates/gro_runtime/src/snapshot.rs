//! The startup snapshot: the runtime's extensions evaluated once at build time
//! and serialized, so a process starts from the heap image instead of
//! evaluating their JS, and runs off its build tree.
//!
//! Two stages. [`make_snapshot`] builds the snapshot in a process of its own
//! (V8 initializes once per process, in snapshotting mode or not) from the
//! same extension list the runtime uses. Its output also names the residual
//! lazy scripts, the ones a start from the snapshot can still load, of which
//! the snapshot holds no copy: the `deno_web` and `deno_webidl` scripts that
//! load on demand and weren't loaded while the snapshot was made, each read
//! from its file on the build machine ([`WebScripts`] for `deno_web`'s), and
//! gro's own, the class scripts and the builtins' backing scripts, these made
//! each from its row (`bootstrap::residual_scripts`), all of them by their
//! text. The binary that starts from the snapshot embeds them as a table
//! ([`StartupSnapshot`]) read on a script's first load, a web script's by
//! `crate::web_script` and a backing script's by `deno_core`, so a
//! start registers no script and makes none; the rest of the extensions' JS
//! lives only in the snapshot. The extension list declares no lazy ES modules
//! (see `bootstrap::extensions`), so there is no table of those.
//!
//! [`Snapshot::write_to`] writes a made snapshot as the two files the binary
//! embeds, `snapshot.bin` and `residual.rs`, and `residual.txt`, the
//! residual scripts' specifiers, which a binary with no snapshot of its own
//! makes their code cache of. That cache, one blob per engine, is made
//! from the snapshot by a runtime it starts (`crate::code_cache::scripts`),
//! and the binary embeds it with the snapshot ([`StartupSnapshot`]).
//!
//! **The op functions' addresses.** A snapshot holds each op's function,
//! and V8 writes a function there as an index into the runtime's table of
//! external references, which `deno_core` builds from the ops in order,
//! each op's slow function and its fast one when it has one. A start reads
//! the index in its own table, where eval has put its refusal at each
//! refused op's slow function and nothing at its fast one
//! (`bootstrap::REFUSED_OPS`). V8 finds the index by the function's
//! address, taking the first reference that holds it, and a release build
//! merges functions that compile to the same code into one address. So an
//! op whose function shares its address is written by another op's place,
//! and runs at a start as whatever that start put there: eval could run a
//! refused op as one it keeps, an op it keeps as the refusal, or either as
//! nothing. A snapshot's op functions are slow ones alone, since
//! `deno_core` gives a function no fast call while it makes a snapshot.
//!
//! [`make_snapshot`] reads the addresses of the runtime it makes the
//! snapshot of (`deno_core` is patched to give them, `vendor/README.md`)
//! and makes none unless each refused op's slow function shares its address
//! with no function but other refused ops' slow ones, and its fast function
//! with no slow one (`check_refused_functions`). The addresses are that
//! process's, which is where the indexes are decided: a start reads them by
//! position, whatever its own addresses are. The check reads the ops'
//! references alone: `deno_core`'s own callbacks in the table, and the
//! filler it puts where an op has no fast function, are out of its reach.
//!
//! **A start from the snapshot.** It binds no op again
//! (`skip_op_registration`, set in `runtime::new_runtime`): the snapshot's op
//! functions, each without its fast call, are the only ones for the run. `deno_core` would make each op that has a fast call again at
//! the first call of `op_load_ext_script`, which no run calls: a web script
//! the snapshot doesn't hold is loaded by gro itself (`crate::web_script`),
//! and calls the ops as the snapshot holds them.
//! Nothing calls `op_lazy_load_esm`. Each op function reaches the
//! starting runtime's implementation of its op, eval's refusal included, and
//! that runtime's state, through the external-reference table
//! `deno_core` builds from the runtime's ops. gro's own functions are in no
//! snapshot: each start hands them to the bootstrap
//! (`bootstrap::functions`), eval's refusals in place of the ones it refuses.
//!
//! The runtime's tests start from a snapshot too, in child processes: one
//! makes it (`process_tests::make_startup_snapshot`), and a second starts
//! every runtime of its own from it (`runtime::tests::snapshot_child`), since
//! a process's isolates share one read-only heap. They hold the op
//! functions, eval's refusals, and the namespace function's check to what a start from
//! source gives, and eval's refusals on each of eval's engines, jitless and
//! with the JIT, each engine a child's. `cargo xtask build --verify` runs
//! them built with the build's profile, with one more
//! (`the_built_snapshot_refuses_the_refused_ops`) whose runtimes start from
//! the snapshot the build embeds. A snapshot names an op's function by its
//! place in the table of the process that made it, and a start reads the
//! place in its own table, so that test sees what `gro` would of an op the
//! snapshot encodes by another's place. The test binary is `gro_runtime`'s,
//! not `gro`: the release profile but for `panic = "abort"`, which cargo
//! leaves off a test, over another crate graph, so what its link merges
//! needn't be what `gro`'s does.

use std::cell::RefCell;
use std::fmt;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use deno_core::snapshot::{CreateSnapshotOptions, create_snapshot};
use deno_core::{Extension, ExtensionFileSource, ExtensionFileSourceCode, JsRuntime};

use crate::BINARY_NAME;
use crate::bootstrap::{self, Ops, OwnSources};
use crate::code_cache::scripts::ScriptCaches;
use crate::engine::Engine;

/// The scripts of `deno_web` a run can load, by file name, sorted.
///
/// They're the ones the bootstrap and gro's class scripts name and each one a
/// script among them names, the only way a script loads one. The runtime
/// declares these and no other of the crate's, so no other is read, held in a
/// snapshot, or embedded. The tests of `bootstrap::web_scripts` walk the
/// scripts from those and hold the walk to this list: a script it names
/// that the list lacks fails the walk, and one on the list it doesn't reach
/// fails the comparison. `02_structured_clone.js` and `13_message_port.js` are
/// named and not among them: the bootstrap's loader answers for the first with
/// gro's own `structuredClone`, and for the second with a function that does
/// nothing.
pub const DENO_WEB_SCRIPTS: [&str; 14] = [
    "00_infra.js",
    "00_url.js",
    "01_console.js",
    "01_dom_exception.js",
    "01_urlpattern.js",
    "02_event.js",
    "02_timers.js",
    "03_abort_signal.js",
    "05_base64.js",
    "06_streams.js",
    "08_text_encoding.js",
    "09_file.js",
    "14_compression.js",
    "15_performance.js",
];

/// Where `deno_web`'s lazily loaded scripts are read from disk.
///
/// The making of a snapshot reads them, and so does a runtime that starts
/// without one, which reads every script it loads from its file. A start
/// from a snapshot reads none, taking each script the snapshot doesn't hold
/// from its table.
///
/// The directory is given when the build runs, never compiled in, so a
/// binary names no path of the machine that built it, and builds of one
/// commit from two checkouts are the same bytes. gro's own JS comes with it,
/// from the binary, so one that never makes a `WebScripts` carries no copy of
/// that beside its snapshot's. The directory is the vendored crate's
/// own (`vendor/deno_web/`), holding [`DENO_WEB_SCRIPTS`]. Its path is
/// text, since `deno_core` takes each script's path as a `str`. A
/// directory that lacks one fails before it's read: the making of a
/// snapshot names the file, and a start without a snapshot names the
/// directory and the file.
#[derive(Debug, Clone, Copy)]
pub struct WebScripts {
    /// The directory the scripts are read from.
    dir: &'static str,
    /// The scripts as `deno_core` declares them, each `ext:deno_web/` and
    /// its file name, read from its path in the directory.
    files: &'static [ExtensionFileSource],
    /// gro's own JS, which goes where `deno_web`'s does: to a start without
    /// a snapshot and the making of one, and to no other.
    own: OwnSources,
}

impl WebScripts {
    /// The scripts in `dir`. The directory, and the scripts' specifiers and
    /// paths, are held for the rest of the process, as `deno_core` takes
    /// them, so a process makes this once for a directory.
    #[must_use]
    pub fn in_dir(dir: &str) -> Self {
        let dir: &'static str = dir.to_owned().leak();
        let files: Vec<ExtensionFileSource> = DENO_WEB_SCRIPTS
            .iter()
            .map(|name| {
                let specifier: &'static str = format!("ext:deno_web/{name}").leak();
                let path: &'static str = format!("{dir}/{name}").leak();
                ExtensionFileSource::loaded_during_snapshot(specifier, path)
            })
            .collect();
        Self {
            dir,
            files: files.leak(),
            own: bootstrap::OWN_SOURCES,
        }
    }

    /// The source of the script `specifier`, read from its file, or `None`
    /// for one it doesn't name or can't read.
    pub(crate) fn read(self, specifier: &str) -> Option<String> {
        let file = self.files.iter().find(|file| file.specifier == specifier)?;
        Some(file.load().ok()?.as_str().to_owned())
    }

    /// Opens each script and checks it's a regular file, so a start
    /// without a snapshot that can't read one says which, where
    /// `deno_core`'s read of it fails with the system's error alone. A
    /// directory opens, and only its read fails.
    ///
    /// # Errors
    ///
    /// Returns the message naming the directory, the first script that
    /// doesn't open or isn't a regular file, and why.
    pub(crate) fn check_open(self) -> Result<(), String> {
        for file in self.files {
            let ExtensionFileSourceCode::LoadedFromFsDuringSnapshot(path) = file.code else {
                continue;
            };
            let fault = match std::fs::File::open(path).and_then(|opened| opened.metadata()) {
                Ok(info) if info.is_file() => continue,
                Ok(_) => "isn't a regular file".to_owned(),
                Err(error) => format!("doesn't open: {error}"),
            };
            let name = path.rsplit('/').next().unwrap_or(path);
            return Err(format!(
                "a start without a snapshot reads deno_web's scripts from {}, and its {name} \
                 {fault}",
                self.dir
            ));
        }
        Ok(())
    }

    /// The scripts as `deno_web`'s extension declares them.
    pub(crate) const fn files(self) -> &'static [ExtensionFileSource] {
        self.files
    }

    /// gro's own JS.
    pub(crate) const fn own(self) -> OwnSources {
        self.own
    }
}

/// The file [`Snapshot::write_to`] writes the serialized heap to, which the
/// binary's build includes and its code cache is made from
/// (`crate::code_cache`).
pub const SNAPSHOT_FILE: &str = "snapshot.bin";

/// The file [`Snapshot::write_to`] writes the residual scripts' specifiers
/// to, one a line.
///
/// A build with no snapshot of its own reads it to make the lazily loaded
/// scripts' code cache (`crate::code_cache::scripts`).
pub const RESIDUAL_LIST_FILE: &str = "residual.txt";

/// A snapshot to start from, as the binary embeds it.
///
/// It comes with the residual lazy scripts it needs: `(specifier, source)`
/// pairs sorted by specifier, every source 7-bit ASCII ([`make_snapshot`]
/// produces them that way).
#[derive(Clone, Copy)]
pub struct StartupSnapshot {
    /// The serialized heap.
    pub bytes: &'static [u8],
    /// The residual lazy scripts.
    pub residual_lazy_js: &'static [(&'static str, &'static str)],
    /// The code cache of the residual web scripts, per engine, made from
    /// this snapshot (`crate::code_cache::scripts`).
    pub script_caches: ScriptCaches,
}

impl fmt::Debug for StartupSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let specifiers: Vec<&str> = self
            .residual_lazy_js
            .iter()
            .map(|(specifier, _)| *specifier)
            .collect();
        f.debug_struct("StartupSnapshot")
            .field("bytes", &self.bytes.len())
            .field("residual_lazy_js", &specifiers)
            .field("script_caches", &self.script_caches)
            .finish()
    }
}

/// A snapshot as [`make_snapshot`] builds it.
#[derive(Debug)]
pub struct Snapshot {
    /// The serialized heap.
    pub bytes: Box<[u8]>,
    /// The lazy scripts not in the snapshot, sorted by specifier.
    pub residual_lazy_js: Vec<ResidualSource>,
}

impl Snapshot {
    /// Writes `snapshot.bin` (the heap), `residual.rs` (the residual
    /// table, as Rust source), and `residual.txt` (the residual scripts'
    /// specifiers, one a line) into `dir`, which must exist. A file already
    /// holding the same bytes is left as it is, so its unchanged modification
    /// time doesn't relink what embeds it: the same sources make the same
    /// snapshot.
    ///
    /// `residual.rs` defines the static `RESIDUAL_LAZY_JS` that
    /// [`StartupSnapshot`]'s table comes from, one entry a line,
    /// `(specifier, "text")`: each script's text is written here, never a
    /// path of the machine that made it, so builds of one commit from two
    /// checkouts embed the same table.
    ///
    /// # Errors
    ///
    /// Returns [`SnapshotError::Write`] when a file can't be written.
    pub fn write_to(&self, dir: &Path) -> Result<(), SnapshotError> {
        let residual_rs = format!(
            "// generated by `{BINARY_NAME} make-snapshot`: the lazily loaded extension \
             sources the\n\
             // snapshot doesn't carry, sorted by specifier, the web extensions' read from\n\
             // the build machine and the builtins' backing scripts, each written here\n\
             pub static RESIDUAL_LAZY_JS: &[(&str, &str)] = &[\n{}];\n",
            residual_entries(&self.residual_lazy_js),
        );
        let mut residual_list = String::new();
        for source in &self.residual_lazy_js {
            residual_list.push_str(&source.specifier);
            residual_list.push('\n');
        }
        for (name, content) in [
            (SNAPSHOT_FILE, &self.bytes[..]),
            ("residual.rs", residual_rs.as_bytes()),
            (RESIDUAL_LIST_FILE, residual_list.as_bytes()),
        ] {
            let path = dir.join(name);
            if std::fs::read(&path).is_ok_and(|existing| existing == content) {
                continue;
            }
            std::fs::write(&path, content)
                .map_err(|source| SnapshotError::Write { path, source })?;
        }
        Ok(())
    }
}

/// The table's entries as Rust source, one a line: `(specifier, "text")`.
fn residual_entries(sources: &[ResidualSource]) -> String {
    let mut entries = String::new();
    for source in sources {
        // `{:?}` quotes and escapes each as a Rust string literal
        let _ = writeln!(entries, "    ({:?}, {:?}),", source.specifier, source.code);
    }
    entries
}

/// A lazily loaded extension source the snapshot doesn't carry: a web
/// extension's script, read from its file when the snapshot was made, or a
/// builtin's backing script, made then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResidualSource {
    /// Its specifier, such as `ext:deno_web/14_compression.js`.
    pub specifier: String,
    /// Its text, 7-bit ASCII, which the binary embeds.
    pub code: String,
}

/// Why a snapshot couldn't be made.
#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    /// An extension source couldn't be read.
    #[error("failed to read the extension source {path}: {source}")]
    Read {
        /// The source file.
        path: PathBuf,
        /// The read failure.
        source: std::io::Error,
    },
    /// An extension source isn't 7-bit ASCII, which V8 would read as Latin-1
    /// and silently corrupt.
    #[error("the extension source {0} is not 7-bit ASCII")]
    NotAscii(PathBuf),
    /// Evaluating the extensions failed.
    #[error("failed to create the snapshot: {0}")]
    Create(#[source] deno_core::error::CoreError),
    /// A snapshot file couldn't be written.
    #[error("failed to write {path}: {source}")]
    Write {
        /// The file.
        path: PathBuf,
        /// The write failure.
        source: std::io::Error,
    },
    /// An op eval refuses isn't one the runtime registers, so it's refused
    /// in name only.
    #[error("eval refuses the op {0}, and the runtime registers no op of that name")]
    RefusedOpUnregistered(&'static str),
    /// A function of an op eval refuses is at the address of another op's
    /// function, so the snapshot would write one by the other's place among
    /// the external references.
    #[error(
        "the {refused_function} function of {refused}, an op eval refuses, is at the address of \
         the {other_function} function of {other}: the build merged the two, and a snapshot \
         writes a function by the first external reference that holds its address, so a start \
         from this one could run either op as the other, a refused one as one eval keeps"
    )]
    SharedOpFunction {
        /// The refused op.
        refused: &'static str,
        /// Which of its functions shares its address.
        refused_function: OpFunction,
        /// The op it shares it with.
        other: &'static str,
        /// Which of that op's functions it is.
        other_function: OpFunction,
    },
}

/// Which of an op's functions: the one every call can take, or the one V8's
/// optimized code calls directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpFunction {
    /// The slow function, a V8 function callback.
    Slow,
    /// The fast function.
    Fast,
}

impl fmt::Display for OpFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Slow => "slow",
            Self::Fast => "fast",
        })
    }
}

/// An op's functions, by the addresses its runtime's external references
/// hold for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OpFunctions {
    /// The op's name.
    pub name: &'static str,
    /// Its slow function's address.
    pub slow: usize,
    /// Its fast function's, when it has one.
    pub fast: Option<usize>,
}

/// Every op of `runtime` with its functions' addresses, in the order of its
/// external references.
pub(crate) fn op_functions(runtime: &JsRuntime) -> Vec<OpFunctions> {
    runtime
        .op_function_addresses()
        .into_iter()
        .map(|(name, slow, fast)| OpFunctions { name, slow, fast })
        .collect()
}

/// Fails unless each op `refused` names is among `ops`, its slow function
/// sharing its address with no function but the slow ones of other refused
/// ops, and its fast function with no slow one: what the snapshot of a
/// runtime with these `ops` needs for eval's refusals to land on the
/// refused ops and no other (the module doc has why).
///
/// # Errors
///
/// Returns [`SnapshotError::RefusedOpUnregistered`] for a name no op has,
/// and [`SnapshotError::SharedOpFunction`], naming both ops, for an address
/// shared otherwise.
pub(crate) fn check_refused_functions(
    ops: &[OpFunctions],
    refused: &[&'static str],
) -> Result<(), SnapshotError> {
    if let Some(name) = refused
        .iter()
        .find(|name| !ops.iter().any(|op| op.name == **name))
    {
        return Err(SnapshotError::RefusedOpUnregistered(name));
    }
    let is_refused = |op: &OpFunctions| refused.contains(&op.name);
    for (at, op) in ops.iter().enumerate().filter(|(_, op)| is_refused(op)) {
        for (other_at, other) in ops.iter().enumerate() {
            let functions = if other_at == at {
                None
            } else if other.slow == op.slow && !is_refused(other) {
                Some((OpFunction::Slow, OpFunction::Slow))
            } else if other.fast == Some(op.slow) {
                Some((OpFunction::Slow, OpFunction::Fast))
            } else if op.fast == Some(other.slow) {
                Some((OpFunction::Fast, OpFunction::Slow))
            } else {
                None
            };
            if let Some((refused_function, other_function)) = functions {
                return Err(SnapshotError::SharedOpFunction {
                    refused: op.name,
                    refused_function,
                    other: other.name,
                    other_function,
                });
            }
        }
    }
    Ok(())
}

/// Builds the startup snapshot from the runtime's extensions, reading
/// `deno_web`'s scripts from `web_scripts`.
///
/// Must run in a process that runs no other runtime: V8 initializes once per
/// process, and this initializes it for snapshotting, on the engine `_engine`
/// names ([`crate::engine`]).
///
/// # Errors
///
/// Returns [`SnapshotError`] when an extension source can't be read or isn't
/// ASCII, when evaluating the extensions fails, or when an op eval refuses is
/// at an address the snapshot can't tell from another op's, or isn't
/// registered (`check_refused_functions`).
pub fn make_snapshot(engine: Engine, web_scripts: WebScripts) -> Result<Snapshot, SnapshotError> {
    make_snapshot_of(engine, web_scripts.own(), || {
        bootstrap::extensions(Ops::Kept, Some(web_scripts))
    })
}

/// [`make_snapshot`], from `own`'s class scripts and the extensions `listed`
/// returns, the same list at each call: the runtime's own, but in a test of what a snapshot isn't
/// made from.
pub(crate) fn make_snapshot_of(
    _engine: Engine,
    own: OwnSources,
    listed: impl Fn() -> Vec<Extension>,
) -> Result<Snapshot, SnapshotError> {
    // a second copy of the same list, to read the sources the snapshot leaves out
    let extensions = listed();
    for path in disk_sources(&extensions) {
        read_ascii(path)?;
    }

    let functions = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&functions);
    let output = create_snapshot(
        CreateSnapshotOptions {
            // deno_core never reads it, and `env!("CARGO_MANIFEST_DIR")` would
            // bake the checkout's path into the binary
            cargo_manifest_dir: "",
            startup_snapshot: None,
            skip_op_registration: false,
            extensions: listed(),
            // every embedded source is JS
            extension_transpiler: None,
            // the addresses this runtime's snapshot names its op functions by
            with_runtime_cb: Some(Box::new(move |runtime| {
                *seen.borrow_mut() = op_functions(runtime);
            })),
        },
        None,
    )
    .map_err(SnapshotError::Create)?;
    check_refused_functions(&functions.borrow(), &bootstrap::REFUSED_OPS)?;

    let consumed = &output.consumed_lazy_specifiers;
    let mut residual_lazy_js = Vec::new();
    for file in extensions
        .iter()
        .flat_map(|extension| extension.lazy_loaded_js_files.iter())
    {
        if let ExtensionFileSourceCode::LoadedFromFsDuringSnapshot(path) = file.code
            && !consumed.iter().any(|specifier| specifier == file.specifier)
        {
            residual_lazy_js.push(ResidualSource {
                specifier: file.specifier.to_owned(),
                code: read_ascii(path)?,
            });
        }
    }
    // no snapshot holds a lazily loaded script of gro's own
    residual_lazy_js.extend(bootstrap::residual_scripts(own).into_iter().map(
        |(specifier, script)| ResidualSource {
            specifier: specifier.to_owned(),
            code: script,
        },
    ));
    residual_lazy_js.sort_by(|a, b| a.specifier.cmp(&b.specifier));
    Ok(Snapshot {
        bytes: output.output,
        residual_lazy_js,
    })
}

/// The path of every extension source read from the build machine's disk.
fn disk_sources(extensions: &[Extension]) -> impl Iterator<Item = &'static str> {
    extensions
        .iter()
        .flat_map(|extension| {
            [
                &extension.js_files,
                &extension.esm_files,
                &extension.lazy_loaded_js_files,
                &extension.lazy_loaded_esm_files,
            ]
        })
        .flat_map(|files| files.iter())
        .filter_map(|file| match file.code {
            ExtensionFileSourceCode::LoadedFromFsDuringSnapshot(path) => Some(path),
            _ => None,
        })
}

/// The text of the file at `path`, which must be 7-bit ASCII.
fn read_ascii(path: &str) -> Result<String, SnapshotError> {
    let bytes = std::fs::read(path).map_err(|source| SnapshotError::Read {
        path: PathBuf::from(path),
        source,
    })?;
    if bytes.is_ascii() {
        Ok(bytes.into_iter().map(char::from).collect())
    } else {
        Err(SnapshotError::NotAscii(PathBuf::from(path)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A start without a snapshot names the script that doesn't open, the
    /// last in the declared order here, and passes a directory holding them
    /// all.
    #[test]
    fn check_open_names_the_script_that_doesnt_open() {
        let dir = crate::test_support::TestDir::in_system_temp("check_open");
        let root = dir.path().to_str().unwrap().to_owned();
        let missing = *DENO_WEB_SCRIPTS.last().unwrap();
        for name in &DENO_WEB_SCRIPTS {
            if *name != missing {
                std::fs::write(dir.path().join(name), "").unwrap();
            }
        }
        let error = WebScripts::in_dir(&root).check_open().unwrap_err();
        assert_eq!(
            error,
            format!(
                "a start without a snapshot reads deno_web's scripts from {root}, and its \
                 {missing} doesn't open: No such file or directory (os error 2)"
            )
        );
        std::fs::write(dir.path().join(missing), "").unwrap();
        assert_eq!(WebScripts::in_dir(&root).check_open(), Ok(()));
    }

    /// A script that's a directory opens, so the check names it as not a
    /// regular file, where `deno_core`'s read would fail naming no path.
    #[test]
    fn check_open_names_a_script_that_isnt_a_regular_file() {
        let dir = crate::test_support::TestDir::in_system_temp("check_open_dir");
        let root = dir.path().to_str().unwrap().to_owned();
        let first = DENO_WEB_SCRIPTS[0];
        std::fs::create_dir(dir.path().join(first)).unwrap();
        for name in &DENO_WEB_SCRIPTS[1..] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        assert_eq!(
            WebScripts::in_dir(&root).check_open(),
            Err(format!(
                "a start without a snapshot reads deno_web's scripts from {root}, and its \
                 {first} isn't a regular file"
            ))
        );
    }

    /// An op with a slow function alone.
    const fn slow(name: &'static str, slow: usize) -> OpFunctions {
        OpFunctions {
            name,
            slow,
            fast: None,
        }
    }

    /// An op with both functions.
    const fn fast(name: &'static str, slow: usize, fast: usize) -> OpFunctions {
        OpFunctions {
            name,
            slow,
            fast: Some(fast),
        }
    }

    /// The ops the cases below call refused.
    const REFUSED: [&str; 2] = ["refused_a", "refused_b"];

    /// What the check makes of `ops`, with [`REFUSED`] refused: nothing, or
    /// the refused op, its function, the other op, and its function.
    fn shared(ops: &[OpFunctions]) -> Option<(&'static str, OpFunction, &'static str, OpFunction)> {
        match check_refused_functions(ops, &REFUSED) {
            Ok(()) => None,
            Err(SnapshotError::SharedOpFunction {
                refused,
                refused_function,
                other,
                other_function,
            }) => Some((refused, refused_function, other, other_function)),
            Err(error) => panic!("{error}"),
        }
    }

    /// Addresses a refused op may share: none, or another refused op's slow
    /// function with its own slow one, which eval refuses alike, and
    /// another op's fast function with its own fast one, which no snapshot
    /// holds. Ops eval keeps share theirs freely, as a release build's do.
    #[test]
    fn a_refused_op_shares_its_slow_function_with_refused_ops_alone() {
        use OpFunction::{Fast, Slow};

        let apart = [
            fast("kept_a", 1, 2),
            slow("kept_b", 3),
            fast("refused_a", 4, 5),
            slow("refused_b", 6),
        ];
        assert_eq!(shared(&apart), None);
        let harmless = [
            // two kept ops, every function shared
            fast("kept_a", 1, 2),
            fast("kept_b", 1, 2),
            // two refused ops' slow functions, and their fast ones with a kept op's
            fast("refused_a", 4, 2),
            fast("refused_b", 4, 2),
        ];
        assert_eq!(shared(&harmless), None);

        // a kept op's slow function, registered before the refused op or after
        let hole = [
            slow("kept_a", 1),
            slow("refused_a", 1),
            slow("refused_b", 2),
        ];
        assert_eq!(shared(&hole), Some(("refused_a", Slow, "kept_a", Slow)));
        let closed = [
            slow("refused_a", 2),
            slow("refused_b", 1),
            slow("kept_a", 1),
        ];
        assert_eq!(shared(&closed), Some(("refused_b", Slow, "kept_a", Slow)));
        // any op's fast function at a refused op's slow one, a refused op's too
        let kept_fast = [
            fast("kept_a", 1, 7),
            slow("refused_a", 7),
            slow("refused_b", 2),
        ];
        assert_eq!(
            shared(&kept_fast),
            Some(("refused_a", Slow, "kept_a", Fast))
        );
        let refused_fast = [fast("refused_a", 1, 7), slow("refused_b", 7)];
        assert_eq!(
            shared(&refused_fast),
            // the first refused op in the table is the one named as refused
            Some(("refused_a", Fast, "refused_b", Slow))
        );
        // a refused op's fast function at a kept op's slow one
        let fast_slow = [
            fast("refused_a", 1, 7),
            slow("refused_b", 2),
            slow("kept_a", 7),
        ];
        assert_eq!(
            shared(&fast_slow),
            Some(("refused_a", Fast, "kept_a", Slow))
        );
        // an op's own two functions are its own business
        let own = [fast("refused_a", 7, 7), slow("refused_b", 2)];
        assert_eq!(shared(&own), None);
    }

    /// A refused name no op has fails the check, an empty table included,
    /// so the check never passes for want of anything to read.
    #[test]
    fn a_refused_op_must_be_registered() {
        for ops in [&[][..], &[slow("refused_a", 1), slow("kept_a", 2)]] {
            let error = check_refused_functions(ops, &REFUSED).unwrap_err();
            let expected = if ops.is_empty() {
                "refused_a"
            } else {
                "refused_b"
            };
            assert!(
                matches!(error, SnapshotError::RefusedOpUnregistered(name) if name == expected),
                "{error}"
            );
        }
    }

    /// The failure names both ops and both functions.
    #[test]
    fn a_shared_function_s_failure_names_both_ops() {
        let ops = [
            slow("kept_a", 1),
            slow("refused_a", 1),
            slow("refused_b", 2),
        ];
        assert_eq!(
            check_refused_functions(&ops, &REFUSED)
                .unwrap_err()
                .to_string(),
            "the slow function of refused_a, an op eval refuses, is at the address of the slow \
             function of kept_a: the build merged the two, and a snapshot writes a function by \
             the first external reference that holds its address, so a start from this one could \
             run either op as the other, a refused one as one eval keeps"
        );
    }
}
