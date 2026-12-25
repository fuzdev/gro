//! The mounts' cases: a run that writes its project's entries, its mounts
//! made, then what each file's mode and times answer, by path and by a
//! descriptor, what a relative path writes, and the mounts themselves as
//! `/proc/self/mountinfo` lists them; the same in the host's mounts, where
//! nothing holds a mode; and what changes on disk between the rules and the
//! mounts, refused, and a filesystem mounted unbindable, cloned.

use std::fs::File;
use std::os::fd::AsFd as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gro_runtime::confine::mounts::{MountError, RunMounts};
use gro_runtime::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GrantedFlagDir, RuleSource,
};
use gro_runtime::confine::run::{RunClosed, RunNetworked, RunPrepared, probe_floor};
use gro_runtime::error_chain::with_causes;

use crate::{capabilities, network_line, outcome, program, say, setting};

/// The project each case lays out in a directory of its own, what lies
/// outside it, and the run's temporary directory.
fn lay_out(scratch: &Path, case: &str) -> PathBuf {
    let base = scratch.join(case);
    for dir in [
        "p/.git/hooks",
        "p/node_modules/x",
        "p/src/deep",
        "p/lib",
        "outside",
        "written",
        "tmp",
    ] {
        std::fs::create_dir_all(base.join(dir)).unwrap();
    }
    let base = std::fs::canonicalize(base).unwrap();
    for file in [
        "p/.env",
        "p/.git/config",
        "p/package.json",
        "p/src/a.ts",
        "p/lib/moved.ts",
        "outside/secret.txt",
        "written/w.txt",
    ] {
        std::fs::write(base.join(file), "{}").unwrap();
    }
    // a hard link's other name lies outside the project
    std::fs::hard_link(base.join("outside/secret.txt"), base.join("p/hard.txt")).unwrap();
    std::os::unix::fs::symlink("package.json", base.join("p/LINK.md")).unwrap();
    base
}

/// The plan of a run at `base`'s project that writes its entries, `.git/hooks`
/// and the `written` directory outside it, and a temporary directory of its
/// own.
fn plan(base: &Path) -> BoxPlan {
    let flag = |dir: &str| GrantedFlagDir {
        flag: DirFlag::Write,
        dir: base.join(dir).display().to_string(),
        real: base.join(dir),
    };
    let inputs = BoxInputs {
        root: base.join("p"),
        writes_root: true,
        flags: vec![flag("p/.git/hooks"), flag("written")],
        temp: true,
        ..BoxInputs::default()
    };
    BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap()
}

/// The run's steps up to its mounts, from [`plan`], for a run that starts a
/// program or, `alone`, one that starts none; and its private directory.
fn prepared(base: &Path, alone: bool) -> (RunPrepared, PathBuf) {
    let plan = plan(base);
    let closed = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
    let networked: RunNetworked = if alone {
        closed.host_network().unwrap()
    } else {
        closed.enter_network().unwrap()
    };
    say(&network_line(networked.network()));
    let hardened = networked.harden().unwrap();
    let parent: std::os::fd::OwnedFd = File::open(base.join("tmp")).unwrap().into();
    let private = hardened
        .make_private_dir(parent.as_fd(), &base.join("tmp"))
        .unwrap();
    let private_dir = private.path().to_owned();
    (hardened.prepare(&plan, Some(private)).unwrap(), private_dir)
}

/// Each mount beneath `base` that `listed`, `/proc/self/mountinfo`, holds,
/// `rw` or `ro` and its path, then the writable ones elsewhere, and how many
/// are shared, a slave, or unbindable.
fn say_mounts(listed: &str, base: &Path, private_dir: &Path) {
    let mut writable_elsewhere = Vec::new();
    let mut propagating = 0;
    for line in listed.lines() {
        let (fields, _) = line.split_once(" - ").unwrap();
        let fields: Vec<_> = fields.split(' ').collect();
        let (at, options) = (fields[4], fields[5]);
        propagating += usize::from(fields.len() > 6);
        let access = options.split(',').next().unwrap();
        let beneath = Path::new(at).strip_prefix(base).ok();
        if let Some(beneath) = beneath {
            let name = if Path::new(at) == private_dir {
                "the private directory".to_owned()
            } else {
                beneath.display().to_string()
            };
            say(&format!("mount: {access} {name}"));
        } else if access != "ro" {
            writable_elsewhere.push(at.to_owned());
        }
    }
    say(&format!("writable elsewhere: {writable_elsewhere:?}"));
    say(&format!("shared or slave: {propagating}"));
}

