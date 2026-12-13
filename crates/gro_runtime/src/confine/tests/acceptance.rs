//! The acceptance check: which roots need acceptance, both routes and
//! transitive ones, a linked worktree's own main checkout exempt; what the
//! store must hold for a run to pass, by the project's path and handle;
//! and the store held out of every rule that writes.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::Scratch;
use crate::accepted::{read_store, store_dir};
use crate::confine::acceptance::{
    AcceptError, AcceptanceRefusal, LinkedAs, OutsideRoot, StoreHeld, accept_roots, check_accepted,
    outside_roots, project_outside_roots, revoke_project, store_held, store_may_be_held,
};
use crate::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GrantedFlagDir, RuleSource, RunWriteDir, RunWriteGrant,
};

/// A package at `path` in `scratch`: a directory with a `package.json`.
fn package(scratch: &Scratch, path: &str) -> PathBuf {
    let dir = scratch.dir(path);
    scratch.file(&format!("{path}/package.json"));
    dir
}

/// A project at `w/project` in `scratch`, with a `package.json`.
fn project(scratch: &Scratch) -> PathBuf {
    package(scratch, "w/project")
}

/// The roots outside `project`, each its real path and how it's linked.
fn roots(project: &Path) -> Vec<(PathBuf, LinkedAs)> {
    project_outside_roots(project)
        .unwrap()
        .into_iter()
        .map(|root| (root.real, root.linked))
        .collect()
}

/// A package linked into the project, one linked into that, and where a
/// symlinked `node_modules` leads each need acceptance, in the closure's
/// order, each with how it's linked.
#[test]
fn both_routes_and_the_roots_past_them_need_acceptance() {
    let scratch = Scratch::new("acceptance_routes");
    let project = project(&scratch);
    let sibling = package(&scratch, "w/sibling");
    let far = package(&scratch, "w/far");
    scratch.dir("w/project/node_modules");
    scratch.link(&sibling, "w/project/node_modules/sibling");
    scratch.dir("w/sibling/node_modules");
    scratch.link(&far, "w/sibling/node_modules/far");
    assert_eq!(
        roots(&project),
        [
            (
                sibling.clone(),
                LinkedAs::Entry(project.join("node_modules/sibling"))
            ),
            (
                far.clone(),
                LinkedAs::Entry(sibling.join("node_modules/far"))
            ),
        ]
    );
    // the second route: `node_modules` itself a link to another checkout's
    std::fs::remove_dir_all(project.join("node_modules")).unwrap();
    let other = scratch.dir("w/other/node_modules");
    scratch.link(&sibling, "w/other/node_modules/sibling");
    scratch.link(&other, "w/project/node_modules");
    assert_eq!(
        roots(&project),
        [
            (other, LinkedAs::NodeModules),
            (
                sibling.clone(),
                LinkedAs::Entry(project.join("node_modules/sibling"))
            ),
            (far, LinkedAs::Entry(sibling.join("node_modules/far"))),
        ]
    );
}

/// Makes `w/main` a checkout whose `.git` has a linked worktree at
/// `w/tree`, its backlinks leading back, as `git worktree add` lays them
/// out, and returns the worktree's root.
fn worktree(scratch: &Scratch) -> PathBuf {
    package(scratch, "w/main");
    let admin = scratch.dir("w/main/.git/worktrees/tree");
    scratch.dir("w/main/.git/objects");
    scratch.dir("w/main/.git/refs");
    std::fs::write(scratch.path().join("w/main/.git/HEAD"), "ref: x\n").unwrap();
    let tree = package(scratch, "w/tree");
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", admin.display())).unwrap();
    std::fs::write(admin.join("commondir"), "../..\n").unwrap();
    std::fs::write(
        admin.join("gitdir"),
        format!("{}\n", tree.join(".git").display()),
    )
    .unwrap();
    tree
}

