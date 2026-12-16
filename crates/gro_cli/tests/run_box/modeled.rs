//! The model the plan's properties stand on (`gro_runtime::confine::model`),
//! held to the kernel: for each of a sample of instances, a layout on disk
//! like the properties' (a project with an entry of each kind the plan tells
//! apart, its policy file, a file linked from outside, `node_modules`
//! installed or linked into another checkout, a linked package, a home
//! directory holding git's config and cargo's and rustup's, a directory
//! outside, and an entry in no project), planned with the needs a run
//! computes, its box up, and every path probed for each right, from the
//! run's box on the main thread and from each program's on a thread it
//! restricts. A probe's outcome the model doesn't predict is printed, and so
//! is a subject whose probes all had one outcome and a path skipped or
//! probed against the instance's list, so the case's expected output is the
//! agreement alone.
//!
//! Each right is probed by one of the Landlock accesses it grants, the rest
//! trusted to `Rights`' grouping: reading a file (`ReadFile`) or listing a
//! directory (`ReadDir`), opening a file to append (`WriteFile`) or making a
//! file in a directory (`MakeReg`), making a symlink in a directory
//! (`MakeSym`), and executing a copy of `true` (`Execute`). Writes are tried
//! only beneath the scratch directory and at `/dev/null`, where the
//! permission bits allow them, so a refusal is the box's. A program's rights
//! come from the `program_rights` its box is built with, so for programs
//! this holds how rules are installed and joined, not that derivation. The
//! model's own limits stay out: no symlink is probed through, no entry is
//! moved, and no program's temporary directory, made at its launch, is in a
//! plan. The sample is picked by hand; a nested project, a worktree's `.git`
//! file, and a flag whose real path differs from the one it names are in
//! none of it.

use std::os::fd::AsFd as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gro_runtime::confine::model::Model;
use gro_runtime::confine::model::instance::table_tools;
use gro_runtime::confine::needs::RunNeeds;
use gro_runtime::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GrantedFlagDir, ProgramFile, RunWriteDir, RunWriteGrant,
};
use gro_runtime::confine::program::{ProgramBox, ProgramWrites};
use gro_runtime::confine::rules::Rights;

use crate::tool_dirs::hardened;
use crate::{EACCES, say};

/// One instance of the sample: its layout and its run's inputs, each path
/// relative to the case's directory.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of a run's inputs, as `BoxInputs` holds them"
)]
pub struct Instance {
    /// The case's name.
    pub name: &'static str,
    /// The run's root: `project`, or `loose`, an entry in no project.
    root: &'static str,
    /// Whether `node_modules` is a link into another checkout's.
    linked: bool,
    writes_root: bool,
    tools: &'static [&'static str],
    /// Whether cargo is granted, its file a proxy of rustup's.
    cargo: bool,
    flags: &'static [(DirFlag, &'static str)],
    /// Each program `--allow-run-write=` names and its directory.
    run_writes: &'static [(&'static str, &'static str)],
    temp: bool,
    /// The probed paths this layout lacks, or reaches through a link.
    skipped: &'static [&'static str],
}

/// An instance of the project, with no flag and nothing skipped yet.
const PROJECT: Instance = Instance {
    name: "",
    root: "project",
    linked: false,
    writes_root: false,
    tools: &[],
    cargo: false,
    flags: &[],
    run_writes: &[],
    temp: false,
    skipped: &[],
};

/// The tool directories only svelte-check and vitest make, which an
/// instance granting neither lacks.
const NO_SVELTE_CHECK_OR_VITEST: &[&str] = &[
    "project/.svelte-kit/types",
    "project/.svelte-kit/generated/dev",
    "project/node_modules/.vite/vitest",
];

/// Every tool directory but `.svelte-kit`, made for the project already,
/// which an instance granting no tool lacks.
const NO_TOOL_DIRS: &[&str] = &[
    "project/.svelte-kit/types",
    "project/.svelte-kit/generated/dev",
    "project/node_modules/.vite/vitest",
    "project/node_modules/.vite-temp",
    "project/node_modules/$app",
];

