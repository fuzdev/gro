use super::{
    Held, HoldsARoot, MoveRefusal, RenameEnd, Root, Scope, Table, holds_a_root, root_table, spelled,
};

/// A root of a table as a test shows it: its real path, the other
/// paths it was granted as, its scope, and why it isn't open.
type Shown = (Option<String>, Vec<String>, Scope, Option<String>);

/// Each root of `table` as a test shows it, with the scope the
/// project's view gives it.
fn show(table: &Table) -> Vec<Shown> {
    table
        .roots()
        .iter()
        .enumerate()
        .map(|(place, root)| {
            (
                root.path.clone(),
                root.granted.clone(),
                table.project().scope_of(place),
                root.fd.as_ref().err().cloned(),
            )
        })
        .collect()
}

/// The roots of a run granted `--allow-write=/o --allow-read=/o/r
/// --allow-write=/o/w/inner` with its project at `/p`, each by its real
/// path and joined scope, one more granted as `/o/alias` and one
/// refused as replaced, which no real path names.
fn rule_roots() -> Table {
    Table::of([
        Root::unopened("/p", &[], Scope::READ),
        Root::unopened("/o/r", &["/o/alias"], Scope::ALL),
        Root::unopened("/o/w/inner", &[], Scope::WRITE),
        Root::unopened("/o", &[], Scope::WRITE),
        Root::unplaced(&["/o/gone"], Scope::READ),
    ])
}

/// A path is or holds a root by its text against the roots' real paths
/// alone: a root's own path, any path above one, `/`, but not one
/// beside a root, one a name longer than a root's, a path inside one,
/// a path a root was only granted as, or one a refused root was
/// granted as.
#[test]
fn a_path_is_or_holds_a_root_by_its_text() {
    let roots = rule_roots();
    for path in ["/o/r", "/o", "/o/w", "/o/w/inner", "/p", "/"] {
        assert!(holds_a_root(roots.roots(), path), "{path}");
    }
    for path in [
        "/o/x",
        "/o/rr",
        "/o/r/f",
        "/o/w/inner2",
        "/o/alias",
        "/o/gone",
        "/q",
    ] {
        assert!(!holds_a_root(roots.roots(), path), "{path}");
    }
}

/// The rule beneath a handle's directory: none when no root lies
/// beneath it; else an entry that is or holds a root beneath it can't
/// be removed or moved, at either end of a rename, and a rename can't
/// move an entry where its deepest root grants what the source's
/// doesn't, a read here, but can where it grants less or the same.
#[test]
fn a_rename_or_a_remove_beneath_a_handle_is_held_to_the_roots() {
    let roots = rule_roots();
    assert!(Held::of(&roots, roots.project(), "/o/r").is_none());
    assert!(Held::of(&roots, roots.project(), "/o/w/inner").is_none());
    assert!(Held::of(&roots, roots.project(), "/o/x").is_none());
    assert!(Held::of(&roots, roots.project(), "/q").is_none());
    let held = Held::of(&roots, roots.project(), "/o").unwrap();
    for path in ["/o/r", "/o/w", "/o/w/inner"] {
        assert_eq!(held.removable(path), Err(HoldsARoot), "{path}");
    }
    for path in [
        "/o/x",
        "/o/r/f",
        "/o/w/inner/f",
        "/o/w/f",
        "/o/rr",
        "/o/alias",
    ] {
        assert_eq!(held.removable(path), Ok(()), "{path}");
    }
    assert_eq!(
        held.movable("/o/w", "/o/x"),
        Err(MoveRefusal::HoldsARoot(RenameEnd::From))
    );
    assert_eq!(
        held.movable("/o/x", "/o/r"),
        Err(MoveRefusal::HoldsARoot(RenameEnd::To))
    );
    assert_eq!(
        held.movable("/o/secret", "/o/r/secret"),
        Err(MoveRefusal::GainsScope)
    );
    assert_eq!(held.movable("/o/r/f", "/o/f"), Ok(()));
    assert_eq!(held.movable("/o/f", "/o/w/inner/f"), Ok(()));
    assert_eq!(held.movable("/o/f", "/o/w/g"), Ok(()));
    let in_w = Held::of(&roots, roots.project(), "/o/w").unwrap();
    assert_eq!(in_w.movable("/o/w/f", "/o/w/inner/f"), Ok(()));
    assert_eq!(in_w.removable("/o/w/inner"), Err(HoldsARoot));
    // a write root inside a root that reads only: moving in gains the write
    let read_only = Table::of([
        Root::unopened("/p", &[], Scope::READ),
        Root::unopened("/p/out", &[], Scope::ALL),
    ]);
    let held = Held::of(&read_only, read_only.project(), "/p").unwrap();
    assert_eq!(
        held.movable("/p/f", "/p/out/f"),
        Err(MoveRefusal::GainsScope)
    );
    assert_eq!(held.movable("/p/out/f", "/p/f"), Ok(()));
}

