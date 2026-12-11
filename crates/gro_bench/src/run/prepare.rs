//! The run's preparation: checking the corpora pin, resolving the suite's
//! files, writing a fresh copy of each collection and project its workloads
//! run in, and building the rows' commands.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::command::{Program, RowCommand, resolve_program, row_args};
use super::sample::Sampler;
use crate::collection::materialize;
use crate::error::BenchError;
use crate::git::{git_command, git_command_line, read_corpora_collection};
use crate::phases::PHASES_FILE_ENV;
use crate::project::{materialize_project, resolve_packages, write_node_modules};
use crate::suite::{FileArg, Runtime, Suite, Tail, Workload};

/// The suite's corpora checkout, checked against its pin.
pub(super) struct Corpora {
    /// The checkout, resolved.
    pub(super) path: PathBuf,
    /// Each pinned collection's tree id, by name, as the checkout has it.
    pub(super) collections: BTreeMap<String, String>,
}

/// Checks each collection the suite's corpora pin names, when it pins any,
/// against its pinned tree, refusing the first one off its pin, missing, or
/// with local changes.
pub(super) fn check_corpora_pin(suite: &Suite, dir: &Path) -> Result<Option<Corpora>, BenchError> {
    let Some(pin) = &suite.corpora else {
        return Ok(None);
    };
    let path = resolve_file(dir, &pin.path)?;
    for (collection, pinned) in &pin.collections {
        let found = read_corpora_collection(&path, collection)?;
        if found != *pinned {
            return Err(BenchError::CorporaCollection {
                path,
                collection: collection.clone(),
                pinned: pinned.clone(),
                found,
            });
        }
    }
    Ok(Some(Corpora {
        path,
        collections: pin.collections.clone(),
    }))
}

/// What a run measures, resolved: each runtime's program, each row's
/// command, the copies its workloads run in, and the files it hashes.
pub(super) struct Plan {
    /// Each runtime's program, in the suite's runtime order.
    pub(super) programs: Vec<Program>,
    /// Each row's command, in [`Suite::rows`] order.
    pub(super) rows: Vec<RowCommand>,
    /// The copies of the collections and projects the workloads run in.
    pub(super) copies: Copies,
    /// Every file the run hashes: the programs, the suite's files, and every
    /// file of every copy.
    pub(super) artifacts: BTreeSet<PathBuf>,
    /// The scripts, file arguments, and stdin files, by their paths as the
    /// suite writes them.
    pub(super) suite_files: BTreeMap<String, PathBuf>,
}

/// Resolves the suite's files, recording each as an artifact and as a suite
/// file.
struct Resolver<'a> {
    dir: &'a Path,
    artifacts: BTreeSet<PathBuf>,
    suite_files: BTreeMap<String, PathBuf>,
}

impl Resolver<'_> {
    /// Resolves `file` ([`resolve_file`]) and records it.
    fn resolve(&mut self, file: &Path) -> Result<PathBuf, BenchError> {
        let resolved = resolve_file(self.dir, file)?;
        self.artifacts.insert(resolved.clone());
        self.suite_files
            .insert(file.to_string_lossy().into_owned(), resolved.clone());
        Ok(resolved)
    }
}

