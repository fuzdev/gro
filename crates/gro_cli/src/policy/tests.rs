//! `gro policy`'s printed listing and its exit codes.

use std::path::PathBuf;

use gro_runtime::policy::listing::{PackageCopy, Unacceptable};

use super::*;

/// `capabilities` as a set.
fn set(capabilities: &[Capability]) -> Capabilities {
    capabilities.iter().copied().collect()
}

/// A listed package.
fn listed(name: &str, capabilities: &[Capability]) -> Listed {
    Listed {
        name: name.to_owned(),
        capabilities: set(capabilities),
    }
}

/// Every group prints, in order, each name and path escaped and a path
/// beneath the project shown relative to it, then what was read, what
/// wasn't, and what the listing doesn't see.
#[test]
fn a_listing_prints_each_group() {
    let root = PathBuf::from("/p");
    let listing = PolicyListing {
        accepted_named: vec![listed("a", &[Capability::Args, Capability::Stdout])],
        accepted_unnamed: vec![
            (listed("b", &[Capability::Exit]), Unnamed::Read),
            (listed("c", &[Capability::Stderr]), Unnamed::NotInstalled),
            (
                listed("d", &[Capability::Args]),
                Unnamed::Unread(Box::new(ResolveErrorKind::InvalidPackageName)),
            ),
        ],
        named_unaccepted: vec![
            listed("a", &[Capability::Fs, Capability::Spawn]),
            listed("e\u{1b}[2J", &[Capability::Exit]),
        ],
        unacceptable: vec![
            Unacceptable {
                name: "f".to_owned(),
                root: PathBuf::from("/p/node_modules/e/node_modules/f"),
                capabilities: set(&[Capability::Args]),
                why: Unnameable::NotAtName,
            },
            Unacceptable {
                name: "g\u{1b}h".to_owned(),
                root: PathBuf::from("/elsewhere/node_modules/g\u{1b}h"),
                capabilities: set(&[Capability::Env]),
                why: Unnameable::Name,
            },
        ],
        computed: vec!["a".to_owned(), "\u{202e}z".to_owned()],
    };
    let census = Census {
        copies: Vec::<PackageCopy>::new(),
        packages: 12,
        files: 340,
        not_read: NotRead {
            links: 1,
            dangling: 2,
            holding_project: 1,
            unlistable: 2,
            too_large: 1,
            unparsed: 3,
            unreadable: 1,
        },
    };
    assert_eq!(
        render(&listing, Some(&census), &root),
        format!(
            "accepted and named:
  a: args, stdout
accepted, named by no file read:
  b: exit
  c: stderr (not installed)
  d: args (not found: it is not a valid package name: a name can't start with '.' or hold \
         '%' or '\\', and a scoped one is '@scope/name')
named, not accepted:
  a: fs, spawn
  e\\u{{1b}}[2J: exit
  (fs and spawn can't be accepted for a package yet)
named by a copy no entry can accept:
  f at node_modules/e/node_modules/f: args
  g\\u{{1b}}h at /elsewhere/node_modules/g\\u{{1b}}h: env (no entry can name the package, since a key is a \
         package's whole name, with no subpath, '>', '*', or whitespace)
unknown, an import() of a computed name:
  a, \\u{{202e}}z
read 340 files of 12 packages in node_modules; not read: 1 link it doesn't follow, to \
         nothing it read, 2 top-level links that lead to no directory, 1 top-level link to the \
         project, its node_modules, or a directory above them, 2 directories that can't be \
         listed, 1 file over 16 MiB, 3 files that don't parse as a module, 1 file that can't be \
         read
{REVIEW_SIGNAL}"
        )
    );
}

/// With nothing accepted or named, a line says so, and with everything
/// read, no count of what wasn't.
#[test]
fn an_empty_listing_says_so() {
    let census = Census {
        packages: 1,
        files: 1,
        ..Census::default()
    };
    assert_eq!(
        render(&PolicyListing::default(), Some(&census), Path::new("/p")),
        format!(
            "gro.policy.json accepts no package, and no package's files name a host module that \
         needs a grant
read 1 file of 1 package in node_modules
{REVIEW_SIGNAL}"
        )
    );
}

/// With no `node_modules`, the summary says so, and an accepted package is
/// listed as not installed.
#[test]
fn no_node_modules_says_so() {
    let listing = PolicyListing {
        accepted_unnamed: vec![(listed("a", &[Capability::Args]), Unnamed::NotInstalled)],
        ..PolicyListing::default()
    };
    assert_eq!(
        render(&listing, None, Path::new("/p")),
        format!(
            "accepted, named by no file read:
  a: args (not installed)
the project has no node_modules, so no package's files were read
{REVIEW_SIGNAL}"
        )
    );
}

/// With nothing accepted or named, the line saying so comes before the
/// packages with a computed `import()`.
#[test]
fn the_empty_line_comes_before_the_unknown_ones() {
    let listing = PolicyListing {
        computed: vec!["vite".to_owned()],
        ..PolicyListing::default()
    };
    assert_eq!(
        render(&listing, Some(&Census::default()), Path::new("/p")),
        format!(
            "gro.policy.json accepts no package, and no package's files name a host module that \
             needs a grant
unknown, an import() of a computed name:
  vite
read 0 files of 0 packages in node_modules
{REVIEW_SIGNAL}"
        )
    );
}

/// The last line says what the listing is and what gets past it.
#[test]
fn the_last_line_names_what_gets_past_it() {
    assert_eq!(
        REVIEW_SIGNAL,
        "a review signal: it lists what each package's own files import by name, and doesn't \
         list what a package is handed, by a call or another's re-export, what a computed \
         import() or a patched intrinsic reaches, or a file changed after it ran"
    );
}

/// Each refusal before a listing exits 2, but a tree that can't be read,
/// which exits 1.
#[test]
fn a_refusal_exits_by_whose_change_it_needs() {
    let census = CensusError {
        dir: PathBuf::from("/p/node_modules/a"),
        source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    };
    for (error, code, text) in [
        (
            ListingError::NoPackageJson(PathBuf::from("/p\u{1b}")),
            EXIT_USAGE,
            "gro policy lists the packages of the project at the working directory, and \
             /p\\u{1b} holds no package.json",
        ),
        (
            ListingError::TypeMarker(PathBuf::from("/p/package.json")),
            EXIT_USAGE,
            "gro policy lists the packages of the project at the working directory, and \
             /p/package.json only marks a module type, as no project's package.json does",
        ),
        (
            ListingError::Project(ResolveErrorKind::NoPackageJson(PathBuf::from("/p"))),
            EXIT_USAGE,
            &*format!(
                "gro policy can't read the project: {}",
                ResolveErrorKind::NoPackageJson(PathBuf::from("/p"))
            ),
        ),
        (
            ListingError::Project(ResolveErrorKind::Io {
                path: PathBuf::from("/p/package.json"),
                kind: std::io::ErrorKind::PermissionDenied,
                message: "denied\u{7}".to_owned(),
            }),
            EXIT_FAILURE,
            "gro policy can't read the project: failed to read /p/package.json: denied\\u{7}",
        ),
        (
            ListingError::Census(census),
            EXIT_FAILURE,
            "gro policy can't list /p/node_modules/a: permission denied",
        ),
    ] {
        assert_eq!(
            (error.to_string(), error.exit_code()),
            (text.replace("gro ", &format!("{BINARY_NAME} ")), code)
        );
    }
}