/// The deepest root decides a scope, an end's and the handle's
/// directory's alike: a root inside a root beneath the handle, and a
/// handle beneath two nested roots, each granting more than the root
/// holding it.
#[test]
fn the_deepest_root_holding_a_path_decides_its_scope() {
    let roots = Table::of([
        Root::unopened("/o", &[], Scope::WRITE),
        Root::unopened("/o/w", &[], Scope::WRITE),
        Root::unopened("/o/w/r", &[], Scope::ALL),
        Root::unopened("/o/a", &[], Scope::ALL),
        Root::unopened("/o/a/x/r", &[], Scope::ALL),
    ]);
    let held = Held::of(&roots, roots.project(), "/o").unwrap();
    assert_eq!(
        held.movable("/o/f", "/o/w/r/f"),
        Err(MoveRefusal::GainsScope)
    );
    let in_x = Held::of(&roots, roots.project(), "/o/a/x").unwrap();
    assert_eq!(in_x.movable("/o/a/x/f", "/o/a/x/r/f"), Ok(()));
}

/// A view joins each of its roots' scope with the scope of every root
/// of the view holding its directory, at any depth, while a view's own
/// entries are all it joins: a root it doesn't hold lends it nothing,
/// whoever else holds it. The table builder's view of nested granted
/// directories is that join.
#[test]
fn a_view_joins_the_scopes_of_its_own_roots_holding_each() {
    use super::View;
    use crate::{Authority, FsGrant, Grants};

    // `/o` holds `/o/w`, which holds `/o/w/r`; `/q` holds none
    let roots: Vec<Root> = [vec![], vec![0], vec![0, 1], vec![]]
        .into_iter()
        .map(|holders| Root {
            holders,
            ..Root::unplaced(&[], Scope::ALL).0
        })
        .collect();
    let granted = [
        (0, Scope::READ),
        (1, Scope::WRITE),
        (2, Scope::WRITE),
        (3, Scope::WRITE),
    ];
    let view = View::joined(&roots, &granted, false);
    assert_eq!(
        view.places().collect::<Vec<_>>(),
        [
            (0, Scope::READ),
            (1, Scope::ALL),
            (2, Scope::ALL),
            (3, Scope::WRITE)
        ]
    );
    // a view without `/o`: nothing joins its read
    let view = View::joined(&roots, &granted[1..3], false);
    assert_eq!(
        view.places().collect::<Vec<_>>(),
        [(1, Scope::WRITE), (2, Scope::WRITE)]
    );
    assert_eq!(view.scope_of(0), Scope::default());

    let dir = crate::test_support::TestDir::on_disk("view_join");
    let at = |name: &str| dir.path().join(name);
    for name in ["p", "o/w/r", "q"] {
        std::fs::create_dir_all(at(name)).unwrap();
    }
    let authority = Authority::confined(Grants {
        fs: Some(FsGrant {
            temp: false,
            read: [checked(&at("o"))].into(),
            write: [
                checked(&at("o/w")),
                checked(&at("o/w/r")),
                checked(&at("q")),
            ]
            .into(),
        }),
        ..Grants::default()
    });
    let table = root_table(Some(&at("p")), false, Some(&authority));
    let path = |name: &str| at(name).display().to_string();
    let scopes: Vec<(Option<String>, Scope)> = show(&table)
        .into_iter()
        .map(|(path, _, scope, _)| (path, scope))
        .collect();
    assert_eq!(
        scopes,
        [
            (Some(path("p")), Scope::READ),
            (Some(path("o")), Scope::READ),
            (Some(path("o/w")), Scope::ALL),
            (Some(path("o/w/r")), Scope::ALL),
            (Some(path("q")), Scope::WRITE),
        ]
    );
    let holders: Vec<&[usize]> = table
        .roots()
        .iter()
        .map(|root| root.holders.as_slice())
        .collect();
    assert_eq!(holders, [&[][..], &[], &[1], &[1, 2], &[]]);
}

