use std::cell::RefCell;

use super::roots::{Root, Table};
use super::{
    Access, Failure, FsErrorKind, Handle, NOT_GRANTED, NoBeneath, Op, Scope, beneath_of, kind_of,
    op_failure, sys, to_absolute_lexical, to_lexical,
};
use crate::host::native::Holder;

/// A path leaving a handle names the absolute path its text does, read
/// against the handle's, `..` lexically and never above `/`.
#[test]
fn a_path_leaving_a_handle_names_its_absolute_path() {
    for (requested, handle, expected) in [
        ("../o/f", "/p/proj", "/p/o/f"),
        ("../../../../x", "/p/proj", "/x"),
        ("a/../../o", "/p/proj", "/p/o"),
        ("/a/./b/../c/", "/p/proj", "/a/c"),
        ("/", "/p/proj", "/"),
        ("..", "/", "/"),
    ] {
        assert_eq!(
            to_absolute_lexical(requested, handle),
            expected,
            "{requested} from {handle}"
        );
    }
}

/// What `failure` is, as data: its kind of error, and an `FsError`'s
/// kind and path, a `TypeError`'s message.
pub(super) fn shown(failure: Failure) -> (String, String) {
    match failure {
        Failure::Type(message) => ("TypeError".to_owned(), message),
        Failure::Unallocated(unallocated) => {
            ("RangeError".to_owned(), unallocated.message().to_owned())
        }
        Failure::Fs { kind, path, .. } => (kind.as_str().to_owned(), path),
        Failure::Mount { path, .. } => ("io_error mount".to_owned(), path),
        Failure::OutsideGranted { path, .. } => ("outside_root granted".to_owned(), path),
        Failure::NotGranted { path, .. } => (NOT_GRANTED.to_owned(), path),
        Failure::Plain(message) => ("Error".to_owned(), message),
        Failure::Thrown => ("thrown".to_owned(), String::new()),
    }
}

/// An op through a handle on a root that didn't open is `io_error`
/// naming the path it was given, beneath the handle, never the
/// handle's own directory.
#[test]
fn an_op_on_an_unopened_root_names_its_path() {
    let roots = RefCell::new(Table::of([Root::unopened("/r", &[], Scope::ALL)]));
    let op = Op {
        table: roots.borrow(),
        handle: Handle {
            root: 0,
            beneath: "h".to_owned(),
            scope: Scope::ALL,
            holder: Holder::PROJECT,
        },
        handle_path: "/r/h".to_owned(),
        boxed: false,
    };
    let end = op
        .resolve("a/b".to_owned(), Access::Read)
        .map_err(shown)
        .unwrap();
    assert_eq!(
        op.call(&end).map(|_| ()).map_err(shown),
        Err(("io_error".to_owned(), "/r/h/a/b".to_owned()))
    );
}

/// An op checked for a scope its handle lacks is refused even with no
/// path to name, naming the handle's own directory.
#[test]
fn a_check_without_paths_still_refuses_a_scope_the_handle_lacks() {
    let roots = RefCell::new(Table::of([Root::unopened("/r", &[], Scope::READ)]));
    let op = Op {
        table: roots.borrow(),
        handle: Handle {
            root: 0,
            beneath: "h".to_owned(),
            scope: Scope::READ,
            holder: Holder::PROJECT,
        },
        handle_path: "/r/h".to_owned(),
        boxed: false,
    };
    assert_eq!(
        op.check(Access::Write, &[], false).map_err(shown),
        Err(("not_granted".to_owned(), "/r/h".to_owned()))
    );
    assert!(op.check(Access::Read, &[], false).is_ok());
}

