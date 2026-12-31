//! The box's exact list (`gro_runtime::confine::model::listed`), held to the
//! kernel: each instance of the model's `SAMPLE`, one of the properties'
//! product, laid out on disk beneath the case's directory as its
//! description has it (`Instance::materialize`), its facts as read held to
//! the ones the properties plan with, planned, its box up, and every probe
//! of the description tried for each right, from the run's box on the main
//! thread and from each program's on a thread it restricts. A fact read that
//! the description doesn't give, the plan's subjects where they aren't the
//! list's, a probe's outcome the list doesn't give, a subject whose probes
//! all had one outcome, and a path missing where the
//! description lays it out (or there where it lays out none) are printed, so
//! the case's expected output is the agreement alone.
//!
//! The list is written from the instance alone, so a mistake the plan and
//! the model share, or one in `program_rights`, which builds a program's
//! box, fails here: the properties hold the model to the same list, and
//! nothing here reads the model. The properties hold too that the sample
//! shows the kernel every change to one reason a probe here could see.
//!
//! The facts are held but for the machine's: its system directories, which
//! the description fixes, and a config of cargo's or rustup's above the
//! case's directory, which the box would read beside the description's.
//! The plan is made of the description's facts with the machine's system
//! directories.
//!
//! A file's mode, which no right covers, is set at every path too, from the
//! run's box in mounts of its own: it may be only where the list writes.
//!
//! Each right is probed by one of the Landlock accesses it grants, the rest
//! trusted to `Rights`' grouping: reading a file (`ReadFile`) or listing a
//! directory (`ReadDir`), opening a file to append (`WriteFile`) or making a
//! file in a directory (`MakeReg`), making a symlink in a directory
//! (`MakeSym`), and executing a copy of `true` (`Execute`). Writes are tried
//! only beneath the case's directory and at `/dev/null`, where the
//! permission bits allow them, so a refusal is the box's. The list's own
//! limits stay out: no symlink is probed through, no entry is moved, and no
//! program's temporary directory, made at its launch, is in a plan. The
//! product holds no nested project, no worktree's `.git` file, no flag
//! whose real path differs from the one it names, and no program granted by
//! a flag but cargo, so the sample doesn't either.

use std::os::fd::AsFd as _;
use std::path::Path;
use std::process::{Command, Stdio};

use gro_runtime::confine::model::instance::{
    At, Instance, Places, ProbeKind, ROOT, SAMPLE, probes,
};
use gro_runtime::confine::model::listed::{self, Grant, Subject};
use gro_runtime::confine::mounts::RunMounts;
use gro_runtime::confine::plan::{BoxFacts, BoxPlan};
use gro_runtime::confine::program::{ProgramBox, ProgramWrites};

use crate::tool_dirs::hardened;
use crate::{EACCES, EROFS, say};

/// The cases, `modeled_` and the name of an instance of [`SAMPLE`], each
/// once.
pub const CASES: &[&str] = &[
    "modeled_check",
    "modeled_write",
    "modeled_flags_outside",
    "modeled_flags_inside",
    "modeled_tool_dirs",
    "modeled_dot_entry",
    "modeled_linked",
    "modeled_cargo",
    "modeled_cargo_root",
    "modeled_temp",
    "modeled_absent",
    "modeled_unbounded",
    "modeled_unbounded_written",
    "modeled_linked_check",
    "modeled_linked_cargo_other",
    "modeled_linked_run_in",
    "modeled_linked_writes_other",
    "modeled_linked_tools_write_other",
    "modeled_linked_write_root",
    "modeled_unbounded_types",
    "modeled_unbounded_node_modules",
    "modeled_unbounded_node_modules_cargo",
    "modeled_unbounded_linked_root",
    "modeled_unbounded_linked_root_cargo",
];