/// Sets `path`'s mode and times to the ones it has, by path and through a
/// descriptor open for reading, and the outcomes joined: one where they
/// agree.
fn touch(path: &Path) -> String {
    let mode =
        std::fs::metadata(path).and_then(|meta| std::fs::set_permissions(path, meta.permissions()));
    let mut outcomes = vec![outcome(mode)];
    // a file the box doesn't let it read opens to no descriptor
    if let Ok(file) = File::open(path) {
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        outcomes.push(outcome(file.set_modified(when)));
        outcomes.push(outcome(
            file.metadata()
                .and_then(|meta| file.set_permissions(meta.permissions())),
        ));
    }
    outcomes.dedup();
    outcomes.join(", ")
}

/// A case whose mounts are made: `mounts`, whose run may start a program,
/// `mounts_alone`, whose run starts none, and one for each way a host
/// refuses the namespaces, where the modes aren't held.
pub fn mounts(scratch: &Path, case: &str) {
    let base = lay_out(scratch, case);
    // the run starts in a directory it writes, on the mounts underneath
    std::env::set_current_dir(base.join("p/src")).unwrap();
    let (prepared, private_dir) = prepared(&base, case.starts_with("mounts_alone"));
    let mounted = prepared.mount().unwrap();
    say(&format!(
        "capabilities after the mounts: {}",
        capabilities()[..3]
            .iter()
            .all(|set| set == "0000000000000000")
    ));
    // as the box finds them
    let listed = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
    let nested = setting("/proc/sys/user/max_user_namespaces");
    let confined = mounted.confine().unwrap();
    if confined.mounts() == RunMounts::ReadOnly {
        say(&format!("nested user namespaces: {nested}"));
    }
    if case == "mounts" && confined.mounts() == RunMounts::ReadOnly {
        say_mounts(&listed, &base, &private_dir);
    }
    say(&format!(
        "mounts: {}",
        match confined.mounts() {
            RunMounts::ReadOnly => "read-only",
            RunMounts::Host => "the host's",
        }
    ));
    for path in [
        "outside/secret.txt",
        "outside",
        "p/.env",
        "p/.git",
        "p/.git/config",
        "p/node_modules/x",
        "p/hard.txt",
        "p",
        "p/package.json",
        "p/src",
        "p/src/a.ts",
        "p/.git/hooks",
        "written/w.txt",
    ] {
        say(&format!("touch {path}: {}", touch(&base.join(path))));
    }
    // through the clones, Landlock's rules let by what they name, by the
    // inodes their handles opened underneath
    say(&format!(
        "working directory: {}",
        std::env::current_dir()
            .unwrap()
            .strip_prefix(&base)
            .unwrap()
            .display()
    ));
    let write = |path: &Path| outcome(std::fs::write(path, ""));
    say(&format!(
        "write a relative path: {}",
        write(Path::new("deep/b.ts"))
    ));
    say(&format!(
        "write above a relative path: {}",
        write(Path::new("../package.json"))
    ));
    say(&format!(
        "write .git/hooks: {}",
        write(&base.join("p/.git/hooks/x"))
    ));
    say(&format!(
        "write what a flag names: {}",
        write(&base.join("written/x"))
    ));
    say(&format!(
        "write the private directory: {}",
        write(&private_dir.join("x"))
    ));
    say(&format!(
        "move between entries: {}",
        outcome(std::fs::rename(
            base.join("p/lib/moved.ts"),
            base.join("p/src/moved.ts")
        ))
    ));
    say(&format!("write .env: {}", write(&base.join("p/.env"))));
    if case == "mounts" {
        // a program changes a mode no more than the run does
        let chmod = |path: &str| {
            program(
                r#"chmod u+x "$1" 2>/dev/null"#,
                &[base.join(path).as_os_str()],
            )
        };
        say(&format!("a program's chmod of .env: {:?}", chmod("p/.env")));
        say(&format!(
            "a program's chmod of src/a.ts: {:?}",
            chmod("p/src/a.ts")
        ));
    }
}