/// A path's `..` resolves by its text, as the Node module's
/// `to_lexical_path` resolves it: a climb above the handle, or an
/// absolute path, is `outside_root` naming the path as requested; an
/// emptied path is the handle's own directory, `.`; a trailing `/`,
/// `/.`, or `/..` asks for a directory, but not of the handle's own.
#[test]
fn a_path_resolves_by_its_text_beneath_its_handle() {
    let rel = |requested: &str| {
        to_lexical(requested, "/h")
            .map(|lexical| (lexical.rel(), lexical.path_beneath("/h")))
            .map_err(|fault| shown(fault.into()))
    };
    for (requested, expected) in [
        ("a", ("a", "/h/a")),
        ("a/b", ("a/b", "/h/a/b")),
        ("", (".", "/h")),
        (".", (".", "/h")),
        ("a/..", (".", "/h")),
        ("./a//b/.", ("a/b/", "/h/a/b")),
        ("a/", ("a/", "/h/a")),
        ("a/b/..", ("a/", "/h/a")),
        ("a/../b", ("b", "/h/b")),
    ] {
        assert_eq!(
            rel(requested),
            Ok((expected.0.to_owned(), expected.1.to_owned())),
            "{requested}"
        );
    }
    for requested in ["..", "../h/a", "a/../..", "/h/a", "/"] {
        assert_eq!(
            rel(requested),
            Err(("outside_root".to_owned(), requested.to_owned())),
            "{requested}"
        );
    }
    assert_eq!(
        to_lexical("a", "/")
            .map(|lexical| lexical.path_beneath("/"))
            .ok(),
        Some("/a".to_owned())
    );
}

/// A path the kernel named beneath a root is its text, and none is no
/// path beneath the root, its reason naming no path outside it; one
/// that isn't UTF-8 is named by the root's path and its escapes.
#[test]
fn a_real_path_is_named_beneath_its_root() {
    use std::os::unix::ffi::OsStringExt as _;
    assert_eq!(beneath_of("/p", Some("".into())), Ok(String::new()));
    assert_eq!(beneath_of("/p", Some("a/b".into())), Ok("a/b".to_owned()));
    let left = beneath_of("/p", None).unwrap_err();
    assert_eq!(left, NoBeneath::Left("/p".to_owned()));
    assert!(left.to_string().contains("left the root /p"), "{left}");
    let unnamed =
        beneath_of("/p", Some(std::ffi::OsString::from_vec(b"\xff".to_vec()))).unwrap_err();
    assert_eq!(unnamed, NoBeneath::NotUtf8("/p/\u{fffd}".to_owned()));
    assert_eq!(unnamed.to_string(), "the real path /p/\u{fffd} isn't UTF-8");
}

/// A failure whose text is longer than V8's longest string still throws,
/// a `RangeError` as the language throws one, where V8 would make no
/// string and throw nothing, and the call would end with no exception
/// pending, its promise fulfilled: an `FsError`'s cause, and a
/// `TypeError`'s or an `Error`'s message. Each text is a zeroed
/// allocation never written, so it costs no memory to speak of.
#[test]
fn a_failure_longer_than_a_string_still_throws() {
    use deno_core::{JsRuntime, RuntimeOptions};

    use super::super::error_class::{DeclaredFamily, FS_ERROR};
    use super::throw;
    use crate::Authority;
    use crate::host::HostData;
    use crate::host::later::testing::event_loop;
    use crate::runtime_state::testing::run_state;

    // longer than V8's longest string
    let long = || String::from_utf8(vec![0; v8::String::MAX_LENGTH + 1]).unwrap();
    // V8 posts a task with a delay to it where the machine is loaded, and aborts with none
    let event_loop = event_loop();
    let _entered = event_loop.enter();
    let mut runtime = JsRuntime::new(RuntimeOptions::default());
    let state = run_state(&runtime, Authority::default(), HostData::default());
    deno_core::scope!(scope, &mut runtime);
    let global = scope.get_current_context().global(scope);
    let key = v8::String::new(scope, "Error").unwrap();
    let error = global.get(scope, key.into()).unwrap();
    v8::tc_scope!(let tc, scope);
    state.classes.hand_over(tc, error);
    let failures = [
        (
            "an FsError's cause",
            Failure::Fs {
                kind: FsErrorKind::IoError,
                path: "/p".to_owned(),
                cause: Some(long()),
            },
        ),
        ("a TypeError's message", Failure::Type(long())),
        ("an Error's message", Failure::Plain(long())),
    ];
    for (what, failure) in failures {
        throw(
            &state,
            tc,
            Some(DeclaredFamily::for_test(&FS_ERROR)),
            failure,
        );
        let thrown = tc.exception().map(|thrown| thrown.to_rust_string_lossy(tc));
        assert_eq!(
            thrown.as_deref(),
            Some("RangeError: Invalid string length"),
            "{what}"
        );
        tc.reset();
    }
}

