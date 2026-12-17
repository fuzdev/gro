//! The model the plan's properties stand on (`gro_runtime::confine::model`),
//! held to the kernel: each instance of the model's `SAMPLE`, one of the
//! properties' product, laid out on disk beneath the case's directory as
//! its description has it (`Instance::materialize`), its facts as read
//! held to the ones the properties plan with, planned, its box up, and
//! every probe of the description tried for each right, from the run's box
//! on the main thread and from each program's on a thread it restricts. A
//! fact read that the description doesn't give, a probe's outcome the model
//! doesn't predict, a subject whose probes all had one outcome, and a path
//! missing where the description lays it out (or there where it lays out
//! none) are printed, so the case's expected output is the agreement alone.
//!
//! The facts are held but for the machine's: its system directories, which
//! the description fixes, and a config of cargo's or rustup's above the
//! case's directory, which the box would read beside the description's.
//! The plan is made of the description's facts with the machine's system
//! directories.
//!
//! Each right is probed by one of the Landlock accesses it grants, the rest
//! trusted to `Rights`' grouping: reading a file (`ReadFile`) or listing a
//! directory (`ReadDir`), opening a file to append (`WriteFile`) or making a
//! file in a directory (`MakeReg`), making a symlink in a directory
//! (`MakeSym`), and executing a copy of `true` (`Execute`). Writes are tried
//! only beneath the case's directory and at `/dev/null`, where the
//! permission bits allow them, so a refusal is the box's. A program's rights
//! come from the `program_rights` its box is built with, so for programs
//! this holds how rules are installed and joined, not that derivation. The
//! model's own limits stay out: no symlink is probed through, no entry is
//! moved, and no program's temporary directory, made at its launch, is in a
//! plan. The product holds no nested project, no worktree's `.git` file, no
//! flag whose real path differs from the one it names, and no program
//! granted by a flag but cargo, so the sample doesn't either.

use std::os::fd::AsFd as _;
use std::path::Path;
use std::process::{Command, Stdio};

use gro_runtime::confine::model::Model;
use gro_runtime::confine::model::instance::{Instance, Places, ProbeKind, SAMPLE, probes};
use gro_runtime::confine::plan::{BoxFacts, BoxPlan};
use gro_runtime::confine::program::{ProgramBox, ProgramWrites};
use gro_runtime::confine::rules::Rights;

use crate::tool_dirs::hardened;
use crate::{EACCES, say};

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

/// A probe's outcome: allowed, refused by the box (`EACCES`), or another
/// error, printed as it is.
fn tried<T>(result: std::io::Result<T>) -> Result<bool, String> {
    match result {
        Ok(_) => Ok(true),
        Err(error) if error.raw_os_error() == Some(EACCES) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// Probes every path of the description `instance` lays out, at `places`,
/// for `subject`, from the calling thread, against what `model` predicts
/// there, printing each disagreement, and a subject whose probes were all
/// allowed or all refused; returns each path on disk the description lays
/// out none at and each it lays out that's missing, or reached through a
/// link.
fn probe(
    subject: &str,
    instance: &Instance,
    places: &Places,
    model: &dyn Fn(&Path) -> Rights,
) -> Vec<String> {
    let mut seen = [0usize; 2];
    let mut check =
        |op: &str, path: &Path, predicted: bool, outcome: Result<bool, String>| match outcome {
            Ok(allowed) if allowed == predicted => seen[usize::from(allowed)] += 1,
            Ok(allowed) => say(&format!(
                "{subject} {op} {}: the kernel {}, the model {}",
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
        // there, and reached through no link
        let there = std::fs::symlink_metadata(&path)
            .is_ok_and(|meta| !meta.file_type().is_symlink())
            && path
                .parent()
                .is_none_or(|parent| std::fs::canonicalize(parent).ok().as_deref() == Some(parent));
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
        let rights = model(&path);
        match probe.kind {
            ProbeKind::File | ProbeKind::SystemFile => {
                check(
                    "read",
                    &path,
                    rights.reads(),
                    tried(std::fs::File::open(&path)),
                );
                if probe.kind == ProbeKind::File {
                    let opened = std::fs::OpenOptions::new().append(true).open(&path);
                    check("write", &path, rights.writes(), tried(opened));
                }
            }
            ProbeKind::Dir | ProbeKind::SystemDir => {
                check(
                    "list",
                    &path,
                    rights.reads(),
                    tried(std::fs::read_dir(&path)),
                );
                if probe.kind == ProbeKind::Dir {
                    let made = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(path.join(format!("made_{tag}")));
                    check("make a file in", &path, rights.writes(), tried(made));
                    let linked = std::os::unix::fs::symlink("x", path.join(format!("link_{tag}")));
                    check(
                        "make a symlink in",
                        &path,
                        rights.writes_special(),
                        tried(linked),
                    );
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
                check("execute", &path, rights.executes(), ran);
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
    let model = Model::of(&plan, &places.private);
    let mut confined = hardened
        .prepare(&plan, Some(private))
        .unwrap()
        .confine()
        .unwrap();
    say("confined");
    for path in probe("the run", instance, &places, &|path| model.run(path)) {
        say(&format!("the layout has {path}"));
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
        let subjects =
            std::iter::once(("a program writing nothing".to_owned(), ProgramWrites::NONE))
                .chain(plan.writes_by_name());
        for (place, (subject, writes)) in subjects.enumerate() {
            let program_box = programs.program_box(writes, place).unwrap();
            in_box(&program_box, || {
                let misplaced = probe(&subject, instance, &places, &|path| {
                    model.program(writes, path)
                });
                for path in misplaced {
                    say(&format!("{subject}: the layout has {path}"));
                }
            });
        }
    }
    say("probed");
}