/// A case that changes what the rules opened, or what a mount goes over,
/// after they opened: the mounts' step's outcome.
pub fn changed(scratch: &Path, case: &str) {
    let base = lay_out(scratch, case);
    let (prepared, _) = prepared(&base, false);
    let hooks = base.join("p/.git/hooks");
    match case {
        // a directory the box writes, moved, another in its place
        "mounts_swapped" => {
            std::fs::rename(&hooks, base.join("p/.git/moved")).unwrap();
            std::fs::create_dir(&hooks).unwrap();
        }
        // an entry the box keeps read-only, a link to one it doesn't
        "mounts_planted" => {
            std::fs::remove_file(base.join("p/.env")).unwrap();
            std::os::unix::fs::symlink("src", base.join("p/.env")).unwrap();
        }
        "mounts_gone" => std::fs::remove_file(base.join("p/.env")).unwrap(),
        _ => {}
    }
    match prepared.mount() {
        Ok(mounted) => {
            let confined = mounted.confine().unwrap();
            say(&format!(
                "mounted, its rules on .git/hooks: {}",
                confined
                    .rules()
                    .iter()
                    .filter(|rule| rule.source() == RuleSource::Flag(DirFlag::Write)
                        && rule.path() == hooks)
                    .count()
            ));
        }
        Err(error) => {
            let kind = match error {
                MountError::Changed { .. } => "Changed",
                MountError::Open { .. } => "Open",
                _ => "another",
            };
            let text = with_causes(&error).replace(&format!("{}/", base.display()), "");
            say(&format!("refused: {kind}: {text}"));
        }
    }
}

/// What a case prints, on a host that gives a run its namespaces
/// (`namespace`) and `network` its network's line there.
pub fn expected(case: &str, network: &str, namespace: bool) -> Vec<String> {
    let mut lines = vec![format!(
        "network: {}",
        if case.starts_with("mounts_alone") {
            "host"
        } else {
            network
        }
    )];
    let refused = |text: &str| vec![format!("refused: {text}")];
    lines.extend(match case {
        _ if !namespace
            && !case.ends_with("_refused")
            && case != "mounts"
            && case != "mounts_alone" =>
        {
            vec!["mounted, its rules on .git/hooks: 1".to_owned()]
        }
        "mounts_swapped" => refused(
            "Changed: p/.git/hooks was replaced while the kernel box made the run's mounts, so it \
             isn't what the box opened there: run again",
        ),
        "mounts_planted" => refused(
            "Open: the kernel box can't open p/.env to mount it for the run: Too many levels of \
             symbolic links (os error 40)",
        ),
        "mounts_gone" | "mounts_unbindable" => {
            vec!["mounted, its rules on .git/hooks: 1".to_owned()]
        }
        _ => {
            let held = namespace && !case.ends_with("_refused");
            mounted(case, held)
        }
    });
    lines
}

/// What [`mounts`] prints after its network, the run's files `held` by
/// mounts of its own or not.
fn mounted(case: &str, held: bool) -> Vec<String> {
    let mut lines = vec!["capabilities after the mounts: true".to_owned()];
    if held {
        lines.push("nested user namespaces: 0".to_owned());
    }
    if case == "mounts" && held {
        lines.extend(
            [
                "mount: rw p",
                "mount: ro p/.env",
                "mount: ro p/.git",
                "mount: ro p/hard.txt",
                "mount: ro p/node_modules",
                "mount: rw written",
                "mount: rw the private directory",
                "mount: rw p/.git/hooks",
                "writable elsewhere: []",
                "shared or slave: 0",
            ]
            .map(str::to_owned),
        );
    }
    lines.push(format!(
        "mounts: {}",
        if held { "read-only" } else { "the host's" }
    ));
    let walled = if held { "read-only" } else { "ok" };
    for path in [
        "outside/secret.txt",
        "outside",
        "p/.env",
        "p/.git",
        "p/.git/config",
        "p/node_modules/x",
        "p/hard.txt",
    ] {
        lines.push(format!("touch {path}: {walled}"));
    }
    for path in [
        // the root's own directory, which its clone writes
        "p",
        "p/package.json",
        "p/src",
        "p/src/a.ts",
        "p/.git/hooks",
        "written/w.txt",
    ] {
        lines.push(format!("touch {path}: ok"));
    }
    lines.extend(
        [
            "working directory: p/src",
            "write a relative path: ok",
            "write above a relative path: ok",
            "write .git/hooks: ok",
            "write what a flag names: ok",
            "write the private directory: ok",
            "move between entries: ok",
        ]
        .map(str::to_owned),
    );
    lines.push(format!(
        "write .env: {}",
        if held { "read-only" } else { "denied" }
    ));
    if case == "mounts" {
        lines.push(format!(
            "a program's chmod of .env: Ok({})",
            i32::from(held)
        ));
        lines.push("a program's chmod of src/a.ts: Ok(0)".to_owned());
    }
    lines
}