/// A project's root that is an entry's own directory with no project's
/// `package.json` at or above it grants nothing on its own, and a flag
/// naming it joins its scope there; a path is in it by its text, whole
/// names only, and only where the root is so.
#[test]
fn an_unbounded_root_grants_only_what_a_flag_joins() {
    use std::collections::BTreeMap;

    use crate::{Authority, FsGrant, Grants};

    let dir = crate::test_support::TestDir::on_disk("unbounded_root");
    let at = |name: &str| dir.path().join(name);
    for name in ["p", "px"] {
        std::fs::create_dir_all(at(name)).unwrap();
    }
    let path = |name: &str| at(name).display().to_string();
    let flagged = |read: bool| {
        Authority::confined(Grants {
            fs: Some(FsGrant {
                temp: false,
                read: if read {
                    [checked(&at("p"))].into()
                } else {
                    BTreeMap::new()
                },
                write: BTreeMap::new(),
            }),
            ..Grants::default()
        })
    };
    let table = root_table(Some(&at("p")), true, Some(&flagged(false)));
    assert_eq!(table.project().scope_of(0), Scope::default());
    assert!(table.in_unbounded_root(&[&path("p"), &path("p/a/b")]));
    assert!(!table.in_unbounded_root(&[&path("px/a")]));
    assert!(!table.in_unbounded_root(&[&path("p/a"), &path("px/a")]));
    assert!(!table.in_unbounded_root(&[]));
    let joined = root_table(Some(&at("p")), true, Some(&flagged(true)));
    assert_eq!(joined.project().scope_of(0), Scope::READ);
    let bounded = root_table(Some(&at("p")), false, Some(&flagged(false)));
    assert_eq!(bounded.project().scope_of(0), Scope::READ);
    assert!(!bounded.in_unbounded_root(&[&path("p/a")]));
}

/// Unconfined, `/` holds everything, read and written, and the
/// project's root, inside it, can't be removed or moved through a
/// handle above it; nothing gains a scope.
#[test]
fn the_rule_holds_unconfined() {
    let roots = Table::of([
        Root::unopened("/p/proj", &[], Scope::ALL),
        Root::unopened("/", &[], Scope::ALL),
    ]);
    let held = Held::of(&roots, roots.project(), "/p").unwrap();
    assert_eq!(held.removable("/p/proj"), Err(HoldsARoot));
    assert_eq!(held.movable("/p/f", "/p/proj/f"), Ok(()));
    assert!(Held::of(&roots, roots.project(), "/").is_some());
    assert!(Held::of(&roots, roots.project(), "/q").is_none());
}

/// A granted path spells its root by its names, `.` and empty ones
/// dropped; one holding a `..`, which the kernel resolves after the
/// symlink before it, spells none.
#[test]
fn a_granted_path_spells_its_root_by_its_text() {
    use std::path::Path;
    for (granted, spelling) in [
        ("/a/b", Some("/a/b")),
        ("/a//./b/", Some("/a/b")),
        ("/", Some("/")),
        ("/a/../b", None),
        ("/a/..", None),
    ] {
        assert_eq!(
            spelled(Path::new(granted)).as_deref(),
            spelling,
            "{granted}"
        );
    }
}

/// `path` as an embedder grants it: with its real path now and the
/// identity of the directory there, or, when nothing is there, the path
/// itself and an identity no directory has.
fn checked(path: &std::path::Path) -> (std::path::PathBuf, crate::GrantedDir) {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let id = std::fs::metadata(&real).map_or(
        crate::file_id::FileId {
            dev: u64::MAX,
            ino: u64::MAX,
            born: None,
        },
        |metadata| crate::file_id::FileId::of(&metadata),
    );
    (path.to_path_buf(), crate::GrantedDir { real, id })
}

