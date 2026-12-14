//! The plan's cases: the tool directories made once the run is hardened,
//! one planted as a symlink; a run planned as `gen` and as `check` on a
//! project of its own; a run of an entry in no project; and a private
//! directory whose descriptor numbers a second chain reused.

use std::collections::BTreeMap;
use std::os::fd::AsFd as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gro_runtime::confine::needs::{NeededProgram, RunNeeds};
use gro_runtime::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GrantedFlagDir, ProgramFile, ToolWrites,
};
use gro_runtime::confine::rules::InstalledRule;
use gro_runtime::confine::run::{RunClosed, RunHardened, probe_floor};
use gro_runtime::confine::tool_dirs::ToolDirError;
use gro_runtime::verb::table::BuiltinGrantsTable;

use crate::{network_line, outcome, program, say};

/// The needs of a run that may start git and no other program with a row.
pub fn git_needs() -> RunNeeds {
    RunNeeds {
        reads: [NeededProgram::Git].into(),
        ..RunNeeds::default()
    }
}

/// A project of its own beneath the scratch directory, `node_modules`
/// installed, made before the run's steps, its real path.
fn tools_project(scratch: &Path, name: &str) -> PathBuf {
    let project = scratch.join(name);
    std::fs::create_dir_all(project.join("node_modules")).unwrap();
    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::write(project.join("package.json"), "{}").unwrap();
    std::fs::canonicalize(project).unwrap()
}

/// The programs of the grants table named `names`, each that writes tool
/// directories by its name in the run, with the `write` the carried table
/// names for it.
pub fn table_tools(names: &[&str]) -> BTreeMap<String, ToolWrites> {
    let table = BuiltinGrantsTable::carried().unwrap();
    names
        .iter()
        .filter_map(|&name| {
            let grant = table
                .builtins
                .values()
                .flatten()
                .flat_map(|grants| grants.programs.values())
                .find(|grant| grant.name == name)
                .unwrap();
            (!grant.write.is_empty()).then(|| {
                let tool = ToolWrites {
                    name: name.to_owned(),
                    tool_dirs: grant.write.iter().copied().collect(),
                };
                (format!("node_modules/.bin/{name}"), tool)
            })
        })
        .collect()
}

/// The plan of a run of `project` granting the grants table's `tools`, the
/// project declaring `declared`.
fn tools_plan(project: &Path, tools: &[&str], declared: &[&str]) -> BoxPlan {
    let inputs = BoxInputs {
        root: project.to_owned(),
        tools: table_tools(tools),
        declared: declared.iter().map(|&name| name.to_owned()).collect(),
        ..BoxInputs::default()
    };
    BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap()
}

/// The hardened run's steps, the network printed.
pub fn hardened() -> RunHardened {
    let networked = RunClosed::close_inherited(probe_floor().unwrap())
        .unwrap()
        .enter_network()
        .unwrap();
    say(&network_line(networked.network()));
    networked.harden().unwrap()
}

/// The box of a run of an entry in no project, `--allow-read=` naming a
/// directory beneath its root, up: it holds no rule on the root, whose
/// modules the run read before the box went up, so a file there isn't
/// read, its metadata open as Landlock leaves it, while what the flag
/// names is read.
pub fn unbounded(scratch: &Path) {
    let root = scratch.join("unbounded");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("x.ts"), "").unwrap();
    std::fs::write(root.join("sub/y.txt"), "").unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let inputs = BoxInputs {
        root: root.clone(),
        unbounded: true,
        flags: vec![GrantedFlagDir {
            flag: DirFlag::Read,
            dir: "sub".to_owned(),
            real: root.join("sub"),
        }],
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    hardened().prepare(&plan, None).unwrap().confine().unwrap();
    say("confined");
    let file = root.join("x.ts");
    say(&format!(
        "read a file of the root: {}",
        outcome(std::fs::read(&file))
    ));
    say(&format!(
        "its metadata: {}",
        outcome(std::fs::metadata(&file))
    ));
    say(&format!(
        "list the root: {}",
        outcome(std::fs::read_dir(&root))
    ));
    say(&format!(
        "read a file in what --allow-read= names: {}",
        outcome(std::fs::read(root.join("sub/y.txt")))
    ));
}

