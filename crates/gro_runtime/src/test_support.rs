//! The directories the crate's disk tests write in, the grants their runs
//! hold, the contents of the embeds they encode, and the check that the
//! modes bind the user the tests of a mode's refusal run as.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::embed::EmbedContents;
use crate::snapshot::WebScripts;
use crate::{
    ArgsGrant, Authority, EnvGrant, Exit, ExitGrant, FsGrant, Grants, NetGrant, ProgramGrant,
    SpawnGrant, StderrGrant, StdinGrant, StdoutGrant,
};

/// The contents of an embed: its modules, `(path, code)`, the paths left
/// out, and the peers, `(name, range)`, each in the order given.
pub fn embed_contents(
    modules: &[(&str, &str)],
    left_out: &[&str],
    peers: &[(&str, &str)],
) -> EmbedContents {
    let owned_pairs = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    };
    EmbedContents {
        modules: owned_pairs(modules),
        left_out: left_out.iter().map(|path| (*path).to_owned()).collect(),
        peers: owned_pairs(peers),
    }
}

/// `deno_web`'s scripts in the vendored crate, read by every runtime a
/// test starts without a snapshot, made once for the process.
pub fn web_scripts() -> WebScripts {
    static SCRIPTS: std::sync::OnceLock<WebScripts> = std::sync::OnceLock::new();
    *SCRIPTS.get_or_init(|| {
        WebScripts::in_dir(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vendor/deno_web"
        ))
    })
}

/// A run's options for a test, starting from the sources, as
/// `RuntimeOptions::default()` but with [`web_scripts`].
pub fn source_options() -> crate::RuntimeOptions {
    crate::RuntimeOptions {
        web_scripts: Some(web_scripts()),
        ..crate::RuntimeOptions::default()
    }
}

/// The exit step of a test's run, which no test's program reaches: a
/// program whose `exit` is given a code ends its process, so those run in
/// child processes, by `gro_cli`'s tests. One that got here aborts the
/// test's process, saying so.
#[expect(clippy::print_stderr, reason = "says why the test's process aborted")]
pub fn never_exits(exit: &Exit) -> ! {
    eprintln!("a test's program exited with {}", exit.code);
    std::process::abort()
}

/// The authority `gro run --allow-env=GRO_TEST_ENV --allow-net=gro.test
/// --allow-run=gro_test_program` gives: `args`, `exit`, `stdin`,
/// `stdout`, `stderr`, `env` for that one variable, which no test's environment sets,
/// `fs`, the project's tree to read, `spawn` for that one program,
/// which no test's `PATH` has, and `net` for that one host, which has no
/// address, granted. A run that holds it is given the
/// exit step [`never_exits`].
pub fn run_authority() -> Authority {
    Authority::confined(Grants {
        args: Some(ArgsGrant {}),
        exit: Some(ExitGrant {}),
        stdin: Some(StdinGrant {}),
        stdout: Some(StdoutGrant {}),
        stderr: Some(StderrGrant {}),
        env: Some(EnvGrant {
            names: BTreeSet::from(["GRO_TEST_ENV".to_owned()]),
        }),
        fs: Some(FsGrant::default()),
        spawn: Some(SpawnGrant {
            programs: [(
                "gro_test_program".to_owned(),
                ProgramGrant::Flag {
                    forward: Vec::new(),
                    unflagged: Vec::new(),
                },
            )]
            .into(),
            exec_roots: BTreeMap::new(),
        }),
        net: NetGrant::of(["gro.test"]),
    })
}

/// The path of [`TestDir::on_disk`]'s directory for `name`, in the workspace's
/// `target/tmp`, found from this crate's manifest directory. It's on the
/// checkout's filesystem, not the system's temp directory, often a tmpfs, so
/// the file identity tests meet the filesystem the code runs on, such as ext4,
/// which can hand a remade file a freed inode number.
fn disk_test_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(format!("gro_runtime_{}_{name}", std::process::id()))
}

/// The `file:` URL of `path`, an absolute path, percent-encoded as a
/// module's URL is, so a path holding a space, `%`, or `#` is spelled as an
/// error's message spells it.
pub fn file_url(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().into()
}

/// A fresh directory for one test's files, removed on drop, so a test that
/// panics, on its own thread or one it joins, leaves nothing behind. One of
/// the same name a killed run left behind, under a pid since reused, is
/// removed first.
#[derive(Debug)]
pub struct TestDir {
    path: PathBuf,
    /// What the drop removes: the directory, or the world-writable one
    /// [`TestDir::in_system_temp`] made it in.
    removed: PathBuf,
}

impl TestDir {
    /// The directory [`disk_test_dir`] names, on the checkout's filesystem.
    pub fn on_disk(name: &str) -> Self {
        Self::at(&disk_test_dir(name))
    }

    /// A directory beneath a world-writable one of the test's own, named
    /// for `name` under the system's temporary directory and made with
    /// `/tmp`'s mode `0o1777`, whatever the umask, so every walk up from it
    /// stops at that one, its parent, having found nothing, wherever
    /// `TMPDIR` sits: in a directory that isn't world-writable, or under a
    /// project's `package.json`.
    pub fn in_system_temp(name: &str) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let stop = std::env::temp_dir().join(format!("gro_runtime_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stop);
        std::fs::create_dir_all(&stop).unwrap();
        std::fs::set_permissions(&stop, std::fs::Permissions::from_mode(0o1777)).unwrap();
        let mut dir = Self::at(&stop.join("files"));
        dir.removed = stop.canonicalize().unwrap();
        dir
    }

    /// A fresh directory at `dir` with the mode `0o755`, whatever the umask,
    /// so it isn't world-writable, which would end every walk up at it.
    fn at(dir: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = dir.canonicalize().unwrap();
        Self {
            removed: path.clone(),
            path,
        }
    }

    /// The directory's canonical path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.removed);
    }
}

/// Panics, naming why, unless this user's permissions are bound by the
/// modes: a fresh directory given mode `0o000` must refuse a listing. The
/// test `test` checks what a mode refuses, so it fails here rather than
/// skip, since a skip would report it green. A probe rather than a uid
/// check, so a capability that reads past modes, as root's or a
/// container's `CAP_DAC_OVERRIDE` does, fails it too.
pub fn require_modes_bind(test: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let probe = TestDir::on_disk(&format!("{test}_modes"));
    let shut = probe.path().join("shut");
    std::fs::create_dir(&shut).unwrap();
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
    let listed = std::fs::read_dir(&shut).map(drop);
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
    match listed {
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {}
        Err(error) => panic!(
            "{test}: listing {} with mode 0o000 failed otherwise than refused: {error}",
            shut.display()
        ),
        Ok(()) => panic!(
            "{test}: {} was listed with mode 0o000, so this user's permissions aren't bound by \
             the modes (root, or `CAP_DAC_OVERRIDE`), and the test checks what a mode refuses. \
             Run it as a user the modes bind",
            shut.display()
        ),
    }
}