/// Resolves the suite's programs and files, writes the copies its workloads
/// run in, and builds each row's command, with a phases file from `sampler`
/// where it takes one.
pub(super) fn plan_rows(
    suite: &Suite,
    dir: &Path,
    work_dir: &Path,
    corpora: Option<&Corpora>,
    sampler: &Sampler,
) -> Result<Plan, BenchError> {
    let programs = suite
        .runtimes
        .iter()
        .map(|runtime| resolve_program(runtime, dir))
        .collect::<Result<Vec<_>, _>>()?;
    let mut resolver = Resolver {
        dir,
        artifacts: programs
            .iter()
            .map(|program| program.path.clone())
            .collect(),
        suite_files: BTreeMap::new(),
    };
    // every workload's script
    let scripts = suite
        .workloads
        .iter()
        .filter_map(|workload| Some((workload.name.as_str(), workload.script.as_deref()?)))
        .map(|(name, script)| Ok((name, resolver.resolve(script)?)))
        .collect::<Result<BTreeMap<_, _>, BenchError>>()?;
    // each runtime's stdin file, hashed like a file argument
    let stdins = suite
        .runtimes
        .iter()
        .map(|runtime| {
            runtime
                .stdin
                .as_ref()
                .map(|FileArg { file }| resolver.resolve(file))
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut copies = materialize_collections(suite, corpora, dir, work_dir, &scripts)?;
    materialize_projects(suite, dir, work_dir, &mut copies)?;
    let program_of: BTreeMap<&str, (&Program, &Option<PathBuf>)> = suite
        .runtimes
        .iter()
        .map(|runtime| runtime.name.as_str())
        .zip(programs.iter().zip(&stdins))
        .collect();
    let mut rows = Vec::new();
    for (workload, runtime) in suite.rows() {
        let name = workload.name.as_str();
        let copy = row_copy(&copies, workload, &runtime.name)?;
        let tail = match workload.tail() {
            Some(Tail::Script(_)) => {
                let script = copy.unwrap_or_else(|| &scripts[name]);
                vec![script.as_os_str().to_owned()]
            }
            Some(Tail::Args(args)) => args.iter().map(OsString::from).collect(),
            // `Suite::validate` refuses this before any run gets here
            None => {
                return Err(BenchError::SuiteInvalid(format!(
                    "the workload `{name}` names neither a script nor args, or both"
                )));
            }
        };
        let (args, mut env) = row_args(runtime, workload, tail, &mut |file: &Path| {
            resolver.resolve(file)
        })?;
        let (program, stdin) = program_of[runtime.name.as_str()];
        let phases_file = sampler.phases_file(&runtime.name);
        if let Some(file) = phases_file {
            env.insert(PHASES_FILE_ENV.to_owned(), file.display().to_string());
        }
        rows.push(RowCommand {
            runtime: runtime.name.clone(),
            workload: workload.name.clone(),
            program: program.clone(),
            args,
            env,
            warmup: workload.warmup,
            stdin: stdin.clone(),
            stdout: runtime.stdout,
            phases: phases_file.is_some(),
            // a script's copy is its entry, which runs from where it's run
            cwd: copy.filter(|_| workload.script.is_none()).cloned(),
        });
    }
    let Resolver {
        mut artifacts,
        suite_files,
        ..
    } = resolver;
    artifacts.extend(copies.files.iter().cloned());
    Ok(Plan {
        programs,
        rows,
        copies,
        artifacts,
        suite_files,
    })
}

/// Where the row of `workload` under `runtime` runs, from `copies`: its
/// copy's entry for a workload of a script, or its copy's root for one of
/// args; `None` for a workload with neither a collection nor a project,
/// which runs where it is. A workload with one whose row has no copy fails
/// rather than run outside it.
fn row_copy<'c>(
    copies: &'c Copies,
    workload: &Workload,
    runtime: &str,
) -> Result<Option<&'c PathBuf>, BenchError> {
    if workload.collection.is_none() && workload.project.is_none() {
        return Ok(None);
    }
    let key = (workload.name.clone(), runtime.to_owned());
    let found = if workload.script.is_some() {
        copies.entries.get(&key)
    } else {
        copies.dirs.get(&key)
    };
    // can't fire: every row of a workload with a copy gets one, as its
    // runtimes are the ones it runs under
    found.map(Some).ok_or_else(|| {
        BenchError::SuiteInvalid(format!(
            "the workload `{}` has no copy for its row under `{runtime}`",
            workload.name
        ))
    })
}

