//! The text the binary carries from the checkout, held free of the roots
//! the release workflow's "Check for builder paths" step refuses in the
//! binary ([`roots`]): its fixed ones ([`DENIED_ROOTS`]), the runner's
//! directories it reads from the environment ([`RUNNER_DIRS`]), read here
//! where they're set, and the hosted runners' tool cache
//! ([`HOSTED_TOOL_CACHE`]), refused wherever the scan runs, so a doc comment
//! or a string naming one fails `cargo xtask check-rust` rather than a
//! release tag's build, which ships the npm package with no binary.
//!
//! What it reads:
//!
//! - the modules of `src/lib` that `src/embed.json` lists as `embedded`,
//!   and the path of each module the embed names, embedded or left out to
//!   run on Node
//! - [`CARRIED`]: gro's extension source and `deno_core`'s own, which the
//!   snapshot holds, and the grants table the runtime includes
//! - every script of the vendored `deno_web` ([`VENDORED_SCRIPTS`]), a
//!   superset of the ones the snapshot holds and the binary embeds
//!
//! It reads the modules as written, a superset of what the embed keeps:
//! the type strip blanks types and the comments inside them, so a root in
//! a comment on an interface member is refused too, though the binary
//! never holds it.
//!
//! A guardrail ahead of the release step, against an author's mistake; the
//! release step stays the check of the binary itself. A file the binary
//! carries that [`CARRIED`] doesn't list defeats it, as does any text it
//! doesn't see: what the binary takes from outside the
//! checkout (the registry's `deno_webidl` script, the dependencies' panic
//! locations), Rust's own string literals, or the
//! paths a build writes in. A runner directory the release reads from an
//! environment variable this scan's environment doesn't set, or sets
//! otherwise, it doesn't see either: on GitHub's hosted runners each is
//! under `/home/` but the tool cache, [`HOSTED_TOOL_CACHE`].
//! `package.json`'s peers, which the embed carries too, are names and
//! ranges the resolver's `semver` reads, never a path.

use std::ffi::OsString;
use std::fs;
use std::path::Path;

use crate::cmd::StepResult;
use crate::error::XtaskError;

/// The fixed roots `release.yml`'s "Check for builder paths" step refuses
/// in the binary, beside the runner's own directories.
pub const DENIED_ROOTS: [&str; 5] = ["/home/", "/Users/", "/root/", "/.cargo/", "/.rustup/"];

/// The environment variables naming the runner's own directories the
/// release step refuses in the binary, each where it's set and not `/`.
pub const RUNNER_DIRS: [&str; 4] = [
    "HOME",
    "GITHUB_WORKSPACE",
    "RUNNER_TEMP",
    "RUNNER_TOOL_CACHE",
];

/// `RUNNER_TOOL_CACHE` on GitHub's hosted runners, where the release
/// builds: the one runner directory there outside `/home/`, refused
/// wherever the scan runs, so one without the variable set refuses it too.
pub const HOSTED_TOOL_CACHE: &str = "/opt/hostedtoolcache/";

/// The checkout's files the binary carries as text, beside the embed's
/// modules, relative to the root.
pub const CARRIED: [&str; 10] = [
    // gro's extension, which the snapshot evaluates, and its class scripts,
    // which a run compiles
    "crates/gro_runtime/js/bootstrap.js",
    "crates/gro_runtime/js/fetch_classes.js",
    "crates/gro_runtime/js/form_data.js",
    "crates/gro_runtime/js/printing.js",
    // the grants table, `include_str!`'d by `gro_runtime::verb::table`
    "src/builtin_grants.json",
    // deno_core's own sources, which the snapshot runs
    "vendor/deno_core/00_infra.js",
    "vendor/deno_core/00_primordials.js",
    "vendor/deno_core/01_core.js",
    "vendor/deno_core/02_timers.js",
    "vendor/deno_core/mod.js",
];

/// The directory of the vendored crate whose scripts the binary carries,
/// relative to the root: each `.js` file directly in it is scanned.
pub const VENDORED_SCRIPTS: &str = "vendor/deno_web";

