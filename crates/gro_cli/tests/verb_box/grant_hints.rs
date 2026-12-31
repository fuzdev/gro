//! A refusal's hint for a command line on gro names the whole command: the
//! grant flags gro split off natively, which Gro's TS gets from the
//! entry's plan, put back right after the command word as written and in
//! order, each once.

use crate::support::{Scratch, fgro_command};
use crate::{CLEARED, checkout_node_modules, run};

/// A project whose policy file lists `src/x.task.ts`, so `gro task` runs it
/// on gro, as a builtin runs in a project that installs no Gro; its
/// `node_modules` is the checkout's, linked whole, where Gro's embedded
/// library finds its peers.
fn listed_task_project(name: &str) -> Scratch {
    let scratch = Scratch::new(
        name,
        &[
            ("tmp/.keep", ""),
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "project/gro.policy.json",
                r#"{"tasks": {"src/x.task.ts": {}}}"#,
            ),
            (
                "project/src/x.task.ts",
                "export const task = {run: () => {}};\n",
            ),
        ],
    );
    std::os::unix::fs::symlink(
        checkout_node_modules(),
        scratch.0.join("project/node_modules"),
    )
    .unwrap();
    scratch
}

/// A grant flag after the task's path or among a builtin's args, and a flag
/// of the task's before its path, are refused, exit 1, each hint holding
/// the flags gro split off and enforces natively, first, as written, in
/// order, but for an `--allow-net` list, which prints as `…`. The task's
/// flag takes its value after `=`, so the closure reads the path as the
/// task's, where `--x src/x.task.ts` would be the listing.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_refusal_s_hint_keeps_the_grant_flags_split_off_natively() {
    let scratch = listed_task_project("verb_box_grant_hints");
    for (args, refusal) in [
        (
            &[
                "task",
                "--allow-read=.",
                "--allow-env=HOME",
                "src/x.task.ts",
                "--allow-env=USER",
            ][..],
            "`--allow-env=USER` is the command's own arg where it is, not a grant: grant flags \
             go right after the command word, like \
             `gro task --allow-read=. --allow-env=HOME --allow-env=USER src/x.task.ts`",
        ),
        (
            &[
                "task",
                "--allow-read=.",
                "--allow-env=HOME",
                "--x=1",
                "src/x.task.ts",
            ][..],
            "`gro task` takes no flags before the path, so flags for the task go after it: \
             `gro task --allow-read=. --allow-env=HOME src/x.task.ts --x=1`",
        ),
        (
            &[
                "task",
                "--allow-read=.",
                "src/x.task.ts",
                "--allow-net=https://u:pw@x/",
            ][..],
            "`--allow-net=…` is the command's own arg where it is, not a grant: grant flags \
             go right after the command word, like \
             `gro task --allow-read=. --allow-net=… src/x.task.ts`",
        ),
        (
            &["gen", "--allow-env=HOME", "--check", "--allow-read=."][..],
            "`--allow-read=.` is the command's own arg where it is, not a grant: grant flags go \
             right after the command word, like `gro gen --allow-env=HOME --allow-read=. --check`",
        ),
    ] {
        let mut command = fgro_command(args);
        for name in CLEARED {
            command.env_remove(name);
        }
        command
            .current_dir(scratch.0.join("project"))
            .env("TMPDIR", scratch.0.join("tmp"));
        let (code, stdout, stderr) = run(command);
        assert_eq!(code, Some(1), "{args:?}: {stdout}{stderr}");
        assert_eq!(stdout, "", "{args:?}");
        // the box's notes: the linked `node_modules`, whose words depend on the command,
        // and, where the host refuses the run a network namespace, as CI's restricted step
        // does, the network's
        let lines: Vec<&str> = stderr
            .lines()
            .filter(|line| !line.starts_with("note: "))
            .collect();
        assert_eq!(
            lines,
            [format!("\u{1f7a9}error\u{1f7a9} [gro] {refusal}")],
            "{args:?}: {stderr}"
        );
    }
}