/// The collections and projects a run copied: what each workload with one
/// runs, and what the run checks didn't change.
#[derive(Debug, Default)]
pub(super) struct Copies {
    /// Each copy's root, canonical.
    pub(super) roots: Vec<PathBuf>,
    /// Every file of every copy, entries included.
    pub(super) files: Vec<PathBuf>,
    /// The entry each row of a workload with a collection or a project
    /// runs, by workload and runtime name, for a workload of a script.
    pub(super) entries: BTreeMap<(String, String), PathBuf>,
    /// The copy's root each row of a workload of args runs from, by
    /// workload and runtime name.
    pub(super) dirs: BTreeMap<(String, String), PathBuf>,
    /// Each package copied into a collection's or a project's
    /// `node_modules`, as `name@version` ([`installed_as`]).
    pub(super) packages: BTreeSet<String>,
}

/// The package `name` copied from `from`, as `name@version` by the version
/// its `package.json` names, or `name` alone when it names none or can't be
/// read.
fn installed_as(name: &str, from: &Path) -> String {
    let version = fs::read_to_string(from.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.get("version")?.as_str().map(str::to_owned));
    version.map_or_else(|| name.to_owned(), |version| format!("{name}@{version}"))
}

/// The copies one collection or project is made in: one per set of
/// packages its runtimes copy, each the packages resolved to the
/// directories they're copied from and the runtimes whose rows run in it.
type Variants<'a, 's> = Vec<(Vec<(&'a String, PathBuf)>, Vec<&'s str>)>;

/// The copies of a workload's collection or project for `runtimes`, which
/// copy `packages` (relative to `dir`): every package resolved first, so a
/// missing one fails before any write, then each runtime's set
/// ([`packages_for`]), runtimes copying the same set sharing a copy, in
/// the order of `runtimes`.
fn variants<'a, 's>(
    workload: &str,
    packages: &'a BTreeMap<String, PathBuf>,
    dir: &Path,
    runtimes: impl IntoIterator<Item = &'s Runtime>,
) -> Result<Variants<'a, 's>, BenchError> {
    let resolved = resolve_packages(workload, packages, dir)?;
    let mut variants: Variants<'a, 's> = Vec::new();
    for runtime in runtimes {
        let copied = packages_for(workload, &resolved, runtime)?;
        match variants.iter_mut().find(|(set, _)| *set == copied) {
            Some((_, names)) => names.push(&runtime.name),
            None => variants.push((copied, vec![&runtime.name])),
        }
    }
    Ok(variants)
}

/// `resolved`, the packages a workload copies, as `runtime`'s rows copy
/// them: each one inside its [`Runtime::packages_from`]'s `from` taken from
/// the same path inside its `to`, which must hold a directory there, or
/// else nothing, when the package is taken from `from` as for every other
/// runtime, since that install has none of its own.
fn packages_for<'a>(
    workload: &str,
    resolved: &[(&'a String, PathBuf)],
    runtime: &Runtime,
) -> Result<Vec<(&'a String, PathBuf)>, BenchError> {
    let Some(swap) = &runtime.packages_from else {
        return Ok(resolved.to_vec());
    };
    resolved
        .iter()
        .map(|(package, from)| {
            let Ok(inside) = from.strip_prefix(&swap.from) else {
                return Ok((*package, from.clone()));
            };
            let path = swap.to.join(inside);
            if fs::symlink_metadata(&path)
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            {
                return Ok((*package, from.clone()));
            }
            let missing = |source| BenchError::PackageMissing {
                workload: workload.to_owned(),
                package: (*package).clone(),
                path: path.clone(),
                source,
            };
            let swapped = path.canonicalize().map_err(missing)?;
            if !swapped.is_dir() {
                return Err(missing(io::Error::from(io::ErrorKind::NotADirectory)));
            }
            Ok((*package, swapped))
        })
        .collect()
}

/// The directory a variant's copy is written under: `work_dir` itself when
/// its collection or project has one copy, so a suite whose runtimes copy
/// the same packages writes where it always has, else `<work_dir>/<index>`,
/// each copy of it as deep as the others and, below ten, at a path as long,
/// since a runtime walks a module's path a component at a time.
fn variant_dir(work_dir: &Path, index: usize, count: usize) -> PathBuf {
    if count == 1 {
        work_dir.to_owned()
    } else {
        work_dir.join(index.to_string())
    }
}

/// `work_dir`, created and canonical, so the paths written are the paths
/// hashed and run.
fn canonical_work_dir(work_dir: &Path) -> Result<PathBuf, BenchError> {
    fs::create_dir_all(work_dir).map_err(|source| BenchError::Write {
        path: work_dir.to_owned(),
        source,
    })?;
    work_dir.canonicalize().map_err(|source| BenchError::Read {
        path: work_dir.to_owned(),
        source,
    })
}

/// Copies each collection the suite's workloads name from its pinned tree
/// into `<work_dir>/corpora/<collection>`, once per set of packages the
/// runtimes of its workloads copy ([`variants`], [`variant_dir`]), with the
/// `node_modules` its workloads name (relative to `dir`), and writes each of
/// its workloads' scripts (by their resolved paths in `scripts`) at each
/// copy's root under the script's own file name, refusing one the
/// collection already has; a workload of args runs from its root.
fn materialize_collections(
    suite: &Suite,
    corpora: Option<&Corpora>,
    dir: &Path,
    work_dir: &Path,
    scripts: &BTreeMap<&str, PathBuf>,
) -> Result<Copies, BenchError> {
    let mut copies = Copies::default();
    // each collection's copies, by name: each copy's root and the runtimes
    // whose rows run in it
    let mut made: BTreeMap<&str, Vec<(PathBuf, Vec<&str>)>> = BTreeMap::new();
    let mut entries: BTreeSet<PathBuf> = BTreeSet::new();
    let no_packages = BTreeMap::new();
    for workload in &suite.workloads {
        let Some(collection) = workload.collection.as_deref() else {
            continue;
        };
        // `Suite::validate` refuses this before any run gets here; kept as
        // the backstop, since the copy can't be made without a pin
        let Some((corpora, tree)) = corpora.and_then(|c| Some((c, c.collections.get(collection)?)))
        else {
            return Err(BenchError::SuiteInvalid(format!(
                "the workload `{}` names the collection `{collection}`, which `corpora.collections` doesn't pin",
                workload.name
            )));
        };
        if !made.contains_key(collection) {
            // every runtime of every workload naming the collection, each
            // of which runs in one of its copies
            let runtimes = suite.runtimes.iter().filter(|runtime| {
                suite.workloads.iter().any(|other| {
                    other.collection.as_deref() == Some(collection)
                        && other.runs_under(&runtime.name)
                })
            });
            // validation gives every workload naming the collection the
            // same `node_modules`
            let packages = workload
                .node_modules
                .as_ref()
                .map_or(&no_packages, |written| &written.packages);
            let variants = variants(&workload.name, packages, dir, runtimes)?;
            let work_dir = canonical_work_dir(work_dir)?;
            let count = variants.len();
            let mut roots = Vec::with_capacity(count);
            for (index, (packages, runtimes)) in variants.into_iter().enumerate() {
                // one segment per collection, short, since the kernel walks
                // a module's path a component at a time when the loader
                // opens it
                let root = variant_dir(&work_dir, index, count)
                    .join("corpora")
                    .join(collection);
                copies
                    .files
                    .extend(materialize(&corpora.path, tree, collection, &root)?);
                if let Some(written) = &workload.node_modules {
                    copies.files.extend(write_node_modules(
                        &workload.name,
                        &root,
                        written.stub_packages,
                        &packages,
                        &[],
                    )?);
                    copies
                        .packages
                        .extend(packages.iter().map(|(name, from)| installed_as(name, from)));
                }
                // validation gives every workload naming the collection the
                // same `git`
                if workload.git {
                    commit_copy(&root)?;
                }
                copies.roots.push(root.clone());
                roots.push((root, runtimes));
            }
            made.insert(collection, roots);
        }
        for (root, runtimes) in &made[collection] {
            let rows = runtimes
                .iter()
                .filter(|runtime| workload.runs_under(runtime))
                .map(|runtime| (workload.name.clone(), (*runtime).to_owned()));
            let Some(script) = &workload.script else {
                copies.dirs.extend(rows.map(|row| (row, root.clone())));
                continue;
            };
            // validation gives every collection workload's script a file name
            let file_name = script.file_name().unwrap_or_default();
            let entry = root.join(file_name);
            if entries.insert(entry.clone()) {
                if fs::symlink_metadata(&entry).is_ok() {
                    return Err(BenchError::EntryCollides {
                        workload: workload.name.clone(),
                        collection: collection.to_owned(),
                        entry: PathBuf::from(file_name),
                    });
                }
                fs::copy(&scripts[workload.name.as_str()], &entry).map_err(|source| {
                    BenchError::Write {
                        path: entry.clone(),
                        source,
                    }
                })?;
                copies.files.push(entry.clone());
            }
            copies.entries.extend(rows.map(|row| (row, entry.clone())));
        }
    }
    Ok(copies)
}

/// The date of a git copy's commit, 2000-01-01T00:00:00Z, which its files
/// are dated at too.
const COPY_DATE: &str = "2000-01-01T00:00:00Z";
/// [`COPY_DATE`] in seconds since the Unix epoch.
const COPY_DATE_SECS: u64 = 946_684_800;

/// Makes the copy at `root` a git repository of its own, its files committed
/// but its `node_modules`, which the repository's own exclude file ignores:
/// a fixed identity and date, no signing, no hooks, no template, and
/// neither the user's nor the system's git config nor any `GIT_*` variable
/// of the caller's, so the commit is the same on every machine.
///
/// The files are dated at the commit's date before git indexes them, so the
/// index is never racy. Git trusts an entry's cached stat only when the file
/// changed before the index was written, comparing whole seconds, and the
/// files and the index are written within moments: in the same second, every
/// entry is racy and every `git status` rehashes every file, rewriting the
/// index only where it can take `index.lock`, which a boxed run can't. A
/// copy made just before a second's turn would read clean and one made just
/// after would rehash, so a row that runs git would measure the clock.
fn commit_copy(root: &Path) -> Result<(), BenchError> {
    let run = |args: &[&str]| {
        // a caller's `GIT_DIR`, `GIT_INDEX_FILE`, or `GIT_AUTHOR_NAME` would
        // move the repository or the commit
        let mut command = git_command();
        command
            .arg("-C")
            .arg(root)
            .args([
                "-c",
                "user.name=gro_bench",
                "-c",
                "user.email=gro_bench@localhost",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", COPY_DATE)
            .env("GIT_COMMITTER_DATE", COPY_DATE)
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        let line = git_command_line(root, args);
        let status = command.status().map_err(|source| BenchError::Spawn {
            command: line.clone(),
            source,
        })?;
        if status.success() {
            Ok(())
        } else {
            Err(BenchError::CommandFailed {
                command: line,
                status,
            })
        }
    };
    let date = UNIX_EPOCH + Duration::from_secs(COPY_DATE_SECS);
    backdate_files(root, &root.join("node_modules"), date)?;
    // a template's hooks and files differ by machine, and with none there's
    // no `info/`
    run(&["init", "--quiet", "--template="])?;
    let info = root.join(".git/info");
    fs::create_dir_all(&info).map_err(|source| BenchError::Write {
        path: info.clone(),
        source,
    })?;
    let exclude = info.join("exclude");
    fs::write(&exclude, "/node_modules/\n").map_err(|source| BenchError::Write {
        path: exclude,
        source,
    })?;
    run(&["add", "--all"])?;
    run(&["commit", "--quiet", "--message", "the collection's copy"])
}

/// Sets the modification time of every regular file under `dir` to `date`,
/// skipping the directory `skip`.
fn backdate_files(dir: &Path, skip: &Path, date: SystemTime) -> Result<(), BenchError> {
    let read_error = |path: &Path| {
        let path = path.to_owned();
        move |source| BenchError::Read { path, source }
    };
    for entry in fs::read_dir(dir).map_err(read_error(dir))? {
        let entry = entry.map_err(read_error(dir))?;
        let path = entry.path();
        // `file_type` doesn't follow a symlink, so a link is never walked
        // or redated through
        let kind = entry.file_type().map_err(read_error(&path))?;
        if kind.is_dir() {
            if path != skip {
                backdate_files(&path, skip, date)?;
            }
        } else if kind.is_file() {
            fs::File::open(&path)
                .and_then(|file| file.set_modified(date))
                .map_err(|source| BenchError::Write {
                    path: path.clone(),
                    source,
                })?;
        }
    }
    Ok(())
}

/// Copies each workload's project into `<work_dir>/projects/<workload>`
/// ([`materialize_project`]), once per set of packages the runtimes it runs
/// under copy ([`variants`], [`variant_dir`]), committing each copy when the
/// workload names `git` ([`commit_copy`]), and adds the copies to `copies`.
fn materialize_projects(
    suite: &Suite,
    dir: &Path,
    work_dir: &Path,
    copies: &mut Copies,
) -> Result<(), BenchError> {
    for workload in &suite.workloads {
        let Some(project) = &workload.project else {
            continue;
        };
        let runtimes = suite
            .runtimes
            .iter()
            .filter(|runtime| workload.runs_under(&runtime.name));
        let variants = variants(&workload.name, &project.packages, dir, runtimes)?;
        let count = variants.len();
        for (index, (packages, runtimes)) in variants.into_iter().enumerate() {
            let copy = materialize_project(
                &workload.name,
                project,
                workload.script.as_deref(),
                dir,
                &variant_dir(work_dir, index, count),
                &packages,
            )?;
            if workload.git {
                commit_copy(&copy.root)?;
            }
            copies.files.extend(copy.files);
            copies.packages.extend(
                copy.packages
                    .iter()
                    .map(|(name, from)| installed_as(name, from)),
            );
            let rows = runtimes
                .into_iter()
                .map(|runtime| (workload.name.clone(), runtime.to_owned()));
            match copy.entry {
                Some(entry) => copies.entries.extend(rows.map(|row| (row, entry.clone()))),
                None => copies.dirs.extend(rows.map(|row| (row, copy.root.clone()))),
            }
            copies.roots.push(copy.root);
        }
    }
    Ok(())
}

/// Finds a file the suite names, canonicalized, relative to `dir`.
pub(super) fn resolve_file(dir: &Path, file: &Path) -> Result<PathBuf, BenchError> {
    let path = dir.join(file);
    path.canonicalize().map_err(|source| {
        if source.kind() == io::ErrorKind::NotFound {
            BenchError::SuiteFileMissing { path, source }
        } else {
            BenchError::Read { path, source }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::read_command;

    /// A row of a workload with a copy runs from its copy, found by its
    /// workload and runtime; one with no copy fails rather than run
    /// outside it, and a workload without a collection or a project has
    /// none to find.
    #[test]
    fn a_row_runs_only_from_its_own_copy() {
        let workload = |json: &str| -> Workload { serde_json::from_str(json).unwrap() };
        let script = workload(r#"{"name": "w", "script": "a.sh", "collection": "c"}"#);
        let args = workload(r#"{"name": "w", "args": [], "collection": "c"}"#);
        let plain = workload(r#"{"name": "w", "script": "a.sh"}"#);
        let mut copies = Copies::default();
        let key = ("w".to_owned(), "r".to_owned());
        copies
            .entries
            .insert(key.clone(), PathBuf::from("/copy/a.sh"));
        copies.dirs.insert(key, PathBuf::from("/copy"));
        assert_eq!(
            row_copy(&copies, &script, "r").unwrap(),
            Some(&PathBuf::from("/copy/a.sh"))
        );
        assert_eq!(
            row_copy(&copies, &args, "r").unwrap(),
            Some(&PathBuf::from("/copy"))
        );
        assert_eq!(row_copy(&copies, &plain, "other").unwrap(), None);
        for workload in [&script, &args] {
            let error = row_copy(&copies, workload, "other").unwrap_err();
            assert_eq!(
                error.to_string(),
                BenchError::SuiteInvalid(
                    "the workload `w` has no copy for its row under `other`".to_owned()
                )
                .to_string()
            );
        }
    }

    #[test]
    fn a_missing_suite_file_is_an_input_error() {
        let dir = std::env::temp_dir();
        let error = resolve_file(&dir, Path::new("gro_bench_no_such_file.js")).unwrap_err();
        assert!(
            matches!(error, BenchError::SuiteFileMissing { .. }),
            "{error:?}"
        );
        assert!(error.is_input_error());
        // an existing file resolves
        assert!(resolve_file(Path::new("."), Path::new("Cargo.toml")).is_ok());
    }

    /// A copy made a git repository commits every file but its
    /// `node_modules`, which it ignores, so its workspace reads clean.
    #[test]
    fn a_committed_copy_reads_clean_but_its_node_modules() {
        let root =
            std::env::temp_dir().join(format!("gro_bench_commit_copy_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("node_modules/a")).unwrap();
        fs::write(root.join("package.json"), "{}").unwrap();
        fs::write(root.join("src/a.ts"), "a").unwrap();
        fs::write(root.join("node_modules/a/package.json"), "{}").unwrap();
        commit_copy(&root).unwrap();
        let git = |args: &[&str]| {
            let output = read_command(&root, args).output().unwrap();
            String::from_utf8(output.stdout).unwrap()
        };
        let status = git(&["status", "--porcelain", "--untracked-files=all"]);
        let files = git(&["ls-files"]);
        let commit = git(&["log", "--format=%an %ae %aI %cn %ce %cI"]);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(status, "");
        assert_eq!(files, "package.json\nsrc/a.ts\n");
        assert_eq!(
            commit,
            "gro_bench gro_bench@localhost 2000-01-01T00:00:00Z gro_bench \
             gro_bench@localhost 2000-01-01T00:00:00Z\n"
        );
    }

    /// A committed copy's files are dated at the commit's date, a whole
    /// second and more before its index, so git trusts every entry's stat
    /// rather than rehashing the file; its `node_modules` keeps its own date.
    #[test]
    fn a_committed_copy_s_index_is_never_racy() {
        let root = std::env::temp_dir().join(format!("gro_bench_racy_copy_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::create_dir_all(root.join("node_modules/a")).unwrap();
        fs::write(root.join("package.json"), "{}").unwrap();
        fs::write(root.join("src/deep/a.ts"), "a").unwrap();
        fs::write(root.join("node_modules/a/package.json"), "{}").unwrap();
        commit_copy(&root).unwrap();
        let seconds = |path: &str| {
            fs::metadata(root.join(path))
                .unwrap()
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
        };
        let (package_json, deep, index, node_modules) = (
            seconds("package.json"),
            seconds("src/deep/a.ts"),
            seconds(".git/index"),
            seconds("node_modules/a/package.json"),
        );
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(package_json, COPY_DATE_SECS);
        assert_eq!(deep, COPY_DATE_SECS);
        assert!(index > COPY_DATE_SECS, "the index is dated {index}");
        assert!(
            node_modules > COPY_DATE_SECS,
            "node_modules is dated {node_modules}"
        );
    }
}