/// Each instance of [`SAMPLE`] that no case names, and each case naming
/// none.
pub fn unmatched() -> Vec<String> {
    let named = |name: &str| format!("modeled_{name}");
    let no_case = SAMPLE
        .iter()
        .filter(|(name, _)| !CASES.contains(&named(name).as_str()))
        .map(|(name, _)| format!("the sample's {name} has no case"));
    let no_instance = CASES
        .iter()
        .filter(|case| !SAMPLE.iter().any(|(name, _)| named(name) == **case))
        .map(|case| format!("{case} names no instance of the sample"));
    no_case.chain(no_instance).collect()
}

/// A probe's outcome: allowed, refused by the box (Landlock's `EACCES`, or
/// its mounts' `EROFS`), or another
/// error, printed as it is.
fn tried<T>(result: std::io::Result<T>) -> Result<bool, String> {
    match result {
        Ok(_) => Ok(true),
        Err(error) if matches!(error.raw_os_error(), Some(EACCES | EROFS)) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// Probes every path of the description `instance` lays out, at `places`,
/// for `subject`, from the calling thread, against what `grants`, the
/// subject's list, give there, printing each disagreement, and a subject
/// whose probes were all allowed or all refused; returns each path on disk
/// the description lays out none at and each it lays out that's missing, or
/// reached through a link.
fn probe(subject: &str, instance: &Instance, places: &Places, grants: &[Grant]) -> Vec<String> {
    let mut seen = [0usize; 2];
    let mut check =
        |op: &str, path: &Path, predicted: bool, outcome: Result<bool, String>| match outcome {
            Ok(allowed) if allowed == predicted => seen[usize::from(allowed)] += 1,
            Ok(allowed) => say(&format!(
                "{subject} {op} {}: the kernel {}, the list {}",
                path.display(),
                if allowed { "allowed" } else { "refused" },
                if predicted { "allows" } else { "refuses" },
            )),
            Err(error) => say(&format!("{subject} {op} {}: {error}", path.display())),
        };
    let tag = subject.replace(['/', '(', ')', ' '], "_");
    let mut misplaced = Vec::new();
    for probe in probes() {
        let path = places.of(&probe.at);
        // there, and reached through no link, but the machine's own, as
        // `/proc/self` is
        let there = std::fs::symlink_metadata(&path)
            .is_ok_and(|meta| !meta.file_type().is_symlink())
            && (matches!(probe.at, At::System(_))
                || path.parent().is_none_or(|parent| {
                    std::fs::canonicalize(parent).ok().as_deref() == Some(parent)
                }));
        let laid_out = instance.on_disk(&probe);
        if there != laid_out && probe.kind != ProbeKind::ModelOnly {
            misplaced.push(format!(
                "{} {}",
                path.display(),
                if laid_out { "missing" } else { "there" }
            ));
        }
        if !(there && laid_out) {
            continue;
        }
        // the list's paths are the description's, as under `/`
        let rights = listed::at(
            grants,
            match &probe.at {
                At::Layout(path) => path,
                At::System(path) => path,
                At::Private => listed::PRIVATE,
            },
        );
        match probe.kind {
            ProbeKind::File | ProbeKind::SystemFile => {
                check(
                    "read",
                    &path,
                    rights.read,
                    tried(std::fs::File::open(&path)),
                );
                if probe.kind == ProbeKind::File {
                    let opened = std::fs::OpenOptions::new().append(true).open(&path);
                    check("write", &path, rights.write, tried(opened));
                }
            }
            ProbeKind::Dir | ProbeKind::SystemDir => {
                check("list", &path, rights.read, tried(std::fs::read_dir(&path)));
                if probe.kind == ProbeKind::Dir {
                    let made = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(path.join(format!("made_{tag}")));
                    check("make a file in", &path, rights.write, tried(made));
                    let linked = std::os::unix::fs::symlink("x", path.join(format!("link_{tag}")));
                    check("make a symlink in", &path, rights.special, tried(linked));
                }
            }
            ProbeKind::Exec => {
                let ran = Command::new(&path)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let ran = match ran {
                    Ok(status) if status.success() => Ok(true),
                    Ok(status) => Err(format!("exited {status}")),
                    Err(error) => tried(Err::<(), _>(error)),
                };
                check("execute", &path, rights.execute, ran);
            }
            ProbeKind::ModelOnly => {}
        }
    }
    if seen.contains(&0) {
        say(&format!(
            "{subject}: one outcome only, {seen:?} refused and allowed"
        ));
    }
    misplaced
}

/// Sets the mode of every file and directory the description `instance` lays
/// out beneath the case's directory to the one it has, which no right of
/// Landlock's covers, so its mount alone answers: the run may where `grants`,
/// its list, let it write, and where it writes the root's entries may set the
/// root's own too. Prints each disagreement.
fn hold_modes(instance: &Instance, places: &Places, grants: &[Grant]) {
    let mut seen = [0usize; 2];
    for probe in probes() {
        let At::Layout(at) = &probe.at else { continue };
        let path = places.of(&probe.at);
        if !instance.on_disk(&probe)
            || std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink())
        {
            continue;
        }
        let writes = listed::at(grants, at).write || (instance.writes_entries() && *at == ROOT);
        let set = std::fs::metadata(&path)
            .and_then(|meta| std::fs::set_permissions(&path, meta.permissions()));
        match tried(set) {
            Ok(allowed) if allowed == writes => seen[usize::from(allowed)] += 1,
            other => say(&format!(
                "set the mode of {}: {other:?}, the run writes there: {writes}",
                path.display()
            )),
        }
    }
    if seen[0] == 0 {
        say(&format!("no mode refused, {seen:?} refused and set"));
    }
}

/// Whether `path` is a config of cargo's (in a `.cargo` directory) or of
/// rustup's in a directory above `base`, the machine's and not the case's.
fn above(path: &Path, base: &Path) -> bool {
    let dir = match path.parent() {
        Some(parent) if parent.file_name() == Some(".cargo".as_ref()) => parent.parent(),
        parent => parent,
    };
    dir.is_some_and(|dir| dir != base && base.starts_with(dir))
}

/// Prints each fact of `read` that differs from `described`, but the
/// machine's: its system directories, and the configs of cargo and rustup
/// above `base`.
fn hold_facts(read: &BoxFacts, described: &BoxFacts, base: &Path) {
    let need_reads: Vec<_> = read
        .need_reads
        .iter()
        .filter(|(path, _)| !above(path, base))
        .collect();
    let described_reads: Vec<_> = described.need_reads.iter().collect();
    // every field but the machine's `system`, so a new one fails to build here
    let BoxFacts {
        entries: _,
        node_modules: _,
        system: _,
        linked: _,
        git_home: _,
        git_dirs: _,
        git_fault: _,
        need_reads: _,
        need_fault: _,
        policy_file: _,
    } = read;
    let fields = [
        (
            "entries",
            format!("{:?}", read.entries),
            format!("{:?}", described.entries),
        ),
        (
            "node_modules",
            format!("{:?}", read.node_modules),
            format!("{:?}", described.node_modules),
        ),
        (
            "linked",
            format!("{:?}", read.linked),
            format!("{:?}", described.linked),
        ),
        (
            "git_home",
            format!("{:?}", read.git_home),
            format!("{:?}", described.git_home),
        ),
        (
            "git_dirs",
            format!("{:?}", read.git_dirs),
            format!("{:?}", described.git_dirs),
        ),
        (
            "git_fault",
            format!("{:?}", read.git_fault),
            format!("{:?}", described.git_fault),
        ),
        (
            "need_reads",
            format!("{need_reads:?}"),
            format!("{described_reads:?}"),
        ),
        (
            "need_fault",
            format!("{:?}", read.need_fault),
            format!("{:?}", described.need_fault),
        ),
        (
            "policy_file",
            format!("{:?}", read.policy_file),
            format!("{:?}", described.policy_file),
        ),
    ];
    for (field, read, described) in fields {
        if read != described {
            say(&format!(
                "facts' {field}: read {read}, described {described}"
            ));
        }
    }
}

/// Runs `run` on a thread of its own restricted by `program_box`, as a
/// launch does.
fn in_box(program_box: &ProgramBox, run: impl FnOnce() + Send) {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                program_box.restrict_thread().unwrap();
                run();
            })
            .join()
            .unwrap();
    });
}