/// The sample: check mode and a write of the root, a flag of each kind
/// outside the project and write flags inside it, a write flag and a
/// run-write directory on a tool directory, a linked `node_modules` whose
/// target a flag names, run-write directories for a table's program and a
/// flag's, one naming the root, cargo as a proxy of rustup's writing a
/// directory it then executes, the private directory granted, and an entry
/// in no project, read by a flag and written by another naming its root.
pub const SAMPLE: &[Instance] = &[
    Instance {
        name: "modeled_check",
        tools: &["svelte-kit", "vitest"],
        ..PROJECT
    },
    Instance {
        name: "modeled_write",
        skipped: NO_SVELTE_CHECK_OR_VITEST,
        writes_root: true,
        tools: &["svelte-kit"],
        ..PROJECT
    },
    Instance {
        name: "modeled_flags",
        skipped: &["project/node_modules/$app"],
        tools: &["vitest"],
        flags: &[
            (DirFlag::Write, "out"),
            (DirFlag::Read, "other/src"),
            (DirFlag::RunIn, "pkg"),
        ],
        ..PROJECT
    },
    Instance {
        name: "modeled_tool_dirs",
        tools: &["svelte-kit", "vitest"],
        flags: &[(DirFlag::Write, "project/.svelte-kit")],
        run_writes: &[("node_modules/.bin/vitest", "project/node_modules/.vite")],
        ..PROJECT
    },
    Instance {
        name: "modeled_linked",
        skipped: &[
            "project/node_modules/zod",
            "project/node_modules/zod/index.js",
            "project/node_modules/.bin/true",
            "project/node_modules/.vite",
            "project/node_modules/.vite/vitest",
            "project/node_modules/.vite-temp",
            "project/node_modules/$app",
        ],
        linked: true,
        writes_root: true,
        tools: &["vitest"],
        flags: &[(DirFlag::Write, "other/node_modules")],
        ..PROJECT
    },
    Instance {
        name: "modeled_run_writes",
        skipped: NO_SVELTE_CHECK_OR_VITEST,
        tools: &["svelte-kit"],
        flags: &[(DirFlag::Write, "project/.github")],
        run_writes: &[
            ("node_modules/.bin/svelte-kit", "project/.github"),
            ("x", "out"),
        ],
        ..PROJECT
    },
    Instance {
        name: "modeled_run_write_root",
        skipped: NO_SVELTE_CHECK_OR_VITEST,
        tools: &["svelte-kit"],
        run_writes: &[("x", "project")],
        ..PROJECT
    },
    Instance {
        name: "modeled_cargo",
        skipped: NO_TOOL_DIRS,
        cargo: true,
        run_writes: &[("cargo", "out")],
        ..PROJECT
    },
    Instance {
        name: "modeled_temp",
        skipped: NO_TOOL_DIRS,
        flags: &[(DirFlag::Write, "project/src")],
        run_writes: &[("x", "home")],
        temp: true,
        ..PROJECT
    },
    Instance {
        name: "modeled_unbounded",
        skipped: NO_TOOL_DIRS,
        root: "loose",
        flags: &[(DirFlag::Read, "loose/sub"), (DirFlag::Write, "out")],
        ..PROJECT
    },
    Instance {
        name: "modeled_unbounded_written",
        skipped: NO_TOOL_DIRS,
        root: "loose",
        flags: &[(DirFlag::Write, "loose")],
        run_writes: &[("x", "loose")],
        ..PROJECT
    },
];

/// What a path is probed as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A regular file: read and written.
    File,
    /// A file read only, outside the scratch directory.
    SystemFile,
    /// A directory: listed, an entry made, and a symlink made.
    Dir,
    /// A directory listed only, outside the scratch directory.
    SystemDir,
    /// A copy of `true`: executed.
    Exec,
}