/// What a make of tool directories refused, by kind.
fn tool_dir_refusal(made: Result<(), ToolDirError>) -> String {
    match made {
        Ok(()) => "made".to_owned(),
        Err(ToolDirError::NotADirectory { .. }) => "NotADirectory".to_owned(),
        Err(ToolDirError::Symlink { .. }) => "Symlink".to_owned(),
        Err(error) => format!("{error}"),
    }
}

/// The tool directories a plan names, made once the run is hardened,
/// `.svelte-kit` passing as the directory made before on the way to
/// vitest's own and `node_modules/.vite` made on the way to its cache, which
/// is no tool directory itself; a file on the way to one refused.
pub fn tool_dirs(scratch: &Path) {
    let project = tools_project(scratch, "tools_made");
    std::fs::create_dir(project.join(".svelte-kit")).unwrap();
    std::fs::write(project.join(".svelte-kit/kept.txt"), "").unwrap();
    let plan = tools_plan(&project, &["vitest"], &["@sveltejs/kit", "vitest"]);
    let filed = tools_project(scratch, "tools_file");
    std::fs::write(filed.join(".svelte-kit"), "").unwrap();
    let file_plan = tools_plan(&filed, &["vitest"], &["@sveltejs/kit"]);
    let spawning_inputs = BoxInputs {
        root: project.clone(),
        spawns: true,
        needs: git_needs(),
        ..BoxInputs::default()
    };
    let spawning =
        BoxPlan::for_run(&spawning_inputs, &BoxFacts::read(&spawning_inputs).unwrap()).unwrap();
    let hardened = hardened();
    hardened.make_tool_dirs(&plan).unwrap();
    say("made: ok");
    let mut made: Vec<String> = [
        ".svelte-kit/generated/dev",
        ".svelte-kit/types",
        "node_modules/$app",
        "node_modules/.vite-temp",
        "node_modules/.vite/vitest",
    ]
    .into_iter()
    .filter(|dir| project.join(dir).is_dir() && !project.join(dir).is_symlink())
    .map(str::to_owned)
    .collect();
    made.sort();
    say(&format!("tool directories: {}", made.join(", ")));
    say(&format!(
        "the one made before: {}",
        if project.join(".svelte-kit/kept.txt").exists() {
            "kept"
        } else {
            "emptied"
        }
    ));
    say(&format!(
        "tool directory rules: {}",
        plan.tool_dirs()
            .map(|(dir, _)| dir.path())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    say(&format!(
        "a file at .svelte-kit: {}",
        tool_dir_refusal(hardened.make_tool_dirs(&file_plan))
    ));
    say(&format!(
        "prepared with no private directory: {}",
        match hardened.prepare(&spawning, None) {
            Err(gro_runtime::confine::rules::RuleError::NoPrivateDir { .. }) => "NoPrivateDir",
            Err(_) => "another refusal",
            Ok(_) => "prepared",
        }
    ));
}

/// A tool directory planted as a symlink, `.svelte-kit` to `/tmp` and
/// `node_modules/.vite` outside the project, and `node_modules` swapped for
/// a link to `.git` after the plan read it, each refused with nothing made
/// where it leads.
pub fn tool_dirs_planted(scratch: &Path) {
    let project = tools_project(scratch, "tools_planted");
    let tmp = PathBuf::from(format!("/tmp/gro_run_box_{}_x", std::process::id()));
    std::os::unix::fs::symlink(&tmp, project.join(".svelte-kit")).unwrap();
    let kit = tools_plan(&project, &["svelte-kit"], &["@sveltejs/kit"]);
    let home = scratch.join("outside/home_x");
    std::os::unix::fs::symlink(&home, project.join("node_modules/.vite")).unwrap();
    let vite = tools_plan(&project, &["vitest"], &["vitest"]);
    let swapped = tools_project(scratch, "tools_swapped");
    let swapped_plan = tools_plan(&swapped, &["vitest"], &["vitest"]);
    std::fs::rename(swapped.join("node_modules"), swapped.join("moved")).unwrap();
    std::os::unix::fs::symlink(".git", swapped.join("node_modules")).unwrap();
    // a file on the way to a tool directory: `node_modules/.vite` for
    // vitest's cache, and a `node_modules` swapped for one after the plan
    let filed = tools_project(scratch, "tools_filed");
    std::fs::write(filed.join("node_modules/.vite"), "").unwrap();
    let vite_plan = tools_plan(&filed, &["vitest"], &["vitest"]);
    let filed_modules = tools_project(scratch, "tools_filed_modules");
    let filed_plan = tools_plan(&filed_modules, &["vitest"], &["vitest"]);
    std::fs::remove_dir(filed_modules.join("node_modules")).unwrap();
    std::fs::write(filed_modules.join("node_modules"), "").unwrap();
    let hardened = hardened();
    say(&format!(
        ".svelte-kit linked to /tmp: {}",
        tool_dir_refusal(hardened.make_tool_dirs(&kit))
    ));
    say(&format!("made where it leads: {}", tmp.exists()));
    say(&format!(
        "node_modules/.vite linked outside: {}",
        tool_dir_refusal(hardened.make_tool_dirs(&vite))
    ));
    say(&format!("made where it leads: {}", home.exists()));
    say(&format!(
        "node_modules swapped for a link to .git: {}",
        tool_dir_refusal(hardened.make_tool_dirs(&swapped_plan))
    ));
    say(&format!(
        "made in .git: {}",
        [".vite", ".vite-temp", "$app"]
            .iter()
            .any(|dir| swapped.join(".git").join(dir).exists())
    ));
    say(&format!(
        "node_modules/.vite a file: {}",
        tool_dir_refusal(hardened.make_tool_dirs(&vite_plan))
    ));
    say(&format!(
        "node_modules a file: {}",
        tool_dir_refusal(hardened.make_tool_dirs(&filed_plan))
    ));
}

/// A run of a project of its own as `gen` (`writing`) or `check` plans it:
/// `svelte-kit` granted, the project declaring `@sveltejs/kit` and `vite`,
/// the `node` on `PATH` pinned, a package linked from outside, a nested
/// `node_modules`, and git's home config in a home of its own; its tool
/// directories and private directory made, its box up, then what it and
/// the programs it starts reach.
pub fn planned(scratch: &Path, writing: bool) {
    let case = if writing {
        "planned_write"
    } else {
        "planned_check"
    };
    let made = |path: &str| std::fs::create_dir_all(scratch.join(case).join(path)).unwrap();
    for dir in [
        "project/src",
        "project/.git/hooks",
        "project/node_modules/x",
        "project/examples/app/node_modules",
        "linked",
        "home",
        "tmp",
    ] {
        made(dir);
    }
    let at = |path: &str| {
        std::fs::canonicalize(scratch.join(case))
            .unwrap()
            .join(path)
    };
    let project = at("project");
    for (path, text) in [
        ("project/package.json", "{}"),
        ("project/CLAUDE.md", ""),
        ("linked/package.json", "{}"),
        ("home/.gitconfig", ""),
        ("home/secret.txt", ""),
    ] {
        std::fs::write(at(path), text).unwrap();
    }
    std::os::unix::fs::symlink("CLAUDE.md", project.join("AGENTS.md")).unwrap();
    std::os::unix::fs::symlink(at("linked"), project.join("node_modules/linked")).unwrap();
    // no tool directory, beside the tools' own
    std::fs::create_dir(project.join("node_modules/.vite")).unwrap();
    let path = std::env::var("PATH").unwrap();
    let found = PathBuf::from(
        gro_runtime::find_on_path("node", Some(&path))
            .unwrap()
            .unwrap(),
    );
    let node = std::fs::canonicalize(&found).unwrap();
    let inputs = BoxInputs {
        root: project.clone(),
        writes_root: writing,
        tools: table_tools(&["svelte-kit"]),
        spawns: true,
        needs: git_needs(),
        declared: ["@sveltejs/kit".to_owned(), "vite".to_owned()].into(),
        programs: vec![ProgramFile::Node {
            script: {
                let mut first = [0u8; 2];
                std::io::Read::read_exact(&mut std::fs::File::open(&node).unwrap(), &mut first)
                    .unwrap();
                &first == b"#!"
            },
            found,
            real: node.clone(),
        }],
        home: Some(at("home")),
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    let hardened = hardened();
    let parent: std::os::fd::OwnedFd = std::fs::File::open(at("tmp")).unwrap().into();
    let private = hardened
        .make_private_dir(parent.as_fd(), &at("tmp"))
        .unwrap();
    drop(parent);
    hardened.make_tool_dirs(&plan).unwrap();
    let private_path = private.path().to_owned();
    let prepared = hardened.prepare(&plan, Some(private)).unwrap();
    let confined = prepared.confine().unwrap();
    say("confined");
    let planned: Vec<_> = plan.rules().iter().map(|rule| rule.source).collect();
    let installed: Vec<_> = confined.rules().iter().map(InstalledRule::source).collect();
    say(&format!(
        "installed as planned: {}",
        confined.absent().is_empty() && installed == planned
    ));
    let write = |path: PathBuf| outcome(std::fs::write(path, ""));
    say(&format!(
        "write .git/hooks: {}",
        write(project.join(".git/hooks/x"))
    ));
    say(&format!(
        "write node_modules/x: {}",
        write(project.join("node_modules/x/y"))
    ));
    say(&format!(
        "write a new top-level file: {}",
        write(project.join("new.txt"))
    ));
    say(&format!("write src: {}", write(project.join("src/a.txt"))));
    say(&format!(
        "write node_modules/.vite-temp: {}",
        write(project.join("node_modules/.vite-temp/x"))
    ));
    say(&format!(
        "write node_modules/.vite: {}",
        write(project.join("node_modules/.vite/x"))
    ));
    say(&format!(
        "write a nested node_modules: {}",
        write(project.join("examples/app/node_modules/x"))
    ));
    say(&format!(
        "write the private directory: {}",
        write(private_path.join("x"))
    ));
    // its lock lives in the box, past `prepare`: a sweep's exclusive lock
    // waits
    say(&format!(
        "the private directory held by the box: {}",
        std::fs::File::open(&private_path)
            .is_ok_and(|dir| matches!(dir.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
    ));
    let null = Path::new("/dev/null");
    say(&format!(
        "/dev/null: read {}, write {}",
        outcome(std::fs::read(null)),
        outcome(std::fs::OpenOptions::new().write(true).open(null))
    ));
    say(&format!(
        "a program runs: {}",
        program("exit 3", &[]).map_or_else(|error| error, |code| format!("exit {code}"))
    ));
    say(&format!(
        "read a linked package: {}",
        outcome(std::fs::read(
            project.join("node_modules/linked/package.json")
        ))
    ));
    say(&format!(
        "read /proc/self/status: {}",
        outcome(std::fs::read("/proc/self/status"))
    ));
    say(&format!(
        "read git's home config: {}",
        outcome(std::fs::read(at("home/.gitconfig")))
    ));
    say(&format!(
        "read the home directory: {}",
        outcome(std::fs::read(at("home/secret.txt")))
    ));
    let ran = Command::new(&node)
        .args(["-e", "process.memoryUsage(); console.log('node ok')"])
        .stdin(Stdio::piped())
        .output()
        .map_or_else(
            |error| format!("didn't start: {error}"),
            |output| {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout).trim(),
                    String::from_utf8_lossy(&output.stderr)
                        .lines()
                        .next()
                        .unwrap_or_default()
                )
            },
        );
    say(&format!("node runs: {ran}"));
}

/// A private directory whose descriptor numbers a second chain of the
/// run's steps closed and the next opens reused: `prepare` refuses it, held
/// to the directory it made.
pub fn private_dir_reused(scratch: &Path) {
    let project = tools_project(scratch, "private_reused");
    let tmp = scratch.join("private_reused_tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let inputs = BoxInputs {
        root: project.clone(),
        temp: true,
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    let hardened = hardened();
    let parent: std::os::fd::OwnedFd = std::fs::File::open(&tmp).unwrap().into();
    let private = hardened.make_private_dir(parent.as_fd(), &tmp).unwrap();
    drop(parent);
    // gro's own bug, a second chain: its first step closes every
    // descriptor above stderr by number, the private directory's among them
    let _second = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
    let reused: Vec<std::fs::File> = (0..4)
        .map(|_| std::fs::File::open(&project).unwrap())
        .collect();
    say(&format!(
        "prepared with a reused descriptor: {}",
        match hardened.prepare(&plan, Some(private)) {
            Err(gro_runtime::confine::rules::RuleError::PrivateDirChanged { .. }) => {
                "PrivateDirChanged"
            }
            Err(_) => "another refusal",
            Ok(_) => "prepared",
        }
    ));
    // the descriptors the directory held are the reused ones now: end here
    std::mem::forget(reused);
    std::process::exit(0);
}
