use super::super::roots::Table;
use super::super::tests::shown;
use super::{Access, Failure, FsErrorKind, Root, Scope, find_roots, scope_needed, sys, walk};
use crate::FsNeed;
use crate::host::native::Holder;

/// A root at `path`, never opened, reading and writing.
fn root(path: &str) -> (Root, Scope) {
    scoped(path, &[], Scope::ALL)
}

/// A root at `path`, never opened, granted as `granted` too, doing what
/// `scope` says.
fn scoped(path: &str, granted: &[&str], scope: Scope) -> (Root, Scope) {
    Root::unopened(path, granted, scope)
}

/// An absolute path walks as Node's `realpath` walks it, over a tree of
/// roots `/p` and `/p/inner` where `link` is a symlink to `a/b`, `f` a
/// file, `missing` nothing, and `out` a symlink out of its root: a `..`
/// follows the symlink before it and needs a directory there, a `..`
/// above a root is taken off the text and can come back into one, the
/// longest root that holds a step's names opens it, and the kernel is
/// never handed a `..`.
#[test]
fn a_path_walks_its_dot_dots_after_the_symlinks_before_them() {
    let roots = Table::of([
        root("/p"),
        root("/p/inner"),
        Root::unplaced(&[], Scope::ALL),
    ]);
    let walked = |path: &str, opened: sys::Opened| {
        let mut opens = Vec::new();
        let result = walk(
            roots.roots(),
            roots.project(),
            Holder::PROJECT,
            path,
            "fs.open_dir",
            opened,
            Scope::ALL,
            |root, _base, rel, step| {
                opens.push(format!("{}:{rel}", root.handle_base()));
                let names: Vec<&str> = rel.split('/').filter(|name| !name.is_empty()).collect();
                assert!(!names.contains(&".."), "{path} handed the kernel {rel}");
                let mut real: Vec<&str> = root
                    .handle_base()
                    .split('/')
                    .filter(|name| !name.is_empty())
                    .collect();
                for (at, name) in names.iter().enumerate() {
                    let last = at + 1 == names.len();
                    match *name {
                        "." => {}
                        "link" => real.extend(["a", "b"]),
                        "missing" => {
                            return Err(Failure::Fs {
                                kind: FsErrorKind::NotFound,
                                path: path.to_owned(),
                                cause: None,
                            });
                        }
                        "f" if !last
                            || rel.ends_with('/')
                            || matches!(step, sys::Opened::Directory) =>
                        {
                            return Err(Failure::Fs {
                                kind: FsErrorKind::NotADirectory,
                                path: path.to_owned(),
                                cause: None,
                            });
                        }
                        "out" => return Err(Failure::left_by_link(path, Holder::PROJECT)),
                        name => real.push(name),
                    }
                }
                let real = format!("/{}", real.join("/"));
                let beneath = real
                    .strip_prefix(root.handle_base())
                    .expect("the fake stays beneath its root");
                Ok(beneath.trim_start_matches('/').to_owned())
            },
        );
        (
            result
                .map(|reached| (reached.place, reached.beneath))
                .map_err(shown),
            opens,
        )
    };
    for (path, expected, opens) in [
        ("/p", (0, ""), &["/p:."][..]),
        ("/p/", (0, ""), &["/p:."]),
        ("/p/a/b", (0, "a/b"), &["/p:a/b"]),
        ("/p/a/./b/", (0, "a/b"), &["/p:a/b/"]),
        ("/p/a/..", (0, ""), &["/p:a", "/p:."]),
        ("/p/link/..", (0, "a"), &["/p:link", "/p:a"]),
        ("/p/link/../c/", (0, "a/c"), &["/p:link", "/p:a/c/"]),
        ("/p/a/b/../../c", (0, "c"), &["/p:a/b", "/p:c"]),
        ("/p/a/../link/..", (0, "a"), &["/p:a", "/p:link", "/p:a"]),
        ("/p/a/../../p/x", (0, "x"), &["/p:a", "/p:x"]),
        ("/p/inner/x", (1, "x"), &["/p/inner:x"]),
        ("/p/inner", (1, ""), &["/p/inner:."]),
        ("/p/inner/../x", (0, "x"), &["/p/inner:.", "/p:x"]),
        ("/../p/a", (0, "a"), &["/p:a"]),
        ("/p/f", (0, "f"), &["/p:f"]),
    ] {
        assert_eq!(
            walked(path, sys::Opened::Entry),
            (
                Ok((expected.0, expected.1.to_owned())),
                opens.iter().map(|open| (*open).to_owned()).collect()
            ),
            "{path}"
        );
    }
    for (path, kind) in [
        ("/", "not_granted"),
        ("/q", "not_granted"),
        ("/pp", "not_granted"),
        ("/pinner", "not_granted"),
        ("/p/..", "not_granted"),
        ("/q/../p/a", "not_granted"),
        ("/p/a/../../q", "not_granted"),
        ("/p/out/..", "not_granted"),
        ("/p/missing/..", "not_found"),
        ("/p/f/..", "not_a_directory"),
        ("/p/f/", "not_a_directory"),
    ] {
        assert_eq!(
            walked(path, sys::Opened::Entry).0,
            Err((kind.to_owned(), path.to_owned())),
            "{path}"
        );
    }
    // a step whose names no root holds is refused before anything opens
    assert_eq!(
        walked("/q/../p/a", sys::Opened::Entry).1,
        Vec::<String>::new()
    );
    assert_eq!(
        walked("/p/f", sys::Opened::Directory).0,
        Err(("not_a_directory".to_owned(), "/p/f".to_owned()))
    );
    assert_eq!(
        walked("p/a", sys::Opened::Entry).0,
        Err((
            "TypeError".to_owned(),
            "fs.open_dir takes an absolute path: p/a".to_owned()
        ))
    );
}