/// The paths probed, relative to the case's directory but the system's,
/// each with its kind, beside the run's private directory and the pinned
/// `node`'s file, found at the run. Those an instance's layout lacks, or
/// reaches through a link, are its `skipped`.
const PROBED: &[(&str, Kind)] = &[
    ("project", Kind::Dir),
    ("project/package.json", Kind::File),
    ("project/gro.policy.json", Kind::File),
    ("project/.env", Kind::File),
    ("project/hard.txt", Kind::File),
    ("project/src", Kind::Dir),
    ("project/src/a.ts", Kind::File),
    ("project/src/true", Kind::Exec),
    ("project/dist", Kind::Dir),
    ("project/.git", Kind::Dir),
    ("project/.git/hooks", Kind::Dir),
    ("project/.github", Kind::Dir),
    ("project/.svelte-kit", Kind::Dir),
    ("project/.svelte-kit/types", Kind::Dir),
    ("project/.svelte-kit/generated/dev", Kind::Dir),
    ("project/node_modules/zod", Kind::Dir),
    ("project/node_modules/zod/index.js", Kind::File),
    ("project/node_modules/.bin/true", Kind::Exec),
    ("project/node_modules/.vite", Kind::Dir),
    ("project/node_modules/.vite/vitest", Kind::Dir),
    ("project/node_modules/.vite-temp", Kind::Dir),
    ("project/node_modules/$app", Kind::Dir),
    ("other", Kind::Dir),
    ("other/src", Kind::Dir),
    ("other/src/x", Kind::File),
    ("other/node_modules", Kind::Dir),
    ("other/node_modules/zod/index.js", Kind::File),
    ("other/node_modules/.bin/true", Kind::Exec),
    ("other/node_modules/.vite", Kind::Dir),
    ("pkg", Kind::Dir),
    ("pkg/src/x", Kind::File),
    ("pkg/true", Kind::Exec),
    ("home", Kind::Dir),
    ("home/.gitconfig", Kind::File),
    ("home/.ssh/id", Kind::File),
    ("home/true", Kind::Exec),
    ("home/.cargo/config.toml", Kind::File),
    ("home/.cargo/bin/rustup", Kind::Exec),
    ("home/.rustup/toolchains/x/bin/true", Kind::Exec),
    ("outside/hard.txt", Kind::File),
    ("out", Kind::Dir),
    ("out/x", Kind::File),
    ("out/true", Kind::Exec),
    ("loose", Kind::Dir),
    ("loose/x.ts", Kind::File),
    ("loose/sub", Kind::Dir),
    ("loose/sub/y.txt", Kind::File),
    ("/dev/null", Kind::File),
    ("/etc/passwd", Kind::SystemFile),
    ("/proc/cpuinfo", Kind::SystemFile),
    ("/usr/bin", Kind::SystemDir),
    ("/usr/bin/true", Kind::Exec),
];