/// A linked worktree whose `node_modules` leads to its own main checkout's
/// needs no acceptance for it, but the packages linked there do; a
/// worktree whose backlink leads elsewhere, and a link to another
/// checkout's `node_modules`, get none.
#[test]
fn a_worktree_s_own_main_checkout_needs_no_acceptance() {
    let scratch = Scratch::new("acceptance_worktree");
    let tree = worktree(&scratch);
    let main_modules = scratch.dir("w/main/node_modules");
    let sibling = package(&scratch, "w/sibling");
    scratch.link(&sibling, "w/main/node_modules/sibling");
    scratch.link(&main_modules, "w/tree/node_modules");
    assert_eq!(
        roots(&tree),
        [(sibling, LinkedAs::Entry(tree.join("node_modules/sibling")))]
    );
    // the backlink leading to another `.git` file
    let admin = scratch.path().join("w/main/.git/worktrees/tree");
    let impostor = package(&scratch, "w/impostor");
    std::fs::write(impostor.join(".git"), "gitdir: x\n").unwrap();
    std::fs::write(
        admin.join("gitdir"),
        format!("{}\n", impostor.join(".git").display()),
    )
    .unwrap();
    assert_eq!(roots(&tree)[0], (main_modules, LinkedAs::NodeModules));
    std::fs::write(
        admin.join("gitdir"),
        format!("{}\n", tree.join(".git").display()),
    )
    .unwrap();
    // another checkout's `node_modules`, the backlinks whole
    let other = scratch.dir("w/other/node_modules");
    std::fs::remove_file(tree.join("node_modules")).unwrap();
    scratch.link(&other, "w/tree/node_modules");
    assert_eq!(roots(&tree), [(other, LinkedAs::NodeModules)]);
}

/// The store in `scratch`'s `w/state`, as `XDG_STATE_HOME` names it.
fn store(scratch: &Scratch) -> PathBuf {
    store_dir(None, Some(scratch.path().join("w/state").as_os_str())).unwrap()
}

/// The check on `project`'s roots by the store in `scratch`, with no home.
fn check(scratch: &Scratch, project: &Path) -> Result<(), AcceptanceRefusal> {
    check_accepted(
        project,
        project_outside_roots(project).unwrap(),
        None,
        Some(&store(scratch)),
    )
}

/// The real paths of the roots an `Unaccepted` refusal names.
fn unaccepted(result: Result<(), AcceptanceRefusal>) -> Vec<PathBuf> {
    match result {
        Err(AcceptanceRefusal::Unaccepted { roots }) => {
            roots.into_iter().map(|root| root.real).collect()
        }
        other => panic!("expected roots refused, got {other:?}"),
    }
}

/// Accepts every root outside `project` in `scratch`'s store.
fn accept(scratch: &Scratch, project: &Path) -> Vec<OutsideRoot> {
    accept_roots(
        project,
        project_outside_roots(project).unwrap(),
        None,
        &store(scratch),
    )
    .unwrap()
}

/// A project with no root outside it passes with no store at all; one
/// with roots passes once each is accepted for it, and a root the closure
/// gains later is refused alone, while one it loses is passed over.
#[test]
fn a_run_passes_once_each_root_outside_is_accepted() {
    let scratch = Scratch::new("acceptance_check");
    let project = project(&scratch);
    assert!(check_accepted(&project, Vec::new(), None, None).is_ok());
    let sibling = package(&scratch, "w/sibling");
    scratch.dir("w/project/node_modules");
    scratch.link(&sibling, "w/project/node_modules/sibling");
    assert_eq!(
        unaccepted(check(&scratch, &project)),
        std::slice::from_ref(&sibling)
    );
    assert_eq!(accept(&scratch, &project).len(), 1);
    assert!(check(&scratch, &project).is_ok());
    // accepting again accepts nothing new
    assert!(accept(&scratch, &project).is_empty());
    // a root the closure gains, a sibling's own link
    let far = package(&scratch, "w/far");
    scratch.dir("w/sibling/node_modules");
    scratch.link(&far, "w/sibling/node_modules/far");
    assert_eq!(
        unaccepted(check(&scratch, &project)),
        std::slice::from_ref(&far)
    );
    accept(&scratch, &project);
    assert!(check(&scratch, &project).is_ok());
    // narrowed: the link gone, what it reached stays accepted, unread
    std::fs::remove_file(scratch.path().join("w/sibling/node_modules/far")).unwrap();
    assert!(check(&scratch, &project).is_ok());
    let accepted = read_store(&store(&scratch)).unwrap();
    assert_eq!(
        accepted.projects[0].read,
        [sibling.to_str().unwrap(), far.to_str().unwrap()]
    );
}