/// The embed's data file, relative to the root.
const SORT_FILE: &str = "src/embed.json";

/// The group of `embed.json` the embed doesn't name: the runtime serves
/// the host modules as its builtins.
const HOST_MODULES: &str = "host_modules";

/// Fails naming each file and line, or module path, that holds a root of
/// [`roots`] in the text the binary carries.
pub fn check(root: &Path) -> StepResult {
    scan(root, &roots(|name| std::env::var_os(name)))
}

/// The roots the release step refuses, as the scan finds them: each of
/// [`DENIED_ROOTS`], [`HOSTED_TOOL_CACHE`], and each directory of
/// [`RUNNER_DIRS`] that `var` reads, as the step spells it, one trailing
/// `/` dropped and one added, none for an unset or empty one or for `/`,
/// nor for one that isn't UTF-8, which no checkout text can name.
pub fn roots(var: impl Fn(&str) -> Option<OsString>) -> Vec<String> {
    let mut roots: Vec<String> = DENIED_ROOTS.map(str::to_owned).into();
    roots.push(HOSTED_TOOL_CACHE.to_owned());
    for name in RUNNER_DIRS {
        let Some(dir) = var(name).and_then(|dir| dir.into_string().ok()) else {
            continue;
        };
        let dir = dir.strip_suffix('/').unwrap_or(&dir);
        if !dir.is_empty() {
            roots.push(format!("{dir}/"));
        }
    }
    roots
}

/// [`check`] of the checkout at `root` against `roots`.
fn scan(root: &Path, roots: &[String]) -> StepResult {
    let sort_path = root.join(SORT_FILE);
    let read =
        |path: &Path| fs::read_to_string(path).map_err(|error| XtaskError::io("read", path, error));
    let sort: serde_json::Value = serde_json::from_str(&read(&sort_path)?)
        .map_err(|error| XtaskError::Failed(format!("{SORT_FILE} isn't JSON: {error}")))?;
    let embedded = paths_in(&sort["embedded"], "embedded")?;
    let mut left_out = Vec::new();
    let groups = sort["excluded"]
        .as_object()
        .ok_or_else(|| XtaskError::Failed(format!("{SORT_FILE} has no `excluded` object")))?;
    for (name, group) in groups {
        if name != HOST_MODULES {
            left_out.extend(paths_in(&group["modules"], name)?);
        }
    }

    let mut found = Vec::new();
    for path in embedded.iter().chain(&left_out) {
        for denied in roots_in(roots, path) {
            found.push(format!("src/lib/{path} (its path): {denied}"));
        }
    }
    let files = embedded
        .iter()
        .map(|path| format!("src/lib/{path}"))
        .chain(CARRIED.iter().map(|&file| file.to_owned()))
        .chain(vendored_scripts(root)?);
    for file in files {
        found.extend(hits(roots, &file, &read(&root.join(&file))?));
    }
    if !found.is_empty() {
        return Err(XtaskError::builder_paths(format!(
            "text the binary carries holds a root the release refuses in it:\n  {}",
            found.join("\n  ")
        )));
    }
    println!("[xtask] the text the binary carries holds no builder path");
    Ok(())
}

/// Each `.js` file directly in [`VENDORED_SCRIPTS`], relative to the root,
/// sorted.
pub fn vendored_scripts(root: &Path) -> Result<Vec<String>, XtaskError> {
    let dir = root.join(VENDORED_SCRIPTS);
    let entries = fs::read_dir(&dir).map_err(|error| XtaskError::io("read", &dir, error))?;
    let mut scripts = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| XtaskError::io("read", &dir, error))?
            .path();
        if path.extension().is_some_and(|extension| extension == "js")
            && let Some(name) = path.file_name().and_then(|name| name.to_str())
        {
            scripts.push(format!("{VENDORED_SCRIPTS}/{name}"));
        }
    }
    scripts.sort_unstable();
    Ok(scripts)
}