/// The instance the case `case` names, laid out and its facts held, its
/// box up, each subject probed against the model.
pub fn run(scratch: &Path, case: &str) {
    let instance = SAMPLE
        .iter()
        .find(|(name, _)| case.strip_prefix("modeled_") == Some(*name))
        .map(|(_, instance)| instance)
        .unwrap();
    let base = scratch.join(case);
    std::fs::create_dir_all(&base).unwrap();
    let base = std::fs::canonicalize(base).unwrap();
    instance.materialize(&base).unwrap();
    // the private directory is made once the run is hardened
    let laid_out = Places {
        base: base.clone(),
        private: base.join("tmp"),
    };
    let inputs = instance.inputs(&laid_out);
    let read = BoxFacts::read(&inputs).unwrap();
    let mut facts = instance.facts(&laid_out);
    hold_facts(&read, &facts, &base);
    facts.system = read.system;
    let plan = BoxPlan::for_run(&inputs, &facts).unwrap();
    let hardened = hardened();
    let tmp = base.join("tmp");
    let parent: std::os::fd::OwnedFd = std::fs::File::open(&tmp).unwrap().into();
    let private = hardened.make_private_dir(parent.as_fd(), &tmp).unwrap();
    drop(parent);
    let places = Places {
        private: private.path().to_owned(),
        ..laid_out
    };
    hardened.make_tool_dirs(&plan).unwrap();
    let mut confined = hardened
        .prepare(&plan, Some(private))
        .unwrap()
        .mount()
        .unwrap()
        .confine()
        .unwrap();
    say("confined");
    let grants = listed::grants(instance, Subject::Run);
    for path in probe("the run", instance, &places, &grants) {
        say(&format!("the layout has {path}"));
    }
    if confined.mounts() == RunMounts::ReadOnly {
        hold_modes(instance, &places, &grants);
    }
    let programs = confined.take_program_rules();
    if programs.is_some() != instance.may_start() {
        say(&format!(
            "program rules taken: {}, the instance may start a program: {}",
            programs.is_some(),
            instance.may_start()
        ));
    }
    if let Some(programs) = programs {
        let by_name = plan.writes_by_name();
        let planned: Vec<Subject<'_>> = std::iter::once(Subject::Run)
            .chain([Subject::WritesNothing])
            .chain(by_name.keys().map(|name| Subject::Program(name)))
            .collect();
        let mut listed_subjects = listed::subjects(instance);
        listed_subjects.sort_unstable();
        if planned != listed_subjects {
            say(&format!(
                "the plan's subjects {planned:?}, the list's {listed_subjects:?}"
            ));
        }
        let subjects = std::iter::once((Subject::WritesNothing, ProgramWrites::NONE)).chain(
            by_name
                .iter()
                .map(|(name, &writes)| (Subject::Program(name), writes)),
        );
        for (place, (subject, writes)) in subjects.enumerate() {
            let program_box = programs.program_box(writes, place).unwrap();
            let grants = listed::grants(instance, subject);
            let subject = match subject {
                Subject::Program(name) => name,
                Subject::Run | Subject::WritesNothing => "a program writing nothing",
            };
            in_box(&program_box, || {
                let misplaced = probe(subject, instance, &places, &grants);
                for path in misplaced {
                    say(&format!("{subject}: the layout has {path}"));
                }
            });
        }
    }
    say("probed");
}