/// A refused walk names the path as asked, whatever step it was
/// refused at, a directory step's, the names before a `..` included, or
/// an entry's: one no root holds needs a grant to read, a root that
/// holds the names but doesn't do what's needed changing nothing; one
/// that left every root holding it through a symlink needs the link
/// kept within its root or its target opened, the open's refusal.
#[test]
fn a_refused_walk_needs_a_grant_to_read_or_a_link_kept_in_its_root() {
    let roots = Table::of([root("/p"), scoped("/w", &[], Scope::WRITE)]);
    let needed = |path: &str, opened: sys::Opened, need: Scope| match walk(
        roots.roots(),
        roots.project(),
        Holder::PROJECT,
        path,
        "fs.real_path",
        opened,
        need,
        |_, _, rel, _| match rel.as_str() {
            "out" | "out/" => Err(Failure::left_by_link(path, Holder::PROJECT)),
            "." => Ok(String::new()),
            _ => Ok(rel),
        },
    ) {
        Err(Failure::NotGranted {
            path: refused,
            need,
            ..
        }) => {
            assert_eq!(refused, path, "the refusal names the path as asked");
            need
        }
        _ => panic!("{path} wasn't refused"),
    };
    let (directory, entry) = (sys::Opened::Directory, sys::Opened::Entry);
    for (path, opened, need) in [
        ("/q/a", directory, Scope::ALL),
        ("/q/a/", directory, Scope::ALL),
        ("/q/a", entry, Scope::READ),
        ("/q/../p/a", entry, Scope::READ),
        ("/usr/../etc", directory, Scope::ALL),
        ("/p/../etc", directory, Scope::ALL),
        ("/", entry, Scope::READ),
        ("/w/a/f.txt", entry, Scope::READ),
        ("/w/out", entry, Scope::READ),
    ] {
        assert_eq!(needed(path, opened, need), Some(FsNeed::Read), "{path}");
    }
    for (path, opened, need) in [
        ("/p/out", directory, Scope::ALL),
        ("/p/out/", directory, Scope::ALL),
        ("/p/out", entry, Scope::READ),
        ("/p/out/..", entry, Scope::READ),
        ("/p/out/../a", directory, Scope::ALL),
    ] {
        assert_eq!(
            needed(path, opened, need),
            Some(FsNeed::LinkTarget),
            "{path}"
        );
    }
}

/// An op a handle's scope lacks needs a handle `fs.open_dir` makes on
/// a root doing it that holds every one of the op's targets by its
/// text, by its real path or a path it was granted as; else a grant of
/// what it lacks.
#[test]
fn a_scope_refusal_needs_a_handle_on_a_root_that_grants_it() {
    let roots = Table::of([
        scoped("/p", &[], Scope::READ),
        scoped("/p/out", &[], Scope::ALL),
        scoped("/p/out/deeper", &[], Scope::ALL),
        scoped("/data/w", &["/w"], Scope::WRITE),
        scoped("/data/w/sub", &[], Scope::ALL),
    ]);
    let needed = |targets: &[&str], need: Scope| {
        let access = if need.write {
            Access::Write
        } else {
            Access::Read
        };
        scope_needed(roots.roots(), roots.project(), targets, access)
    };
    let (open_dir, read, write) = (FsNeed::OpenDir, FsNeed::Read, FsNeed::Write);
    for (targets, need, expected) in [
        (&["/p/out/x"][..], Scope::WRITE, &open_dir),
        (&["/p/out"], Scope::WRITE, &open_dir),
        (&["/p/out/deeper/x"], Scope::WRITE, &open_dir),
        (&["/p/outer/x"], Scope::WRITE, &write),
        (&["/p/x"], Scope::WRITE, &write),
        (&["/w/x"], Scope::WRITE, &open_dir),
        (&["/data/w/sub/x"], Scope::READ, &open_dir),
        (&["/data/w/x"], Scope::READ, &read),
        (&["/p/x"], Scope::READ, &open_dir),
        // every target held by one root doing the need
        (&["/p/out/a", "/p/out/b"], Scope::WRITE, &open_dir),
        (&["/p/out/deeper/a", "/p/out/b"], Scope::WRITE, &open_dir),
        (&["/p/out/a", "/w/b"], Scope::WRITE, &write),
        (&["/p/src/a", "/p/out/b"], Scope::WRITE, &write),
        (&["/p/out/b", "/p/src/a"], Scope::WRITE, &write),
        (&[], Scope::WRITE, &write),
    ] {
        assert_eq!(&needed(targets, need), expected, "{targets:?}");
    }
}