/// A project made again at its path gets a new handle, and one moved keeps
/// its handle at a new path: each is asked again.
#[test]
fn a_project_made_again_or_moved_is_asked_again() {
    let scratch = Scratch::new("acceptance_key");
    let sibling = package(&scratch, "w/sibling");
    let make = |scratch: &Scratch| {
        let project = project(scratch);
        scratch.dir("w/project/node_modules");
        scratch.link(&sibling, "w/project/node_modules/sibling");
        project
    };
    let project = make(&scratch);
    accept(&scratch, &project);
    assert!(check(&scratch, &project).is_ok());
    std::fs::remove_dir_all(&project).unwrap();
    let project = make(&scratch);
    assert_eq!(
        unaccepted(check(&scratch, &project)),
        std::slice::from_ref(&sibling)
    );
    accept(&scratch, &project);
    assert!(check(&scratch, &project).is_ok());
    // the entry for the project made before was dropped
    assert_eq!(read_store(&store(&scratch)).unwrap().projects.len(), 1);
    let moved = scratch.path().join("w/moved");
    std::fs::rename(&project, &moved).unwrap();
    assert_eq!(unaccepted(check(&scratch, &moved)), [sibling]);
}

/// A root holding the home directory is refused, and never accepted; with
/// no store, every root is refused, naming why.
#[test]
fn a_root_holding_home_and_a_machine_with_no_store_refuse() {
    let scratch = Scratch::new("acceptance_home");
    let project = project(&scratch);
    let home = package(&scratch, "w/home");
    scratch.dir("w/home/inner");
    scratch.dir("w/project/node_modules");
    scratch.link(&home, "w/project/node_modules/home");
    let roots = project_outside_roots(&project).unwrap();
    let inner = home.join("inner");
    let refused = check_accepted(
        &project,
        roots.clone(),
        Some(inner.as_os_str()),
        Some(&store(&scratch)),
    );
    assert!(
        matches!(&refused, Err(AcceptanceRefusal::HoldsHome { root, home: held })
            if root.real == home && *held == inner),
        "{refused:?}"
    );
    let refused = accept_roots(
        &project,
        roots.clone(),
        Some(inner.as_os_str()),
        &store(&scratch),
    );
    assert!(
        matches!(&refused, Err(AcceptError::HoldsHome { .. })),
        "{refused:?}"
    );
    assert!(!store(&scratch).exists());
    // `HOME` the root itself
    assert!(matches!(
        check_accepted(&project, roots.clone(), Some(home.as_os_str()), None),
        Err(AcceptanceRefusal::HoldsHome { .. })
    ));
    assert!(matches!(
        check_accepted(&project, roots, Some(OsStr::new("relative")), None),
        Err(AcceptanceRefusal::NoStore { .. })
    ));
}

#[test]
fn revoking_drops_the_project_s_acceptances() {
    let scratch = Scratch::new("acceptance_revoke");
    let project = project(&scratch);
    let sibling = package(&scratch, "w/sibling");
    scratch.dir("w/project/node_modules");
    scratch.link(&sibling, "w/project/node_modules/sibling");
    accept(&scratch, &project);
    assert!(revoke_project(&project, &store(&scratch)).unwrap());
    assert!(!revoke_project(&project, &store(&scratch)).unwrap());
    assert_eq!(unaccepted(check(&scratch, &project)), [sibling]);
}

/// The plan of a run of the project at `root` granted `flags` and
/// `run_writes`, read from the disk.
fn planned(
    root: &Path,
    flags: Vec<GrantedFlagDir>,
    run_writes: Vec<RunWriteGrant>,
) -> (BoxPlan, BoxFacts) {
    let inputs = BoxInputs {
        root: root.to_owned(),
        spawns: !run_writes.is_empty(),
        flags,
        run_writes,
        ..BoxInputs::default()
    };
    let facts = BoxFacts::read(&inputs).unwrap();
    (BoxPlan::for_run(&inputs, &facts).unwrap(), facts)
}

/// A write flag on `dir`.
fn write_flag(dir: &Path) -> GrantedFlagDir {
    GrantedFlagDir {
        flag: DirFlag::Write,
        dir: dir.display().to_string(),
        real: dir.to_owned(),
    }
}

