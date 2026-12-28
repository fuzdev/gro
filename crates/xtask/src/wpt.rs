//! The web-platform-tests the runtime is held to (`gro_cli`'s `tests/wpt.rs`
//! and `tests/net_helper/served.rs`): upstream's files at a pinned commit, none
//! of them kept in the repo.
//!
//! The pin ([`PIN`]) names the repository, one commit of it, the directories
//! whose `.any.js` files are run, the tests run against upstream's own server
//! (`served`), and the other files those need, the server's among them.
//! [`ensure`] writes exactly those files under `target/wpt/files/` ([`DIR`])
//! and what they are to `target/wpt/ready.json`, the pin's text and each file's git
//! object id, holding a lock on `target/wpt/`. They come from git objects,
//! never a working tree, whose edits would be tested in upstream's name: from
//! the checkout's sibling `../wpt` when it holds the commit and every file,
//! and otherwise from the pinned repository, by a fetch of that commit alone
//! with no blob but the files'.
//!
//! The commit's id is the check: git holds each tree and each file to the id
//! that names it in what it fetches, and each file is hashed once more after
//! it's written, and again by each later [`ensure`], which writes them all
//! anew when one differs or the pin has changed. The tests refuse to run
//! without files that match the pin, naming the command that makes them.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use gro_bench::git::git_command;
use gro_bench::lock::{LockIoError, lock_dir_blocking};
use serde_json::Value;

use crate::cmd::StepResult;
use crate::error::{InputStage, XtaskError};

/// The pin, relative to the root.
pub const PIN: &str = "crates/gro_cli/tests/wpt/pin.json";

/// Where the files go, relative to the root.
pub const DIR: &str = "target/wpt";

/// A pinned directory's files that are tests; its others are named in the
/// pin's `files` when a test needs them.
const TEST_SUFFIX: &str = ".any.js";

/// How long a fetch that failed waits before each time it's tried again.
const PAUSES: &[Duration] = &[Duration::from_secs(1), Duration::from_secs(5)];

/// What [`PIN`] names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pin {
    /// The repository.
    url: String,
    /// The commit, by its full id.
    commit: String,
    /// The directories whose [`TEST_SUFFIX`] files are run, each without its
    /// subdirectories.
    dirs: Vec<String>,
    /// The other files, the ones the pin names as `served` among them.
    files: Vec<String>,
}

fn refused(message: impl Into<String>) -> XtaskError {
    XtaskError::Input {
        stage: InputStage::Wpt,
        message: message.into(),
    }
}

impl Pin {
    /// Parses a pin's text, refusing one with a member missing or unknown, a
    /// commit that isn't a full id, or a path that isn't a plain one.
    fn parse(text: &str) -> Result<Self, XtaskError> {
        let bad = |what: &str| refused(format!("{PIN} {what}"));
        let value: Value =
            serde_json::from_str(text).map_err(|error| bad(&format!("isn't JSON: {error}")))?;
        let object = value.as_object().ok_or_else(|| bad("isn't an object"))?;
        if let Some(name) = object
            .keys()
            .find(|name| !["url", "commit", "dirs", "files", "served"].contains(&name.as_str()))
        {
            return Err(bad(&format!("has an unknown member `{name}`")));
        }
        let string = |name: &str| {
            object
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| bad(&format!("needs a string `{name}`")))
        };
        let paths = |name: &str| {
            let paths: Option<Vec<String>> =
                object
                    .get(name)
                    .and_then(Value::as_array)
                    .and_then(|paths| {
                        paths
                            .iter()
                            .map(|path| path.as_str().map(str::to_owned))
                            .collect()
                    });
            let paths = paths.ok_or_else(|| bad(&format!("needs an array of strings `{name}`")))?;
            let is_plain = |path: &String| {
                !path.is_empty()
                    && !path.ends_with('/')
                    && Path::new(path)
                        .components()
                        .all(|part| matches!(part, Component::Normal(_)))
            };
            if let Some(path) = paths.iter().find(|path| !is_plain(path)) {
                return Err(bad(&format!(
                    "names `{path}` in `{name}`, not a plain path"
                )));
            }
            Ok(paths)
        };
        let pin = Self {
            url: string("url")?,
            commit: string("commit")?,
            dirs: paths("dirs")?,
            files: [paths("files")?, paths("served")?].concat(),
        };
        let is_id = pin.commit.len() == 40
            && pin
                .commit
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if !is_id {
            return Err(bad("needs `commit` to be a commit's full id"));
        }
        Ok(pin)
    }
}