/// The paths of one of `embed.json`'s lists, `name`.
fn paths_in<'a>(list: &'a serde_json::Value, name: &str) -> Result<Vec<&'a str>, XtaskError> {
    let invalid = || XtaskError::Failed(format!("{SORT_FILE}'s `{name}` isn't a list of paths"));
    list.as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|path| path.as_str().ok_or_else(invalid))
        .collect()
}

/// Each of `roots` in `text`.
fn roots_in<'a>(roots: &'a [String], text: &'a str) -> impl Iterator<Item = &'a str> {
    roots
        .iter()
        .map(String::as_str)
        .filter(move |denied| text.contains(denied))
}

/// Each line of `file`'s `text` holding one of `roots`, as `file:line:
/// root`, one entry per root.
fn hits(roots: &[String], file: &str, text: &str) -> Vec<String> {
    text.lines()
        .zip(1..)
        .flat_map(|(line, number)| {
            roots_in(roots, line).map(move |denied| format!("{file}:{number}: {denied}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The roots with no runner directory set.
    fn fixed() -> Vec<String> {
        roots(|_| None)
    }

    #[test]
    fn a_line_holding_a_root_is_named_by_file_line_and_root() {
        let text = "/**\n * like `/home/me/app/src/foo.ts`, `./` for the root\n */\n";
        assert_eq!(
            hits(&fixed(), "src/lib/paths.ts", text),
            ["src/lib/paths.ts:2: /home/"]
        );
        assert_eq!(
            hits(&fixed(), "a.js", "x\n'/root/.cargo/bin' and '/Users/me'\n"),
            ["a.js:2: /Users/", "a.js:2: /root/", "a.js:2: /.cargo/"]
        );
    }

    #[test]
    fn every_root_is_found_and_a_neutral_one_passes() {
        let fixed = fixed();
        assert_eq!(fixed.len(), DENIED_ROOTS.len() + 1);
        for denied in DENIED_ROOTS.into_iter().chain([HOSTED_TOOL_CACHE]) {
            let text = format!("const p = 'x{denied}y';");
            assert_eq!(hits(&fixed, "a.ts", &text), [format!("a.ts:1: {denied}")]);
        }
        let neutral = "`/srv/app/src/foo.ts`, ~/dev, /build/cargo/registry, home/x, /rootless/, \
                       /opt/hostedtoolcache, /opt/tools/";
        assert!(hits(&fixed, "a.ts", neutral).is_empty());
    }

    /// Each runner directory set, as the release step spells it: one
    /// trailing `/` dropped and one added, none for an unset, empty, `/`,
    /// or non-UTF-8 one, after the fixed roots and the hosted tool cache.
    #[test]
    fn the_runner_s_directories_are_read_from_the_environment() {
        use std::os::unix::ffi::OsStringExt as _;
        let set = |values: [(&'static str, OsString); 4]| {
            roots(move |name| {
                values
                    .iter()
                    .find(|(set, _)| *set == name)
                    .map(|(_, value)| value.clone())
            })
        };
        let mut expected = fixed();
        expected.extend(["/w/home/".to_owned(), "//".to_owned(), "/tc//".to_owned()]);
        assert_eq!(
            set([
                ("HOME", "/w/home".into()),
                ("GITHUB_WORKSPACE", "".into()),
                ("RUNNER_TEMP", "//".into()),
                ("RUNNER_TOOL_CACHE", "/tc//".into()),
            ]),
            expected
        );
        let mut expected = fixed();
        expected.extend(["/ws/".to_owned(), "/t/".to_owned()]);
        assert_eq!(
            set([
                ("HOME", OsString::from_vec(b"/h\xff".to_vec())),
                ("GITHUB_WORKSPACE", "/ws".into()),
                ("RUNNER_TEMP", "/t/".into()),
                ("RUNNER_TOOL_CACHE", "/".into()),
            ]),
            expected
        );
    }

    /// The scan reads the process's environment: its `HOME` is refused as
    /// a root of its own, beside `/home/` where it lies beneath. A `HOME`
    /// that is unset, not UTF-8, or `/` names no root, so the case skips.
    #[test]
    fn the_check_reads_the_runner_s_directories_from_its_environment() {
        let Some(home) = std::env::var("HOME").ok().and_then(|home| {
            let home = home.strip_suffix('/').unwrap_or(&home);
            (!home.is_empty()).then(|| home.to_owned())
        }) else {
            eprintln!("skipped: HOME names no root");
            return;
        };
        let root =
            std::env::temp_dir().join(format!("xtask_builder_paths_env_{}", std::process::id()));
        let write = |file: &str, text: &str| {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(SORT_FILE, r#"{"embedded": ["a.ts"], "excluded": {}}"#);
        write("src/lib/a.ts", &format!("// {home}/x\n"));
        for file in CARRIED {
            write(file, "\n");
        }
        write(&format!("{VENDORED_SCRIPTS}/a.js"), "\n");
        let error = check(&root).unwrap_err().to_string();
        fs::remove_dir_all(&root).unwrap();
        assert!(
            error.contains(&format!("\n  src/lib/a.ts:1: {home}/")),
            "{error}"
        );
    }

    /// The check reads each embedded module and carried file and the path of
    /// each module the embed names, and fails as an input with every hit;
    /// it reads no host module's path or file, which the embed doesn't hold.
    #[test]
    fn the_check_names_every_hit_in_what_the_binary_carries() {
        let root = std::env::temp_dir().join(format!("xtask_builder_paths_{}", std::process::id()));
        let write = |file: &str, text: &str| {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            SORT_FILE,
            r#"{
                "description": "a description naming /home/ isn't carried",
                "embedded": ["a.ts", "b.ts"],
                "excluded": {
                    "host_modules": {"reason": "", "modules": ["x/home/fs.ts"]},
                    "node_only": {"reason": "/Users/", "modules": ["internal/root/n.ts"]}
                }
            }"#,
        );
        write("src/lib/a.ts", "// one\n// like /home/me/app\n");
        write("src/lib/b.ts", "export const b = 1;\n");
        // a module the embed leaves out isn't carried, only its path
        write("src/lib/internal/root/n.ts", "// /home/\n");
        // each carried file is read: a hit in every one is named
        for file in CARRIED {
            write(file, "a\nb\n'/.rustup/x'\n");
        }
        // each vendored script is read, and a file beside them that isn't one isn't
        write(&format!("{VENDORED_SCRIPTS}/b.js"), "'/root/x'\n");
        write(&format!("{VENDORED_SCRIPTS}/a.js"), "\n/Users/x\n");
        write(&format!("{VENDORED_SCRIPTS}/lib.rs"), "// /home/\n");
        // a runner directory, and the hosted runners' tool cache, with none set
        write("src/lib/b.ts", "// /tc/x\n/opt/hostedtoolcache/node\n");
        let roots = {
            let mut roots = fixed();
            roots.push("/tc/".to_owned());
            roots
        };
        let error = scan(&root, &roots).unwrap_err();
        assert_eq!(error.exit_code(), crate::EXIT_INPUT);
        let carried = CARRIED
            .map(|file| format!("\n  {file}:3: /.rustup/"))
            .concat();
        assert_eq!(
            error.to_string(),
            format!(
                "builder paths: text the binary carries holds a root the release refuses in it:\n  \
                 src/lib/internal/root/n.ts (its path): /root/\n  \
                 src/lib/a.ts:2: /home/\n  \
                 src/lib/b.ts:1: /tc/\n  \
                 src/lib/b.ts:2: /opt/hostedtoolcache/{carried}\n  \
                 vendor/deno_web/a.js:2: /Users/\n  \
                 vendor/deno_web/b.js:1: /root/"
            )
        );
        write("src/lib/a.ts", "// like /srv/app\n");
        write("src/lib/b.ts", "export const b = 1;\n");
        for file in CARRIED {
            write(file, "\n");
        }
        for script in ["a.js", "b.js"] {
            write(&format!("{VENDORED_SCRIPTS}/{script}"), "\n");
        }
        write(
            SORT_FILE,
            r#"{"embedded": ["a.ts", "b.ts"], "excluded": {"host_modules": {"modules": ["x/home/fs.ts"]}}}"#,
        );
        assert!(scan(&root, &roots).is_ok());
        fs::remove_dir_all(&root).unwrap();
    }

    /// The roots are the ones `release.yml`'s step refuses, its fixed
    /// array and the runner directories it reads, in its order, so the two
    /// can't drift.
    #[test]
    fn the_roots_are_the_release_steps() {
        let release = include_str!("../../../.github/workflows/release.yml");
        let line = |prefix: &str, suffix: &str| {
            release
                .lines()
                .map(str::trim)
                .find_map(|line| line.strip_prefix(prefix))
                .and_then(|rest| rest.strip_suffix(suffix))
                .unwrap_or_else(|| panic!("release.yml's builder-path step has a `{prefix}` line"))
        };
        assert_eq!(
            line("roots=(", ")").split_whitespace().collect::<Vec<_>>(),
            DENIED_ROOTS
        );
        let dirs: Vec<_> = line("for dir in ", "; do")
            .split_whitespace()
            .map(|dir| dir.trim_matches('"').trim_start_matches('$'))
            .collect();
        assert_eq!(dirs, RUNNER_DIRS);
    }

    /// Each `deno_core` source the snapshot runs, as `jsruntime.rs` names
    /// them, is in [`CARRIED`], and no other of its files.
    #[test]
    fn carried_names_every_source_deno_core_runs() {
        let jsruntime = include_str!("../../../vendor/deno_core/runtime/jsruntime.rs");
        let mut named: Vec<String> = ["internal_source_file!(\"", "ascii_str_include!(\"../"]
            .into_iter()
            .flat_map(|open| {
                jsruntime.match_indices(open).filter_map(move |(at, _)| {
                    let rest = &jsruntime[at + open.len()..];
                    rest.find('"')
                        .map(|end| format!("vendor/deno_core/{}", &rest[..end]))
                })
            })
            .collect();
        named.sort();
        let carried: Vec<&str> = CARRIED
            .into_iter()
            .filter(|file| file.starts_with("vendor/deno_core/"))
            .collect();
        assert_eq!(named, carried);
    }

    /// The vendored scripts the scan reads hold the console's, which the
    /// snapshot runs, and only `.js` files of that directory.
    #[test]
    fn the_vendored_scripts_are_deno_web_s() {
        let scripts = vendored_scripts(&crate::root()).unwrap();
        assert!(scripts.contains(&"vendor/deno_web/01_console.js".to_owned()));
        assert!(scripts.iter().all(|script| {
            Path::new(script)
                .extension()
                .is_some_and(|extension| extension == "js")
                && script
                    .strip_prefix("vendor/deno_web/")
                    .is_some_and(|name| !name.contains('/'))
        }));
    }

    #[test]
    fn the_checkouts_carried_files_and_includes_agree() {
        let root = crate::root();
        for file in CARRIED {
            assert!(root.join(file).is_file(), "{file} is missing");
        }
        let bootstrap = include_str!("../../gro_runtime/src/bootstrap.rs");
        assert!(bootstrap.contains("ascii_str_include!(\"../js/bootstrap.js\")"));
        let table = include_str!("../../gro_runtime/src/verb/table.rs");
        assert!(table.contains("include_str!(\"../../../../src/builtin_grants.json\")"));
    }

    /// Each JS source in a crate's `js/` directory is in [`CARRIED`], so a
    /// new extension script can't go unscanned.
    #[test]
    fn carried_names_every_crates_js_source() {
        let root = crate::root();
        let crates = fs::read_dir(root.join("crates")).unwrap();
        let mut sources = Vec::new();
        for krate in crates {
            let js = krate.unwrap().path().join("js");
            let Ok(entries) = fs::read_dir(&js) else {
                continue;
            };
            for entry in entries {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|extension| extension == "js") {
                    let relative = path.strip_prefix(&root).unwrap();
                    sources.push(relative.to_str().unwrap().to_owned());
                }
            }
        }
        assert!(!sources.is_empty(), "no crate holds a `js/` source");
        for source in sources {
            assert!(
                CARRIED.contains(&source.as_str()),
                "{source} isn't in CARRIED"
            );
        }
    }
}
