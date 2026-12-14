//! The program-needs rows that apply to a run.

use std::collections::BTreeSet;
use std::path::Path;

use crate::EnvPattern;
use crate::confine::needs::{NeededProgram, ProgramNeeds, RunNeeds};

/// The rows the binary carries applied to programs granted as `granted`.
fn needs(granted: &[(&str, Option<&Path>)], tools_start: bool) -> RunNeeds {
    ProgramNeeds::carried()
        .unwrap()
        .for_run(granted.iter().copied(), tools_start)
}

fn patterns(names: &[&str]) -> Vec<EnvPattern> {
    names
        .iter()
        .map(|name| EnvPattern::parse(name).unwrap())
        .collect()
}

/// Git's row applies to a program granted as `git` and, its reads alone, to
/// a command that may start any program; a program by a path, whatever its
/// file, takes none, and neither does one with no row.
#[test]
fn git_s_row_is_git_s_and_every_command_s_that_starts_a_program() {
    let git = needs(&[("git", Some(Path::new("/usr/bin/git")))], false);
    assert!(git.reads(NeededProgram::Git));
    assert_eq!(
        git.pass_env("git"),
        patterns(&["GIT_*", "XDG_CONFIG_HOME", "SUDO_UID"])
    );
    // pinned or not, its row goes by the name
    assert_eq!(needs(&[("git", None)], false), git);
    let command = needs(&[("cat", None)], true);
    assert_eq!(command.reads, BTreeSet::from([NeededProgram::Git]));
    assert!(command.programs.is_empty());
    for none in [
        needs(&[("cat", None)], false),
        needs(&[("./bin/git", Some(Path::new("/p/bin/git")))], false),
        needs(&[], false),
    ] {
        assert_eq!(none, RunNeeds::default());
    }
}