/// The files, by path, each with its git object id and its bytes.
type Files = BTreeMap<String, (String, Vec<u8>)>;

/// Makes sure the pinned files are in place, reading them from the clone
/// `from`, or by default from `../wpt`, before the pinned repository.
///
/// # Errors
///
/// Returns why the pin was refused, or why the files couldn't be read,
/// fetched, or written.
pub fn ensure(root: &Path, from: Option<&Path>) -> StepResult {
    let sibling = root.join("../wpt");
    ensure_from(root, from.unwrap_or(&sibling), "https", PAUSES)
}

/// [`ensure`] with the clone to read first, the one protocol a fetch may
/// use, and the pauses before it's tried again.
fn ensure_from(root: &Path, clone: &Path, protocol: &str, pauses: &[Duration]) -> StepResult {
    let pin_path = root.join(PIN);
    let text =
        fs::read_to_string(&pin_path).map_err(|error| XtaskError::io("read", &pin_path, error))?;
    let pin = Pin::parse(&text)?;
    let dir = root.join(DIR);
    let _lock = lock_dir_blocking(&dir).map_err(|LockIoError { path, source }| XtaskError::Io {
        action: "lock",
        path,
        source,
    })?;
    if is_ready(&dir, &text) {
        println!("[xtask] the web-platform-tests files are verified: {DIR}");
        return Ok(());
    }
    let (files, source) = match read_objects(clone, &pin)? {
        Some(files) => (files, clone.display().to_string()),
        None => (fetch(&dir, &pin, protocol, pauses)?, pin.url.clone()),
    };
    write(&dir, &text, &files)?;
    println!(
        "[xtask] wrote the web-platform-tests files at {} from {source} to {DIR}",
        pin.commit
    );
    Ok(())
}

/// Whether `dir` holds the files of the pin whose text is `pin`, each with
/// the id it was written with.
fn is_ready(dir: &Path, pin: &str) -> bool {
    let read = || -> Option<bool> {
        let ready: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("ready.json")).ok()?).ok()?;
        if ready["pin"].as_str()? != pin {
            return Some(false);
        }
        let ids: Option<BTreeMap<String, String>> = ready["files"]
            .as_object()?
            .iter()
            .map(|(path, id)| Some((path.clone(), id.as_str()?.to_owned())))
            .collect();
        hash(&dir.join("files"), &ids?).ok()
    };
    read().unwrap_or(false)
}

/// Whether each file under `dir` that `ids` names hashes to its id.
fn hash(dir: &Path, ids: &BTreeMap<String, String>) -> Result<bool, XtaskError> {
    if !ids.keys().all(|path| dir.join(path).is_file()) {
        return Ok(false);
    }
    let mut command = git_command();
    command
        .current_dir(dir)
        .args(["hash-object", "--no-filters", "--"])
        .args(ids.keys());
    let output = succeed(&mut command, "git hash-object")?;
    Ok(output.lines().eq(ids.values().map(String::as_str)))
}