/// A granted path whose directory at its real path isn't the one it
/// named when it was granted, replaced since, is a root of its own held
/// as why, as a gone one is, in its place, its scope joining no other
/// root's: one replaced at its path; one naming the project's directory
/// by the identity of another, the project's root kept; and one whose
/// directory differs from the one it named only by its birth time. A
/// path whose directory is the one it named, by its real path, through
/// a symlink, or the project's, is its root, and so is one through a
/// symlink pointed since at another granted directory, which keeps its
/// own grants alone: the root is the real path read at the grant.
#[test]
fn a_root_replaced_since_its_grant_is_held_as_why() {
    use crate::{Authority, FsGrant, Grants};

    let dir = crate::test_support::TestDir::on_disk("root_replaced");
    let at = |name: &str| dir.path().join(name);
    for name in ["p", "r", "w", "x", "y"] {
        std::fs::create_dir_all(at(name)).unwrap();
    }
    std::os::unix::fs::symlink("w", at("to_w")).unwrap();
    std::os::unix::fs::symlink("w", at("still_w")).unwrap();
    let (r, to_w, still_w, x) = (
        checked(&at("r")),
        checked(&at("to_w")),
        checked(&at("still_w")),
        checked(&at("x")),
    );
    let p_as_x = (
        at("p"),
        crate::GrantedDir {
            real: at("p"),
            id: x.1.id,
        },
    );
    // a birth time no directory made since has
    let y = checked(&at("y"));
    let y_reborn = (
        y.0,
        crate::GrantedDir {
            id: crate::file_id::FileId {
                born: Some(std::time::UNIX_EPOCH),
                ..y.1.id
            },
            ..y.1
        },
    );
    // the swaps another process makes before the first import
    std::fs::rename(at("r"), at("r_before")).unwrap();
    std::fs::create_dir(at("r")).unwrap();
    std::fs::remove_file(at("to_w")).unwrap();
    std::os::unix::fs::symlink("x", at("to_w")).unwrap();
    let authority = Authority::confined(Grants {
        fs: Some(FsGrant {
            temp: false,
            read: [r, x, p_as_x, y_reborn].into(),
            write: [to_w, still_w, checked(&at("p"))].into(),
        }),
        ..Grants::default()
    });
    let table = root_table(Some(&at("p")), false, Some(&authority));
    let path = |name: &str| at(name).display().to_string();
    let shown = show(&table);
    let replaced = |name: &str| {
        Some(format!(
            "the directory granted as {} was replaced since the run started",
            path(name)
        ))
    };
    assert_eq!(
        shown,
        [
            (Some(path("p")), vec![], Scope::ALL, None),
            (None, vec![path("p")], Scope::READ, replaced("p")),
            (None, vec![path("r")], Scope::READ, replaced("r")),
            (Some(path("x")), vec![], Scope::READ, None),
            (None, vec![path("y")], Scope::READ, replaced("y")),
            (
                Some(path("w")),
                vec![path("still_w"), path("to_w")],
                Scope::WRITE,
                None
            ),
        ]
    );
}

