//! The text the binary carries from the checkout, held free of the fixed
//! roots the release workflow's "Check for builder paths" step refuses in
//! the binary ([`DENIED_ROOTS`]), so a doc comment or a string naming one
//! fails `cargo xtask check-rust` rather than a release tag's build, which
//! ships the npm package with no binary.
//!
//! What it reads:
//!
//! - the modules of `src/lib` that `src/embed.json` lists as `embedded`,
//!   and the path of each module the embed names, embedded or left out to
//!   run on Node
//! - [`CARRIED`]: gro's extension source and `deno_core`'s own, which the
//!   snapshot holds, and the grants table the runtime includes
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
//! checkout (the registry's `deno_web` and `deno_webidl` scripts, the
//! dependencies' panic locations), Rust's own string literals, or the
//! paths a build writes in, which the release step's runner-specific roots
//! cover. `package.json`'s peers, which the embed carries too, are names and
//! ranges the resolver's `semver` reads, never a path.

use std::fs;
use std::path::Path;

use crate::cmd::StepResult;
use crate::error::XtaskError;

/// The fixed roots `release.yml`'s "Check for builder paths" step refuses
/// in the binary, beside the runner's own directories.
pub const DENIED_ROOTS: [&str; 5] = ["/home/", "/Users/", "/root/", "/.cargo/", "/.rustup/"];

/// The checkout's files the binary carries as text, beside the embed's
/// modules, relative to the root.
pub const CARRIED: [&str; 7] = [
    // gro's extension, which the snapshot evaluates
    "crates/gro_runtime/js/bootstrap.js",
    // the grants table, `include_str!`'d by `gro_runtime::verb::table`
    "src/builtin_grants.json",
    // deno_core's own sources, which the snapshot runs
    "vendor/deno_core/00_infra.js",
    "vendor/deno_core/00_primordials.js",
    "vendor/deno_core/01_core.js",
    "vendor/deno_core/02_timers.js",
    "vendor/deno_core/mod.js",
];

/// The embed's data file, relative to the root.
const SORT_FILE: &str = "src/embed.json";

/// The group of `embed.json` the embed doesn't name: the runtime serves
/// the host modules as its builtins.
const HOST_MODULES: &str = "host_modules";

/// Fails naming each file and line, or module path, that holds a root of
/// [`DENIED_ROOTS`] in the text the binary carries.
pub fn check(root: &Path) -> StepResult {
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
        for denied in roots_in(path) {
            found.push(format!("src/lib/{path} (its path): {denied}"));
        }
    }
    let files = embedded
        .iter()
        .map(|path| format!("src/lib/{path}"))
        .chain(CARRIED.iter().map(|&file| file.to_owned()));
    for file in files {
        found.extend(hits(&file, &read(&root.join(&file))?));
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

/// The paths of one of `embed.json`'s lists, `name`.
fn paths_in<'a>(list: &'a serde_json::Value, name: &str) -> Result<Vec<&'a str>, XtaskError> {
    let invalid = || XtaskError::Failed(format!("{SORT_FILE}'s `{name}` isn't a list of paths"));
    list.as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|path| path.as_str().ok_or_else(invalid))
        .collect()
}

/// Each root of [`DENIED_ROOTS`] in `text`.
fn roots_in(text: &str) -> impl Iterator<Item = &'static str> {
    DENIED_ROOTS
        .into_iter()
        .filter(move |denied| text.contains(denied))
}

/// Each line of `file`'s `text` holding a root of [`DENIED_ROOTS`], as
/// `file:line: root`, one entry per root.
fn hits(file: &str, text: &str) -> Vec<String> {
    text.lines()
        .zip(1..)
        .flat_map(|(line, number)| {
            roots_in(line).map(move |denied| format!("{file}:{number}: {denied}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_holding_a_root_is_named_by_file_line_and_root() {
        let text = "/**\n * like `/home/me/app/src/foo.ts`, `./` for the root\n */\n";
        assert_eq!(
            hits("src/lib/paths.ts", text),
            ["src/lib/paths.ts:2: /home/"]
        );
        assert_eq!(
            hits("a.js", "x\n'/root/.cargo/bin' and '/Users/me'\n"),
            ["a.js:2: /Users/", "a.js:2: /root/", "a.js:2: /.cargo/"]
        );
    }

    #[test]
    fn every_root_is_found_and_a_neutral_one_passes() {
        for denied in DENIED_ROOTS {
            let text = format!("const p = 'x{denied}y';");
            assert_eq!(hits("a.ts", &text), [format!("a.ts:1: {denied}")]);
        }
        let neutral = "`/srv/app/src/foo.ts`, ~/dev, /build/cargo/registry, home/x, /rootless/";
        assert!(hits("a.ts", neutral).is_empty());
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
        let error = check(&root).unwrap_err();
        assert_eq!(error.exit_code(), crate::EXIT_INPUT);
        let carried = CARRIED
            .map(|file| format!("\n  {file}:3: /.rustup/"))
            .concat();
        assert_eq!(
            error.to_string(),
            format!(
                "builder paths: text the binary carries holds a root the release refuses in it:\n  \
                 src/lib/internal/root/n.ts (its path): /root/\n  \
                 src/lib/a.ts:2: /home/{carried}"
            )
        );
        write("src/lib/a.ts", "// like /srv/app\n");
        for file in CARRIED {
            write(file, "\n");
        }
        write(
            SORT_FILE,
            r#"{"embedded": ["a.ts", "b.ts"], "excluded": {"host_modules": {"modules": ["x/home/fs.ts"]}}}"#,
        );
        assert!(check(&root).is_ok());
        fs::remove_dir_all(&root).unwrap();
    }

    /// The roots are the ones `release.yml`'s step refuses, its fixed
    /// array, so the two can't drift.
    #[test]
    fn the_roots_are_the_release_steps() {
        let release = include_str!("../../../.github/workflows/release.yml");
        let line = release
            .lines()
            .map(str::trim)
            .find_map(|line| line.strip_prefix("roots=("))
            .and_then(|rest| rest.strip_suffix(')'))
            .expect("release.yml's builder-path step declares its `roots=(…)`");
        assert_eq!(line.split_whitespace().collect::<Vec<_>>(), DENIED_ROOTS);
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