/// Writes `files` under `dir`, replacing what an earlier pin wrote, and
/// `ready.json` last, once each file read back has its id.
fn write(dir: &Path, pin: &str, files: &Files) -> StepResult {
    let ready = dir.join("ready.json");
    let root = dir.join("files");
    for (path, removed) in [
        (&ready, fs::remove_file(&ready)),
        (&root, fs::remove_dir_all(&root)),
    ] {
        match removed {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(XtaskError::io("remove", path, error));
            }
            _ => {}
        }
    }
    for (path, (_, bytes)) in files {
        let path = root.join(path);
        let parent = path.parent().unwrap_or(&root);
        fs::create_dir_all(parent).map_err(|error| XtaskError::io("create", parent, error))?;
        fs::write(&path, bytes).map_err(|error| XtaskError::io("write", &path, error))?;
    }
    let ids: BTreeMap<String, String> = files
        .iter()
        .map(|(path, (id, _))| (path.clone(), id.clone()))
        .collect();
    if !hash(&root, &ids)? {
        return Err(XtaskError::Failed(format!(
            "a file written to {} doesn't have the id its commit gives it",
            root.display()
        )));
    }
    let text = serde_json::json!({ "pin": pin, "files": ids }).to_string();
    fs::write(&ready, text).map_err(|error| XtaskError::io("write", &ready, error))
}

/// A `git` command on the repository at `dir` that reads its objects and
/// nothing else: a missing one is never fetched, as a partial clone would,
/// and none is replaced, as `git replace` would.
fn objects(dir: &Path) -> Command {
    let mut command = git_command();
    command
        .arg("-C")
        .arg(dir)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null());
    command
}

fn output(command: &mut Command, display: &str) -> Result<Output, XtaskError> {
    command.output().map_err(|source| XtaskError::Spawn {
        display: display.to_owned(),
        source,
    })
}