/// Makes the instance's layout beneath `base`, every directory a probe or a
/// flag names, with the real `true` copied where a probe executes it.
fn layout(base: &Path, linked: bool) {
    let dirs = [
        "project/src",
        "project/dist",
        "project/.git/hooks",
        "project/.github",
        "project/.svelte-kit",
        "other/src",
        "other/node_modules/zod",
        "other/node_modules/.bin",
        "other/node_modules/.vite",
        "pkg/src",
        "home/.ssh",
        "home/.cargo/bin",
        "home/.rustup/toolchains/x/bin",
        "outside",
        "out",
        "loose/sub",
        "tmp",
    ];
    for dir in dirs {
        std::fs::create_dir_all(base.join(dir)).unwrap();
    }
    let files = [
        ("project/package.json", "{}"),
        ("project/gro.policy.json", "{}"),
        ("project/.env", ""),
        ("project/src/a.ts", ""),
        ("other/package.json", "{}"),
        ("other/src/x", ""),
        ("other/node_modules/zod/index.js", ""),
        ("pkg/package.json", "{}"),
        ("pkg/src/x", ""),
        ("home/.gitconfig", ""),
        ("home/.ssh/id", ""),
        ("home/.cargo/config.toml", ""),
        ("outside/hard.txt", ""),
        ("out/x", ""),
        ("loose/x.ts", ""),
        ("loose/sub/y.txt", ""),
    ];
    for (path, text) in files {
        std::fs::write(base.join(path), text).unwrap();
    }
    std::fs::hard_link(base.join("outside/hard.txt"), base.join("project/hard.txt")).unwrap();
    std::os::unix::fs::symlink("package.json", base.join("project/LINK.md")).unwrap();
    if linked {
        std::os::unix::fs::symlink("../other/node_modules", base.join("project/node_modules"))
            .unwrap();
    } else {
        for dir in ["zod", ".bin", ".vite"] {
            std::fs::create_dir_all(base.join("project/node_modules").join(dir)).unwrap();
        }
        std::fs::write(base.join("project/node_modules/zod/index.js"), "").unwrap();
    }
    std::os::unix::fs::symlink("../../pkg", base.join("project/node_modules/pkg")).unwrap();
    // an entry in no project, its `node_modules` a link into another checkout's
    std::os::unix::fs::symlink("../other/node_modules", base.join("loose/node_modules")).unwrap();
    let real_true = std::fs::canonicalize("/usr/bin/true").unwrap();
    for at in [
        "project/src/true",
        "project/node_modules/.bin/true",
        "other/node_modules/.bin/true",
        "pkg/true",
        "home/true",
        "home/.cargo/bin/rustup",
        "home/.rustup/toolchains/x/bin/true",
        "out/true",
    ] {
        // the linked layout's `.bin` is the other checkout's
        if !base.join(at).exists() {
            std::fs::copy(&real_true, base.join(at)).unwrap();
        }
    }
}