/// A write rule on the store's directory, on one holding it, or on one in
/// it holds the store; a read rule doesn't, nor a write rule beside it; and
/// the store lying in the project or in a linked root holds it too.
#[test]
fn the_store_is_held_out_of_every_rule_that_writes() {
    let scratch = Scratch::new("acceptance_held");
    let project = project(&scratch);
    let state = scratch.dir("w/state/gro");
    let beside = scratch.dir("w/beside");
    let held = |flags, run_writes| {
        let (plan, facts) = planned(&project, flags, run_writes);
        store_held(&plan, &facts, &state)
    };
    assert_eq!(held(Vec::new(), Vec::new()), None);
    assert_eq!(held(vec![write_flag(&beside)], Vec::new()), None);
    let read = GrantedFlagDir {
        flag: DirFlag::Read,
        ..write_flag(&state)
    };
    assert_eq!(held(vec![read], Vec::new()), None);
    for (dir, holds) in [
        (state.clone(), true),
        (scratch.path().join("w/state"), true),
        (scratch.dir("w/state/gro/inner"), false),
    ] {
        assert_eq!(
            held(vec![write_flag(&dir)], Vec::new()),
            Some(StoreHeld::Rule {
                rule: dir,
                source: RuleSource::Flag(DirFlag::Write),
                holds,
            })
        );
    }
    let run_write = RunWriteGrant {
        program: "cat".into(),
        dirs: vec![RunWriteDir {
            named: "cat".into(),
            dir: "s".into(),
            real: scratch.path().join("w/state"),
        }],
    };
    assert_eq!(
        held(Vec::new(), vec![run_write]),
        Some(StoreHeld::Rule {
            rule: scratch.path().join("w/state"),
            source: RuleSource::RunWrite(0),
            holds: true,
        })
    );
    // the store in the project, and in a linked package
    let (plan, facts) = planned(&project, Vec::new(), Vec::new());
    let in_project = project.join(".state/gro");
    assert_eq!(
        store_held(&plan, &facts, &in_project),
        Some(StoreHeld::InRoot {
            root: project.clone()
        })
    );
    let sibling = package(&scratch, "w/sibling");
    scratch.dir("w/project/node_modules");
    scratch.link(&sibling, "w/project/node_modules/sibling");
    let (plan, facts) = planned(&project, Vec::new(), Vec::new());
    assert_eq!(
        store_held(&plan, &facts, &sibling.join("gro")),
        Some(StoreHeld::InRoot { root: sibling })
    );
    assert_eq!(store_held(&plan, &facts, &state), None);
    // the roots the plan reads are the ones outside_roots names
    assert_eq!(outside_roots(&plan, &facts).len(), 1);
}

/// An entry in no project's box reads none of its directory but what a
/// write flag names, so a store beneath that directory, the default one
/// for an entry directly in the home directory, is held only by a rule a
/// write flag naming it makes: a top-level entry holding the store, never
/// a dot-entry, which the flag leaves out.
#[test]
fn an_entry_in_no_project_holds_the_store_only_by_a_write_flag() {
    let scratch = Scratch::new("acceptance_held_loose");
    let home = scratch.dir("home");
    scratch.dir("home/.local/state");
    scratch.dir("home/state");
    let loose = |flags| {
        let inputs = BoxInputs {
            root: home.clone(),
            unbounded: true,
            flags,
            ..BoxInputs::default()
        };
        let facts = BoxFacts::read(&inputs).unwrap();
        (BoxPlan::for_run(&inputs, &facts).unwrap(), facts)
    };
    let dotted = home.join(".local/state/gro");
    let plain = home.join("state/gro");
    let (plan, facts) = loose(Vec::new());
    assert_eq!(store_held(&plan, &facts, &dotted), None);
    assert_eq!(store_held(&plan, &facts, &plain), None);
    let (plan, facts) = loose(vec![write_flag(&home)]);
    assert_eq!(store_held(&plan, &facts, &dotted), None);
    assert_eq!(
        store_held(&plan, &facts, &plain),
        Some(StoreHeld::Rule {
            rule: home.join("state"),
            source: RuleSource::Entry,
            holds: true,
        })
    );
}

/// The store needs holding out only where the plan has a rule that writes,
/// but the private directory's, or a root outside to accept: a plain run,
/// and one granted only its temporary directory, have neither.
#[test]
fn the_store_is_held_out_only_where_a_rule_writes_or_a_root_is_outside() {
    let scratch = Scratch::new("acceptance_may_hold");
    let project = project(&scratch);
    let beside = scratch.dir("w/beside");
    let gated = |inputs: BoxInputs| {
        let facts = BoxFacts::read(&inputs).unwrap();
        let plan = BoxPlan::for_run(&inputs, &facts).unwrap();
        store_may_be_held(&plan, &outside_roots(&plan, &facts))
    };
    let plain = || BoxInputs {
        root: project.clone(),
        ..BoxInputs::default()
    };
    assert!(!gated(plain()));
    assert!(!gated(BoxInputs {
        temp: true,
        ..plain()
    }));
    assert!(gated(BoxInputs {
        flags: vec![write_flag(&beside)],
        ..plain()
    }));
    let sibling = package(&scratch, "w/sibling");
    scratch.dir("w/project/node_modules");
    scratch.link(&sibling, "w/project/node_modules/sibling");
    assert!(gated(plain()));
}