/// The stdout of `command`, which must succeed.
fn succeed(command: &mut Command, display: &str) -> Result<String, XtaskError> {
    let output = output(command, display)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(XtaskError::Failed(format!(
        "{display} failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

/// The pinned files and their ids, as the commit's trees in the repository at
/// `dir` name them, or `None` when it's no repository or lacks the commit or
/// one of its trees.
///
/// # Errors
///
/// Fails when the commit has no file at a pinned path, or no test in a pinned
/// directory: the pin is wrong, whoever holds the commit.
fn list(dir: &Path, pin: &Pin) -> Result<Option<BTreeMap<String, String>>, XtaskError> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let mut command = objects(dir);
    command
        .args(["ls-tree", "-z", "--full-tree", &pin.commit, "--"])
        .args(pin.dirs.iter().map(|dir| format!("{dir}/")))
        .args(&pin.files);
    let listed = output(&mut command, "git ls-tree")?;
    if !listed.status.success() {
        return Ok(None);
    }
    let listed = String::from_utf8_lossy(&listed.stdout);
    let is_test_of = |dir: &str, path: &str| {
        path.rsplit_once('/')
            .is_some_and(|(parent, name)| parent == dir && name.ends_with(TEST_SUFFIX))
    };
    let mut ids = BTreeMap::new();
    for entry in listed.split_terminator('\0') {
        // `<mode> blob <id>\t<path>`, a regular file's mode 100644 or 100755
        let Some((about, path)) = entry.split_once('\t') else {
            continue;
        };
        let about: Vec<&str> = about.split(' ').collect();
        let [mode, "blob", id] = about[..] else {
            continue;
        };
        let is_test = pin.dirs.iter().any(|dir| is_test_of(dir, path));
        if mode.starts_with("100") && (is_test || pin.files.iter().any(|file| file == path)) {
            ids.insert(path.to_owned(), id.to_owned());
        }
    }
    let missing = pin
        .files
        .iter()
        .find(|file| !ids.contains_key(*file))
        .map(|file| format!("no file {file}"))
        .or_else(|| {
            pin.dirs
                .iter()
                .find(|dir| !ids.keys().any(|path| is_test_of(dir, path)))
                .map(|dir| format!("no {TEST_SUFFIX} file in {dir}"))
        });
    if let Some(missing) = missing {
        return Err(refused(format!(
            "{PIN} pins {}, which has {missing}",
            pin.commit
        )));
    }
    Ok(Some(ids))
}

/// The pinned files as the repository at `dir` holds them, or `None` when it
/// lacks any.
fn read_objects(dir: &Path, pin: &Pin) -> Result<Option<Files>, XtaskError> {
    let Some(ids) = list(dir, pin)? else {
        return Ok(None);
    };
    let mut files = Files::new();
    for (path, id) in ids {
        let mut command = objects(dir);
        command.args(["cat-file", "blob", &id]);
        let blob = output(&mut command, "git cat-file")?;
        if !blob.status.success() {
            return Ok(None);
        }
        files.insert(path, (id, blob.stdout));
    }
    Ok(Some(files))
}

/// The pinned files from the pinned repository, by `protocol` alone: the
/// commit with its trees and no blob, then the files' blobs, into a
/// repository under `dir` that is removed after, each tried again after each
/// of `pauses`.
fn fetch(dir: &Path, pin: &Pin, protocol: &str, pauses: &[Duration]) -> Result<Files, XtaskError> {
    let repo = dir.join("fetch.git");
    let remove = || match fs::remove_dir_all(&repo) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(XtaskError::io("remove", &repo, error))
        }
        _ => Ok(()),
    };
    // an earlier fetch that died left one: the lock is held, so none is live
    remove()?;
    println!("[xtask] fetching {} of {}", pin.commit, pin.url);
    let fetched = fetch_into(&repo, pin, protocol, pauses);
    remove()?;
    fetched
}

fn fetch_into(
    repo: &Path,
    pin: &Pin,
    protocol: &str,
    pauses: &[Duration],
) -> Result<Files, XtaskError> {
    let mut init = git_command();
    init.args(["init", "--quiet", "--bare"]).arg(repo);
    succeed(&mut init, "git init")?;
    let wanting = |ids: &[&str]| {
        retrying(pauses, || {
            let mut command = objects(repo);
            command
                .env("GIT_ALLOW_PROTOCOL", protocol)
                .env("GIT_TERMINAL_PROMPT", "0")
                .args(["fetch", "--quiet", "--no-tags", "--no-write-fetch-head"])
                .args(["--depth=1", "--filter=blob:none", &pin.url])
                .args(ids);
            succeed(&mut command, &format!("git fetch {}", pin.url))
        })
        .map_err(|error| {
            XtaskError::Failed(format!(
                "{error}\nto read the files from a clone that has them instead, run \
                 `cargo xtask fetch-wpt --from <clone>`"
            ))
        })
    };
    wanting(&[&pin.commit])?;
    let lacks = |what: &str| {
        XtaskError::Failed(format!(
            "{} answered a fetch of {} without {what}",
            pin.url, pin.commit
        ))
    };
    let ids = list(repo, pin)?.ok_or_else(|| lacks("its trees"))?;
    let ids: Vec<&str> = ids.values().map(String::as_str).collect();
    wanting(&ids)?;
    read_objects(repo, pin)?.ok_or_else(|| lacks("its files"))
}

/// What `attempt` returns, tried again after each of `pauses` while it fails:
/// the first success, or the last error.
fn retrying<T>(
    pauses: &[Duration],
    mut attempt: impl FnMut() -> Result<T, XtaskError>,
) -> Result<T, XtaskError> {
    let mut result = attempt();
    for pause in pauses {
        let Err(error) = &result else { break };
        eprintln!("[xtask] {error}\n[xtask] trying again in {pause:?}");
        std::thread::sleep(*pause);
        result = attempt();
    }
    result
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A directory of a test's own, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("xtask_wpt_{name}_{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let mut command = git_command();
        command
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args);
        succeed(&mut command, "git").unwrap().trim().to_owned()
    }

    /// An upstream with two tests, a helper, and files no pin names, which
    /// serves a fetch as the pinned host does, and a root whose pin names it.
    fn upstream(scratch: &Scratch, files: &str) -> (PathBuf, PathBuf) {
        let upstream = scratch.0.join("upstream");
        for (path, text) in [
            ("a/one.any.js", "one\r\n"),
            ("a/two.any.js", "two\n"),
            ("a/page.html", "page\n"),
            ("a/deep/three.any.js", "three\n"),
            ("lib/helper.js", "helper\n"),
            ("lib/other.js", "other\n"),
        ] {
            let path = upstream.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        git(&upstream, &["init", "--quiet"]);
        git(&upstream, &["add", "."]);
        git(&upstream, &["commit", "--quiet", "-m", "x"]);
        git(&upstream, &["config", "uploadpack.allowFilter", "true"]);
        git(
            &upstream,
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        let root = scratch.0.join("root");
        fs::create_dir_all(root.join(PIN).parent().unwrap()).unwrap();
        fs::write(root.join(PIN), pin_text(&upstream, files)).unwrap();
        (upstream, root)
    }

    fn pin_text(upstream: &Path, files: &str) -> String {
        format!(
            r#"{{"url": "file://{}", "commit": "{}", "dirs": ["a"], "files": [{files}], "served": []}}"#,
            upstream.display(),
            git(upstream, &["rev-parse", "HEAD"])
        )
    }

    /// The files under `target/wpt/files`, by path.
    fn written(root: &Path) -> BTreeMap<String, String> {
        let files = root.join(DIR).join("files");
        let mut found = BTreeMap::new();
        let mut dirs = vec![files.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    let name = path.strip_prefix(&files).unwrap().to_str().unwrap();
                    found.insert(name.to_owned(), fs::read_to_string(&path).unwrap());
                }
            }
        }
        found
    }

    fn expected() -> BTreeMap<String, String> {
        [
            ("a/one.any.js", "one\r\n"),
            ("a/two.any.js", "two\n"),
            ("lib/helper.js", "helper\n"),
        ]
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .into()
    }

    /// The repo's pin parses, and names its repository by the one protocol a
    /// fetch uses.
    #[test]
    fn the_pin_is_a_pin() {
        let pin = Pin::parse(&fs::read_to_string(crate::root().join(PIN)).unwrap()).unwrap();
        assert!(pin.url.starts_with("https://"), "{}", pin.url);
    }

    #[test]
    fn a_pin_that_isn_t_one_is_refused() {
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let good = format!(
            r#"{{"url": "u", "commit": "{commit}", "dirs": ["a"], "files": ["b/c"], "served": ["d"]}}"#
        );
        Pin::parse(&good).unwrap();
        for (from, to, expected) in [
            (commit, "main", "needs `commit` to be a commit's full id"),
            (
                "\"b/c\"",
                "\"../c\"",
                "names `../c` in `files`, not a plain path",
            ),
            ("\"a\"", "\"/a\"", "names `/a` in `dirs`, not a plain path"),
            ("\"a\"", "\"a/\"", "names `a/` in `dirs`, not a plain path"),
            ("\"a\"", "1", "needs an array of strings `dirs`"),
            (
                "\"d\"",
                "\"d/\"",
                "names `d/` in `served`, not a plain path",
            ),
            ("\"url\"", "\"link\"", "has an unknown member `link`"),
            ("\"url\": \"u\", ", "", "needs a string `url`"),
        ] {
            let error = Pin::parse(&good.replacen(from, to, 1)).unwrap_err();
            assert_eq!(error.to_string(), format!("wpt: {PIN} {expected}"));
            assert_eq!(error.exit_code(), crate::EXIT_INPUT);
        }
    }

    /// The files come from a clone's objects, never its working tree, and
    /// only the pinned ones; once in place they're read again only when one
    /// changed or the pin did.
    #[test]
    fn the_files_come_from_a_clone_s_objects() {
        let scratch = Scratch::new("clone");
        let (upstream, root) = upstream(&scratch, "\"lib/helper.js\"");
        fs::write(upstream.join("a/two.any.js"), "edited\n").unwrap();
        // no protocol is allowed, so nothing was fetched
        ensure_from(&root, &upstream, "none", &[]).unwrap();
        assert_eq!(written(&root), expected());

        // in place: no clone is needed
        let nowhere = scratch.0.join("nowhere");
        ensure_from(&root, &nowhere, "none", &[]).unwrap();
        // an edit, or a file removed, has them all written again
        let two = root.join(DIR).join("files/a/two.any.js");
        fs::write(&two, "edited\n").unwrap();
        ensure_from(&root, &nowhere, "none", &[]).unwrap_err();
        ensure_from(&root, &upstream, "none", &[]).unwrap();
        assert_eq!(written(&root), expected());
        fs::remove_file(&two).unwrap();
        ensure_from(&root, &upstream, "none", &[]).unwrap();
        assert_eq!(written(&root), expected());

        // another pin replaces them
        fs::write(root.join(PIN), pin_text(&upstream, "\"lib/other.js\"")).unwrap();
        ensure_from(&root, &nowhere, "none", &[]).unwrap_err();
        ensure_from(&root, &upstream, "none", &[]).unwrap();
        let mut other = expected();
        other.remove("lib/helper.js");
        other.insert("lib/other.js".to_owned(), "other\n".to_owned());
        assert_eq!(written(&root), other);
    }

    /// A fetch that fails is tried again after each pause, until it succeeds,
    /// and the last failure is the one reported.
    #[test]
    fn a_failed_attempt_is_tried_again() {
        let pauses = [Duration::ZERO; 2];
        let attempts = |succeeds_at: usize| {
            let mut count = 0;
            let result = retrying(&pauses, || {
                count += 1;
                if count == succeeds_at {
                    Ok(count)
                } else {
                    Err(XtaskError::Failed(format!("attempt {count}")))
                }
            });
            (count, result.map_err(|error| error.to_string()))
        };
        assert_eq!(attempts(1), (1, Ok(1)));
        assert_eq!(attempts(3), (3, Ok(3)));
        assert_eq!(attempts(4), (3, Err("attempt 3".to_owned())));
    }

    /// With no clone that holds every file, the pinned commit is fetched, and
    /// nothing is left of the fetch.
    #[test]
    fn the_files_are_fetched_when_no_clone_holds_them() {
        let scratch = Scratch::new("fetch");
        let (upstream, root) = upstream(&scratch, "\"lib/helper.js\"");
        let nowhere = scratch.0.join("nowhere");
        let error = ensure_from(&root, &nowhere, "https", &[]).unwrap_err();
        assert!(
            error.to_string().contains("transport 'file' not allowed")
                && error.to_string().contains("fetch-wpt --from <clone>"),
            "{error}"
        );
        // a partial clone holds the commit and its trees, not the files, and
        // isn't made to fetch them
        let partial = scratch.0.join("partial.git");
        let url = format!("file://{}", upstream.display());
        let partial_path = partial.to_str().unwrap();
        git(
            &scratch.0,
            &[
                "clone",
                "--quiet",
                "--bare",
                "--filter=blob:none",
                &url,
                partial_path,
            ],
        );
        ensure_from(&root, &partial, "none", &[]).unwrap_err();
        ensure_from(&root, &partial, "file", &[]).unwrap();
        assert_eq!(written(&root), expected());
        assert!(!root.join(DIR).join("fetch.git").exists());
    }

    /// A pinned path the commit lacks is the pin's error, not a reason to
    /// fetch.
    #[test]
    fn a_path_the_commit_lacks_is_refused() {
        let scratch = Scratch::new("missing");
        let (upstream, root) = upstream(&scratch, "\"lib/gone.js\"");
        let error = ensure_from(&root, &upstream, "none", &[]).unwrap_err();
        assert!(
            error.to_string().ends_with("which has no file lib/gone.js"),
            "{error}"
        );
        assert_eq!(error.exit_code(), crate::EXIT_INPUT);
        let pin = pin_text(&upstream, "\"lib/helper.js\"").replace("\"a\"", "\"lib\"");
        fs::write(root.join(PIN), pin).unwrap();
        let error = ensure_from(&root, &upstream, "none", &[]).unwrap_err();
        assert!(
            error
                .to_string()
                .ends_with("which has no .any.js file in lib"),
            "{error}"
        );
    }
}