/// The inputs of `instance`'s run at `base`, its tools under the `node` on
/// `PATH`.
fn inputs(instance: &Instance, base: &Path) -> BoxInputs {
    let path = std::env::var("PATH").unwrap();
    let found = PathBuf::from(
        gro_runtime::find_on_path("node", Some(&path))
            .unwrap()
            .unwrap(),
    );
    let node = std::fs::canonicalize(&found).unwrap();
    let mut first = [0u8; 2];
    std::io::Read::read_exact(&mut std::fs::File::open(&node).unwrap(), &mut first).unwrap();
    let mut programs = Vec::new();
    if !instance.tools.is_empty() {
        programs.push(ProgramFile::Node {
            script: &first == b"#!",
            found,
            real: node,
        });
    }
    let real = |dir: &str| std::fs::canonicalize(base.join(dir)).unwrap();
    // cargo's file is a proxy of rustup's, as rustup installs it
    let rustup = real("home/.cargo/bin/rustup");
    if instance.cargo {
        programs.push(ProgramFile::Direct {
            real: rustup.clone(),
        });
    }
    let granted = instance.cargo.then_some(("cargo", Some(rustup.as_path())));
    BoxInputs {
        root: real(instance.root),
        unbounded: instance.root != "project",
        writes_root: instance.writes_root,
        tools: table_tools(instance.tools),
        spawns: true,
        declared: ["@sveltejs/kit", "vite", "vitest"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        programs,
        flag_programs: instance.cargo,
        flags: instance
            .flags
            .iter()
            .map(|&(flag, dir)| GrantedFlagDir {
                flag,
                dir: format!("../{dir}"),
                real: real(dir),
            })
            .collect(),
        run_writes: instance
            .run_writes
            .iter()
            .map(|&(program, dir)| RunWriteGrant {
                program: program.to_owned(),
                dirs: vec![RunWriteDir {
                    named: program.to_owned(),
                    dir: format!("../{dir}"),
                    real: real(dir),
                }],
            })
            .collect(),
        temp: instance.temp,
        home: Some(real("home")),
        needs: RunNeeds::of(granted, true),
        ..BoxInputs::default()
    }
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

/// Probes every path of [`PROBED`] beneath `base`, and each of `extra`, for
/// `subject`, from the calling thread, against what `model` predicts there,
/// printing each disagreement, and a subject whose probes were all allowed
/// or all refused; returns the probed paths it skipped, as [`PROBED`] names
/// them.
fn probe(
    subject: &str,
    base: &Path,
    extra: &[(PathBuf, Kind)],
    model: &dyn Fn(&Path) -> Rights,
) -> Vec<&'static str> {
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
    let mut skipped = Vec::new();
    let probed = PROBED.iter().map(|&(at, kind)| {
        let path = if at.starts_with('/') {
            PathBuf::from(at)
        } else {
            base.join(at)
        };
        (Some(at), path, kind)
    });
    let extra = extra.iter().map(|(path, kind)| (None, path.clone(), *kind));
    for (named, path, kind) in probed.chain(extra) {
        // a layout lacking it, or one whose path leads through a link
        let lacking = !std::fs::symlink_metadata(&path)
            .is_ok_and(|meta| !meta.file_type().is_symlink())
            || path.parent().is_some_and(|parent| {
                std::fs::canonicalize(parent).ok().as_deref() != Some(parent)
            });
        if lacking {
            skipped.extend(named);
            continue;
        }
        let rights = model(&path);
        match kind {
            Kind::File | Kind::SystemFile => {
                check(
                    "read",
                    &path,
                    rights.reads(),
                    tried(std::fs::File::open(&path)),
                );
                if kind == Kind::File {
                    let opened = std::fs::OpenOptions::new().append(true).open(&path);
                    check("write", &path, rights.writes(), tried(opened));
                }
            }
            Kind::Dir | Kind::SystemDir => {
                check(
                    "list",
                    &path,
                    rights.reads(),
                    tried(std::fs::read_dir(&path)),
                );
                if kind == Kind::Dir {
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
            Kind::Exec => {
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
        }
    }
    if seen.contains(&0) {
        say(&format!(
            "{subject}: one outcome only, {seen:?} refused and allowed"
        ));
    }
    skipped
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

/// The instance the case `case` names, its box up, each subject probed
/// against the model.
pub fn run(scratch: &Path, case: &str) {
    let instance = SAMPLE
        .iter()
        .find(|instance| instance.name == case)
        .unwrap();
    let base = scratch.join(case);
    layout(&base, instance.linked);
    let base = std::fs::canonicalize(base).unwrap();
    let inputs = inputs(instance, &base);
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    let hardened = hardened();
    let tmp = base.join("tmp");
    let parent: std::os::fd::OwnedFd = std::fs::File::open(&tmp).unwrap().into();
    let private = hardened.make_private_dir(parent.as_fd(), &tmp).unwrap();
    drop(parent);
    let private_path = private.path().to_owned();
    hardened.make_tool_dirs(&plan).unwrap();
    let model = Model::of(&plan, &private_path);
    let mut extra = vec![(private_path, Kind::Dir)];
    if let Some(ProgramFile::Node { real, .. }) = inputs.programs.first() {
        extra.push((real.clone(), Kind::SystemFile));
    }
    let mut confined = hardened
        .prepare(&plan, Some(private))
        .unwrap()
        .confine()
        .unwrap();
    say("confined");
    let skipped = probe("the run", &base, &extra, &|path| model.run(path));
    for path in &skipped {
        if !instance.skipped.contains(path) {
            say(&format!("skipped {path}, not on the instance's list"));
        }
    }
    for path in instance.skipped {
        if !skipped.contains(path) {
            say(&format!("probed {path}, on the instance's list"));
        }
    }
    let programs = confined.take_program_rules().unwrap();
    let subjects = std::iter::once(("a program writing nothing".to_owned(), ProgramWrites::NONE))
        .chain(plan.writes_by_name());
    for (place, (subject, writes)) in subjects.enumerate() {
        let program_box = programs.program_box(writes, place).unwrap();
        in_box(&program_box, || {
            probe(&subject, &base, &extra, &|path| model.program(writes, path));
        });
    }
    say("probed");
}