/// A real path whose first granted path was refused, its directory
/// replaced since, is opened again for the next path granted as it,
/// which the directory there is the one it named: the refused root is
/// held as why, and the reopened one is the later path's alone. Two
/// paths name one real path by two directories only when the start's
/// reads raced a swap, as `b`'s does here.
#[test]
fn a_real_path_is_opened_again_after_its_first_path_is_refused() {
    use crate::{Authority, FsGrant, Grants};

    let dir = crate::test_support::TestDir::on_disk("root_reopened");
    let at = |name: &str| dir.path().join(name);
    for name in ["p", "a", "c"] {
        std::fs::create_dir_all(at(name)).unwrap();
    }
    std::os::unix::fs::symlink("a", at("b")).unwrap();
    // `b`'s real path read as `a`, and its identity `c`'s, a swap of the
    // two between the reads
    let b = (
        at("b"),
        crate::GrantedDir {
            real: at("a"),
            id: checked(&at("c")).1.id,
        },
    );
    let read = [checked(&at("a")), b].into();
    // the swap another process makes before the first import: `c`
    // moved to `a`, which is `b`'s directory alone
    std::fs::rename(at("a"), at("a_before")).unwrap();
    std::fs::rename(at("c"), at("a")).unwrap();
    let authority = Authority::confined(Grants {
        fs: Some(FsGrant {
            temp: false,
            read,
            write: std::collections::BTreeMap::new(),
        }),
        ..Grants::default()
    });
    let table = root_table(Some(&at("p")), false, Some(&authority));
    let path = |name: &str| at(name).display().to_string();
    let shown = show(&table);
    assert_eq!(
        shown,
        [
            (Some(path("p")), vec![], Scope::READ, None),
            (
                None,
                vec![path("a")],
                Scope::READ,
                Some(format!(
                    "the directory granted as {} was replaced since the run started",
                    path("a")
                ))
            ),
            (Some(path("a")), vec![path("b")], Scope::READ, None),
        ]
    );
}

/// A root holds another's directory by its descriptor as well as by
/// its real path's text: a directory beneath the root at the other's
/// real path is held, its identity read as it opened or after; one at
/// a path beneath the root that isn't there, as a swap between their
/// opens leaves it, or that a symlink reaches, is held by none but
/// itself; one that isn't open is held by the text alone; and a root
/// that isn't open holds nothing.
#[test]
fn a_root_holds_a_directory_beneath_its_descriptor() {
    use super::{Joined, holds_beneath, opened};

    let dir = crate::test_support::TestDir::on_disk("root_beneath");
    let at = |name: &str| dir.path().join(name);
    for name in ["r/in", "r/w", "elsewhere"] {
        std::fs::create_dir_all(at(name)).unwrap();
    }
    std::os::unix::fs::symlink("in", at("r/link")).unwrap();
    let joined = |real: &str, opened_at: &str, identify: bool| Joined {
        real: Some(at(real)),
        scope: Scope::READ,
        granted: Vec::new(),
        fd: opened(false, Some(&at(opened_at)), &[], identify),
    };
    let r = joined("r", "r", false);
    assert!(holds_beneath(&r, &r));
    for identify in [false, true] {
        assert!(holds_beneath(&r, &joined("r/in", "r/in", identify)));
        assert!(!holds_beneath(&r, &joined("r/w", "elsewhere", identify)));
        assert!(!holds_beneath(&r, &joined("r/link", "r/in", identify)));
    }
    assert!(holds_beneath(&r, &joined("r/gone", "r/gone", false)));
    assert!(!holds_beneath(
        &joined("r", "missing", false),
        &joined("r/in", "r/in", false)
    ));
    assert!(!holds_beneath(&joined("r/in", "r/in", false), &r));
}

/// A granted directory nests as it did when it was granted, by its real
/// path then, which the descriptors confirm as the table is made: one
/// moved since beneath a root, its symlink pointed along, is gone from
/// its real path, taking nothing of that root's scope; one moved out
/// from beneath a root since is gone too; and one beneath a root then
/// and now joins its scope.
#[test]
fn a_root_nests_as_its_directory_did_when_granted() {
    use crate::{Authority, FsGrant, Grants};

    let dir = crate::test_support::TestDir::on_disk("root_nests_at_start");
    let at = |name: &str| dir.path().join(name);
    for name in ["p", "r/in", "r/out", "fake/w", "away"] {
        std::fs::create_dir_all(at(name)).unwrap();
    }
    std::os::unix::fs::symlink("fake/w", at("wl")).unwrap();
    let authority = Authority::confined(Grants {
        fs: Some(FsGrant {
            temp: false,
            read: [checked(&at("r"))].into(),
            write: [
                checked(&at("wl")),
                checked(&at("r/in")),
                checked(&at("r/out")),
            ]
            .into(),
        }),
        ..Grants::default()
    });
    // the moves another process makes before the first import: `w`
    // beneath `r`, `wl` pointed along, and `out` from beneath it
    std::fs::rename(at("fake/w"), at("r/w")).unwrap();
    std::fs::remove_file(at("wl")).unwrap();
    std::os::unix::fs::symlink("r/w", at("wl")).unwrap();
    std::fs::rename(at("r/out"), at("away/out")).unwrap();
    let table = root_table(Some(&at("p")), false, Some(&authority));
    let path = |name: &str| at(name).display().to_string();
    let shown = show(&table);
    let gone = |granted: &str, real: &str| {
        let what = if granted == real {
            path(granted)
        } else {
            format!("{}, {},", path(granted), path(real))
        };
        Some(format!(
            "the directory granted as {what} is gone, or no longer a directory"
        ))
    };
    assert_eq!(
        shown,
        [
            (Some(path("p")), vec![], Scope::READ, None),
            (Some(path("r")), vec![], Scope::READ, None),
            (Some(path("r/in")), vec![], Scope::ALL, None),
            (
                Some(path("r/out")),
                vec![],
                Scope::ALL,
                gone("r/out", "r/out")
            ),
            (
                Some(path("fake/w")),
                vec![path("wl")],
                Scope::WRITE,
                gone("wl", "fake/w")
            ),
        ]
    );
}