/// A root holds a path by its real path or a path it was granted as,
/// the longest first, each with the rest beneath it, and only when its
/// scope meets the need: a root only written holds nothing for a read.
#[test]
fn roots_hold_a_path_by_any_spelling_the_longest_first() {
    let roots = Table::of([
        scoped("/p", &[], Scope::READ),
        scoped("/data/home/u/c", &["/home/u/c"], Scope::READ),
        scoped("/p/out", &[], Scope::WRITE),
        scoped("/p/out/both", &["/link"], Scope::ALL),
        Root::unplaced(&["/gone"], Scope::READ),
    ]);
    let held = |path: &str, need: Scope| {
        let names: Vec<String> = path
            .split('/')
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        find_roots(roots.roots(), roots.project(), &names, false, need)
            .into_iter()
            .map(|found| (found.place, found.rel))
            .collect::<Vec<_>>()
    };
    let owned = |found: &[(usize, &str)]| {
        found
            .iter()
            .map(|(index, rel)| (*index, (*rel).to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(held("/p/a", Scope::ALL), owned(&[(0, "a")]));
    assert_eq!(held("/p", Scope::READ), owned(&[(0, ".")]));
    assert_eq!(
        held("/p/out/x", Scope::ALL),
        owned(&[(2, "x"), (0, "out/x")])
    );
    assert_eq!(held("/p/out/x", Scope::READ), owned(&[(0, "out/x")]));
    assert_eq!(held("/p/out/x", Scope::WRITE), owned(&[(2, "x")]));
    assert_eq!(
        held("/p/out/both/y", Scope::READ),
        owned(&[(3, "y"), (0, "out/both/y")])
    );
    assert_eq!(held("/link/y", Scope::WRITE), owned(&[(3, "y")]));
    assert_eq!(held("/home/u/c/d", Scope::READ), owned(&[(1, "d")]));
    assert_eq!(held("/data/home/u/c", Scope::READ), owned(&[(1, ".")]));
    assert_eq!(held("/home/u", Scope::READ), owned(&[]));
    assert_eq!(held("/home/u/cc", Scope::READ), owned(&[]));
    assert_eq!(held("/gone/x", Scope::READ), owned(&[(4, "x")]));
    assert_eq!(held("/", Scope::ALL), owned(&[]));
}

/// A step that leaves the longest root holding it by a symlink is opened
/// beneath the next longest, so a root inside another refuses nothing
/// the outer one reaches, and the entry is the outer root's; one that
/// leaves every root is `not_granted`, needing the link kept within its
/// root, and any other failure ends the walk at the first root.
#[test]
fn a_step_out_of_an_inner_root_falls_back_to_the_outer() {
    let roots = Table::of([root("/p"), root("/p/in")]);
    let walked = |path: &str| {
        let mut opens = Vec::new();
        let result = walk(
            roots.roots(),
            roots.project(),
            Holder::PROJECT,
            path,
            "fs.open_dir",
            sys::Opened::Entry,
            Scope::ALL,
            |root, _base, rel, _| {
                opens.push(format!("{}:{rel}", root.handle_base()));
                match (root.handle_base(), rel.as_str()) {
                    // `up`, a symlink to `../x`, leaves `/p/in` into
                    // `/p`, and `out` leaves both
                    ("/p/in", "up") | (_, "in/out" | "out") => {
                        Err(Failure::left_by_link(path, Holder::PROJECT))
                    }
                    ("/p", "in/up") => Ok("x".to_owned()),
                    (_, "missing") => Err(Failure::Fs {
                        kind: FsErrorKind::NotFound,
                        path: path.to_owned(),
                        cause: None,
                    }),
                    (_, rel) => Ok(rel.to_owned()),
                }
            },
        );
        (
            result
                .map(|reached| (reached.place, reached.beneath))
                .map_err(|failure| {
                    let need = match &failure {
                        Failure::NotGranted { need, .. } => *need,
                        _ => None,
                    };
                    (shown(failure), need)
                }),
            opens,
        )
    };
    assert_eq!(
        walked("/p/in/up"),
        (
            Ok((0, "x".to_owned())),
            vec!["/p/in:up".to_owned(), "/p:in/up".to_owned()]
        )
    );
    assert_eq!(
        walked("/p/in/out"),
        (
            Err((
                ("not_granted".to_owned(), "/p/in/out".to_owned()),
                Some(FsNeed::LinkTarget)
            )),
            vec!["/p/in:out".to_owned(), "/p:in/out".to_owned()]
        )
    );
    assert_eq!(
        walked("/p/in/missing"),
        (
            Err((("not_found".to_owned(), "/p/in/missing".to_owned()), None)),
            vec!["/p/in:missing".to_owned()]
        )
    );
}