/// An op's failure: leaving the handle, or the handle's own directory
/// reached through a symlink, is `outside_root` naming the path as
/// requested; any other error is its kind, naming the absolute path.
#[test]
fn an_op_s_failure_is_named_as_the_node_module_names_it() {
    let os = |code| std::io::Error::from_raw_os_error(code);
    let failure = |error| shown(op_failure(error, "x/../y", "/h", "/h/y"));
    let outside = ("outside_root".to_owned(), "x/../y".to_owned());
    assert_eq!(failure(sys::OpError::Target(os(libc::EXDEV))), outside);
    assert_eq!(failure(sys::OpError::Handle(os(libc::EXDEV))), outside);
    assert_eq!(failure(sys::OpError::Handle(os(libc::ELOOP))), outside);
    assert_eq!(
        failure(sys::OpError::Target(os(libc::ELOOP))),
        ("io_error".to_owned(), "/h/y".to_owned())
    );
    assert_eq!(
        failure(sys::OpError::Handle(os(libc::ENOTDIR))),
        ("not_a_directory".to_owned(), "/h/y".to_owned())
    );
    for (code, kind) in [
        (libc::ENOENT, "not_found"),
        (libc::EEXIST, "already_exists"),
        (libc::EACCES, "permission_denied"),
        (libc::EPERM, "permission_denied"),
        (libc::ENOTDIR, "not_a_directory"),
        (libc::EISDIR, "is_a_directory"),
        (libc::ENOTEMPTY, "not_empty"),
        (libc::ENOSPC, "no_space"),
        (libc::EDQUOT, "io_error"),
        (libc::EAGAIN, "io_error"),
        (libc::ENAMETOOLONG, "io_error"),
        (libc::EXDEV, "io_error"),
        (libc::EROFS, "io_error"),
    ] {
        assert_eq!(kind_of(&os(code)).as_str(), kind, "{code}");
    }
    let unsupported = std::io::Error::new(std::io::ErrorKind::Unsupported, "no openat2");
    assert_eq!(kind_of(&unsupported).as_str(), "io_error");
}

/// The kinds an `FsError` of the host can carry are the ones the Node
/// module's `FsErrorKind` declares in `fs_error.ts`, so neither side has
/// a kind the other lacks.
#[test]
fn the_error_kinds_are_the_node_module_s() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/fs_error.ts");
    let source = std::fs::read_to_string(&path).unwrap();
    let declared = source
        .split_once("export type FsErrorKind =")
        .and_then(|(_, rest)| rest.split_once(';'))
        .map(|(union, _)| union)
        .unwrap();
    let node: Vec<&str> = declared
        .split('|')
        .map(|member| member.trim().trim_matches('\''))
        .filter(|member| !member.is_empty())
        .collect();
    let host: Vec<&str> = FsErrorKind::ALL.iter().map(|kind| kind.as_str()).collect();
    let unique = |kinds: &[&str]| {
        kinds
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    assert_eq!(unique(&node), node.len(), "{node:?}");
    assert_eq!(unique(&host), host.len(), "{host:?}");
    let (mut node, mut host) = (node, host);
    node.sort_unstable();
    host.sort_unstable();
    assert_eq!(host, node);
}