/// The table: the project's root first, read; each granted directory a
/// root of its real path, the paths of one real path one root with its
/// scopes joined and each spelling kept; each root reading and writing
/// what every root holding it does, so write never implies read but a
/// directory written inside a read one is read; a granted path gone
/// before the table is made a root held as why; and unconfined, `/`,
/// read and written, holding every other.
#[test]
fn the_root_table_joins_each_real_path_s_grants() {
    use std::path::PathBuf;

    use crate::{Authority, FsGrant, Grants};

    let dir = crate::test_support::TestDir::on_disk("root_table");
    let at = |name: &str| dir.path().join(name);
    for name in ["p", "p/out", "w", "r"] {
        std::fs::create_dir_all(at(name)).unwrap();
    }
    std::os::unix::fs::symlink("w", at("to_w")).unwrap();
    let path = |name: &str| at(name).display().to_string();
    let grants = |read: &[PathBuf], write: &[PathBuf]| {
        Authority::confined(Grants {
            fs: Some(FsGrant {
                temp: false,
                read: read.iter().map(|path| checked(path)).collect(),
                write: write.iter().map(|path| checked(path)).collect(),
            }),
            ..Grants::default()
        })
    };
    let table = root_table(
        Some(&at("p")),
        false,
        Some(&grants(
            &[at("r"), at("p/./out"), at("missing")],
            &[at("p/out"), at("to_w"), at("w"), at("r/../w"), at("r")],
        )),
    );
    let shown: Vec<(Option<String>, Vec<String>, Scope, bool)> = show(&table)
        .into_iter()
        .map(|(path, granted, scope, why)| (path, granted, scope, why.is_none()))
        .collect();
    assert_eq!(
        shown,
        [
            (Some(path("p")), vec![], Scope::READ, true),
            (Some(path("missing")), vec![], Scope::READ, false),
            (Some(path("p/out")), vec![], Scope::ALL, true),
            (Some(path("r")), vec![], Scope::ALL, true),
            (Some(path("w")), vec![path("to_w")], Scope::WRITE, true),
        ]
    );
    assert!(
        table.roots()[1]
            .fd
            .as_ref()
            .is_err_and(|why| why.contains("is gone")),
        "{:?}",
        table.roots()[1].fd
    );
    let unconfined = root_table(Some(&at("p")), false, Some(&Authority::Unconfined));
    let shown: Vec<(Option<&str>, Scope, bool)> = unconfined
        .roots()
        .iter()
        .enumerate()
        .map(|(place, root)| {
            (
                root.path(),
                unconfined.project().scope_of(place),
                root.whole(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (Some(path("p").as_str()), Scope::ALL, false),
            (Some("/"), Scope::ALL, true)
        ]
    );
}

/// A root that can't be opened is held as why, naming the path it was
/// granted as and its real path, once when they're one path: gone when
/// its real path holds nothing or no directory, else the OS's reason.
#[test]
fn a_root_that_cant_open_names_its_path_once() {
    use std::path::Path;

    use super::opened;

    let dir = crate::test_support::TestDir::on_disk("root_unopened");
    let file = dir.path().join("f");
    std::fs::write(&file, "").unwrap();
    let link = dir.path().join("to_f");
    std::os::unix::fs::symlink("f", &link).unwrap();
    let why = |project: bool, real: &Path, granted: &Path| {
        opened(project, Some(real), &[granted], true).unwrap_err()
    };
    let (f, l) = (file.display(), link.display());
    for (why, expected) in [
        (
            why(false, &file, &file),
            format!("the directory granted as {f} is gone, or no longer a directory"),
        ),
        (
            why(false, &file, &link),
            format!("the directory granted as {l}, {f}, is gone, or no longer a directory"),
        ),
        (
            why(true, &file, &file),
            format!("the project's directory, {f}, is gone, or no longer a directory"),
        ),
        (
            why(false, &dir.path().join("missing"), &link),
            format!(
                "the directory granted as {l}, {}, is gone, or no longer a directory",
                dir.path().join("missing").display()
            ),
        ),
    ] {
        assert_eq!(why, expected);
    }
    // a symlink on a real path, one swapped in since it was read
    let why = why(false, &link, &link);
    assert!(
        why.starts_with(&format!("the directory granted as {l} can't be opened: ")),
        "{why}"
    );
}

/// The table of a run granted `--allow-write=/p/static` with its project at
/// `/p`, read, and `--allow-read=/x` outside it, with the view of a package
/// accepted `read: ["src", "static"], write: ["static/gen"]`.
fn package_roots(accepted: &crate::policy::PackageFsGrant) -> Table {
    use crate::host::native::Holder;
    let roots = Table::of([
        Root::unopened("/p", &[], Scope::READ),
        Root::unopened("/p/static", &["/link/static"], Scope::ALL),
        Root::unopened("/x", &[], Scope::READ),
    ]);
    let view = super::View::package(roots.roots(), roots.project(), "/p", accepted);
    roots.with_package(Holder::package(0).unwrap(), view)
}

/// A package's view has an entry at each directory it's accepted and at
/// each of the project's roots beneath one, on the deepest root holding it
/// by real path, of what it's accepted there and the project's view gives
/// that root, both; nothing where that's nothing, nothing outside the
/// project's root, and no scope shrinking going deeper.
#[test]
fn a_package_s_view_is_its_accepted_directories_where_the_run_reaches() {
    use super::Entry;
    use crate::host::native::Holder;
    use crate::policy::PackageFsGrant;
    let dirs = |dirs: &[&str]| dirs.iter().map(|dir| (*dir).to_owned()).collect::<Vec<_>>();
    let entry = |place: usize, beneath: &str, scope: Scope| Entry {
        place,
        beneath: beneath.to_owned(),
        scope,
    };
    let accepted = PackageFsGrant {
        read: dirs(&["src", "static"]),
        write: dirs(&["static/gen"]),
        temp: false,
    };
    let table = package_roots(&accepted);
    let view = table.view(Holder::package(0).unwrap());
    assert_eq!(
        view.entries().cloned().collect::<Vec<_>>(),
        [
            entry(0, "src", Scope::READ),
            entry(1, "", Scope::READ),
            entry(1, "gen", Scope::ALL),
        ]
    );
    assert!(!view.spellings());
    assert_eq!(view.scope_of(0), Scope::default());
    // a write accepted where the run reads only is nothing written
    let accepted = PackageFsGrant {
        read: dirs(&["."]),
        write: dirs(&["src"]),
        temp: false,
    };
    let table = package_roots(&accepted);
    let view = table.view(Holder::package(0).unwrap());
    assert_eq!(
        view.entries().cloned().collect::<Vec<_>>(),
        [
            entry(0, "", Scope::READ),
            entry(0, "src", Scope::READ),
            entry(1, "", Scope::READ),
        ]
    );
    assert_eq!(view.scope_of(0), Scope::READ);
    assert!(view.holds(table.roots(), "/p/anything"));
    assert!(!view.holds(table.roots(), "/x/a"));
    assert!(!view.holds(table.roots(), "/pp"));
    // a holder the run made no view for holds nothing
    assert_eq!(table.view(Holder::package(5).unwrap()).entries().count(), 0);
    assert_eq!(table.view(Holder::PROJECT).places().count(), 3);
}

/// A rename's gain is checked in the view of the handle's holder alone: a
/// package's accepted directories never refuse the project's rename, and
/// the roots' rule holds whoever's handle it is.
#[test]
fn a_rename_s_gain_is_the_holder_s_view_s_alone() {
    use crate::host::native::Holder;
    use crate::policy::PackageFsGrant;
    let accepted = PackageFsGrant {
        read: vec!["static".to_owned()],
        write: Vec::new(),
        temp: false,
    };
    let table = Table::of([
        Root::unopened("/p", &[], Scope::ALL),
        Root::unopened("/p/static/gen", &[], Scope::ALL),
    ]);
    let view = super::View::package(table.roots(), table.project(), "/p", &accepted);
    let table = table.with_package(Holder::package(0).unwrap(), view);
    let project = Held::of(&table, table.project(), "/p").unwrap();
    assert_eq!(project.movable("/p/secret/a", "/p/static/a"), Ok(()));
    assert_eq!(
        project.movable("/p/static/gen", "/p/x"),
        Err(MoveRefusal::HoldsARoot(RenameEnd::From))
    );
    let package = table.view(Holder::package(0).unwrap());
    let held = Held::of(&table, package, "/p").unwrap();
    assert_eq!(
        held.movable("/p/secret/a", "/p/static/a"),
        Err(MoveRefusal::GainsScope)
    );
    assert_eq!(
        held.movable("/p/static/gen", "/p/x"),
        Err(MoveRefusal::HoldsARoot(RenameEnd::From))
    );
    // no root beneath the directory: no check, since every directory a
    // package writes is one it reads
    assert!(Held::of(&table, package, "/p/static/a").is_none());
}

/// The project's view makes a temporary directory where the run grants
/// one, unconfined or by its fs grant's `temp`, and a package's where its
/// entry's `temp` accepts one too, never where only one of them does; the
/// view a holder the run made none for makes none.
#[test]
fn a_view_makes_a_temporary_directory_where_the_run_and_the_entry_both_do() {
    use crate::host::native::Holder;
    use crate::policy::{AcceptedGrants, AcceptedPackage, Installed, PackageFsGrant};
    use crate::{Authority, FsGrant, Grants};
    let dir = crate::test_support::TestDir::on_disk("view_temp");
    let project = dir.path().join("p");
    std::fs::create_dir_all(&project).unwrap();
    let confined = |run: bool, accepted: bool| Authority::Confined {
        project: Grants {
            fs: Some(FsGrant {
                temp: run,
                read: std::collections::BTreeMap::new(),
                write: std::collections::BTreeMap::new(),
            }),
            ..Grants::default()
        },
        packages: vec![AcceptedPackage {
            name: "dep".to_owned(),
            installed: Installed::At(project.join("node_modules/dep")),
            accepted: AcceptedGrants {
                fs: Some(PackageFsGrant {
                    read: vec!["src".to_owned()],
                    write: Vec::new(),
                    temp: accepted,
                }),
                ..AcceptedGrants::default()
            },
        }],
    };
    let package = Holder::package(0).unwrap();
    let temps = |authority: Option<&Authority>| {
        let table = root_table(Some(&project), false, authority);
        (table.project().temp(), table.view(package).temp())
    };
    assert_eq!(temps(Some(&confined(true, true))), (true, true));
    assert_eq!(temps(Some(&confined(true, false))), (true, false));
    assert_eq!(temps(Some(&confined(false, true))), (false, false));
    assert_eq!(temps(Some(&confined(false, false))), (false, false));
    assert_eq!(temps(Some(&Authority::Unconfined)), (true, false));
    assert_eq!(temps(Some(&Authority::default())), (false, false));
    assert_eq!(temps(None), (false, false));
    let table = root_table(Some(&project), false, Some(&confined(true, true)));
    assert!(!table.view(Holder::package(1).unwrap()).temp());
}
