//! A write flag's directories and the temporary directory refused before
//! the box: a program's directory Gro's code would write, a directory
//! leading out of the project, and a temporary directory in it.

use std::path::{Path, PathBuf};
use std::process::Command;

use gro_runtime::BINARY_NAME;

use crate::support::{self, Scratch, fgro_command};
use crate::{CLEARED, checkout_node_modules, in_tree, probe_args, probe_tree, run};

/// A project for a write flag's refusals before the box: its own `.git`,
/// a genfile that writes its output, a directory outside the project and a
/// top-level symlink leading to it, a temporary directory of its own, and
/// the checkout's `node_modules`, linked whole.
fn write_flag_project(name: &str) -> Scratch {
    let scratch = Scratch::new(
        name,
        &[
            ("tmp/.keep", ""),
            ("outside/.keep", ""),
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            ("project/.git/hooks/.keep", ""),
            ("project/src/inner/.keep", ""),
            (
                "project/src/x.gen.ts",
                "export const gen = () => '// generated\\n';\n",
            ),
        ],
    );
    let project = scratch.0.join("project");
    std::os::unix::fs::symlink(checkout_node_modules(), project.join("node_modules")).unwrap();
    std::os::unix::fs::symlink("../outside", project.join("out")).unwrap();
    std::os::unix::fs::symlink("src/inner", project.join("in")).unwrap();
    scratch
}

/// `fgro <args>` in `scratch`'s project, its temporary directory the
/// scratch tree's, the variables the box reads cleared.
fn in_write_flag_project(scratch: &Scratch, args: &[&str]) -> (Option<i32>, String, String) {
    let mut command = fgro_command(args);
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(scratch.0.join("project"))
        .env("TMPDIR", scratch.0.join("tmp"));
    run(command)
}

/// The run's private directories in `scratch`'s temporary directory.
fn private_dirs(scratch: &Scratch) -> Vec<String> {
    std::fs::read_dir(scratch.0.join("tmp"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("gro-"))
        .collect()
}

/// Where gro's own code writes the whole project, a program's directory
/// under `.git` is refused, exit 2, naming the command, before the box and
/// before anything is made; `--allow-write=` naming it too is the way
/// through, which runs; and a command whose code writes no root honors it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_program_s_directory_gro_s_code_would_write_is_refused() {
    let scratch = write_flag_project("verb_box_run_write_corner");
    let (code, stdout, stderr) = in_write_flag_project(
        &scratch,
        &["gen", "--allow-run-write=svelte-kit:.git/hooks"],
    );
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.ends_with(&format!(
            "error: --allow-run-write=svelte-kit:.git/hooks would let Gro's own code write \
             .git/hooks as well, since {BINARY_NAME} gen writes the project and only the kernel \
             box keeps it out of .git, node_modules, and the dot-entries: add \
             --allow-write=.git/hooks to grant it to both\n"
        )),
        "{stderr}"
    );
    assert!(!scratch.0.join("project/src/x.ts").exists());
    assert_eq!(private_dirs(&scratch), Vec::<String>::new());
    // a top-level symlink to `.git`, which the flag doesn't name, is
    // refused before the plan reads its real path
    std::os::unix::fs::symlink(".git", scratch.0.join("project/g")).unwrap();
    let (code, stdout, stderr) =
        in_write_flag_project(&scratch, &["gen", "--allow-run-write=svelte-kit:g"]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.contains(
            "--allow-run-write=svelte-kit:g names g, which leads through a symlink to .git"
        ),
        "{stderr}"
    );
    std::fs::remove_file(scratch.0.join("project/g")).unwrap();
    let (code, stdout, stderr) = in_write_flag_project(
        &scratch,
        &[
            "gen",
            "--allow-write=.git/hooks",
            "--allow-run-write=svelte-kit:.git/hooks",
        ],
    );
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(scratch.0.join("project/src/x.ts").exists(), "{stderr}");
    // gen's check mode writes nothing, so the program's directory is
    // honored
    let (code, stdout, stderr) = in_write_flag_project(
        &scratch,
        &["gen", "--allow-run-write=svelte-kit:.git/hooks", "--check"],
    );
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(!stderr.contains("would let Gro's own code"), "{stderr}");
}

/// A directory a command's grant flag lists inside the project by its text
/// that leads out of it through a symlink is refused, exit 2, before the
/// box and before anything is made, for each directory flag, and so is one
/// leading through a symlink into `.git`, which it doesn't name; one leading
/// through a symlink that stays inside is noted and runs; and `fgro run`
/// notes the one leading out, the path being the person's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_command_s_directory_leading_out_of_the_project_is_refused() {
    let scratch = write_flag_project("verb_box_leaves_project");
    let outside = scratch.0.join("outside").canonicalize().unwrap();
    for flag in [
        "--allow-read=out",
        "--allow-write=out",
        "--allow-run-in=out",
        "--allow-run-write=svelte-kit:out",
    ] {
        let (code, stdout, stderr) = in_write_flag_project(&scratch, &["gen", flag, "--check"]);
        assert_eq!(code, Some(2), "{flag}: {stdout}{stderr}");
        assert!(
            stderr.ends_with(&format!(
                "error: {flag} names out, which leads out of the project to {} through a \
                 symlink: a directory typed inside the project must be inside it, so name {} \
                 itself to grant it\n",
                outside.display(),
                outside.display()
            )),
            "{flag}: {stderr}"
        );
        assert_eq!(private_dirs(&scratch), Vec::<String>::new(), "{flag}");
    }
    // a link inside that lands in `.git`, which the flag doesn't name
    std::os::unix::fs::symlink("../.git", scratch.0.join("project/src/fixtures")).unwrap();
    for flag in [
        "--allow-write=src/fixtures",
        "--allow-run-write=svelte-kit:src/fixtures",
    ] {
        let (code, stdout, stderr) = in_write_flag_project(&scratch, &["gen", flag, "--check"]);
        assert_eq!(code, Some(2), "{flag}: {stdout}{stderr}");
        assert!(
            stderr.ends_with(&format!(
                "error: {flag} names src/fixtures, which leads through a symlink to .git: name \
                 .git itself to grant it\n"
            )),
            "{flag}: {stderr}"
        );
        assert_eq!(private_dirs(&scratch), Vec::<String>::new(), "{flag}");
    }
    std::fs::remove_file(scratch.0.join("project/src/fixtures")).unwrap();
    let inner = scratch.0.join("project/src/inner").canonicalize().unwrap();
    let (code, stdout, stderr) = in_write_flag_project(&scratch, &["gen", "--allow-read=in"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stderr.contains(&format!(
            "note: --allow-read=in grants {}\n",
            inner.display()
        )),
        "{stderr}"
    );
    std::fs::write(scratch.0.join("project/a.mjs"), "").unwrap();
    let (code, stdout, stderr) =
        in_write_flag_project(&scratch, &["run", "--allow-read=out", "a.mjs"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(
        stderr,
        format!(
            "note: --allow-read=out grants {}\nnote: node_modules is a symlink to {}, which the \
             box follows to read\n",
            outside.display(),
            checkout_node_modules().display()
        )
    );
}

/// A grant flag holding the temporary directory, which would give a
/// program the run starts all of its private directory, is refused for a
/// run that starts a program, before anything is made: a flag on its
/// parent, on itself, and on `/`, each naming the flag and the fix, a
/// program's write directory on it, and a read flag on it under a `TMPDIR`
/// that's a symlink to it, refused by its real path; a write flag on it,
/// which gives programs nothing, runs, as does a flag beside it, and a run
/// that starts no program under the same flag.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_flag_holding_the_temporary_directory_is_refused() {
    let scratch = probe_tree("verb_box_temp_held");
    let root = std::fs::canonicalize(&scratch.0).unwrap();
    let temp = root.join("tmp");
    for (flag, rule) in [
        (format!("--allow-read={}", root.display()), root.clone()),
        (format!("--allow-run-in={}", temp.display()), temp.clone()),
        ("--allow-read=/".to_owned(), PathBuf::from("/")),
    ] {
        let mut args = probe_args();
        args.push(flag.clone());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (code, stdout, stderr) = run(in_tree(fgro_command(&args), &scratch));
        assert_eq!(code, Some(2), "{flag}: {stdout}{stderr}");
        let spelled = flag.split_once('=').unwrap().0;
        assert!(
            stderr.ends_with(&format!(
                "error: the kernel box makes the run's private directory in the OS's temporary \
                 directory, {}, and {spelled}={} holds it, so every program the run starts could \
                 read the others' temporary directories there: narrow {spelled} to a directory \
                 that doesn't hold {}, or point TMPDIR elsewhere\n",
                temp.display(),
                rule.display(),
                temp.display()
            )),
            "{flag}: {stderr}"
        );
        let made: Vec<_> = std::fs::read_dir(&temp)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("gro-"))
            .collect();
        assert!(made.is_empty(), "{flag}: {made:?}");
    }
    // a program's write directory holds it for that program; a write flag,
    // which gives programs nothing, read included, holds nothing of theirs
    let mut args = probe_args();
    args.push(format!("--allow-run-write=python3:{}", temp.display()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, stdout, stderr) = run(in_tree(fgro_command(&args), &scratch));
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.ends_with(&format!(
            "error: the kernel box makes the run's private directory in the OS's temporary \
             directory, {}, and --allow-run-write=python3:{} holds it, so python3 could read \
             every other program's temporary directory there: narrow python3's directories to \
             ones that don't hold {}, or point TMPDIR elsewhere\n",
            temp.display(),
            temp.display(),
            temp.display()
        )),
        "{stderr}"
    );
    let mut args = probe_args();
    args.push(format!("--allow-write={}", temp.display()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, stdout, stderr) = run(in_tree(fgro_command(&args), &scratch));
    assert_ne!(code, Some(2), "{stdout}{stderr}");
    assert!(!stderr.contains("holds it"), "{stderr}");
    // a `TMPDIR` that's a symlink to it is held by its real path, which the
    // refusal names
    let linked = root.join("tmp_link");
    std::os::unix::fs::symlink(&temp, &linked).unwrap();
    let mut args = probe_args();
    args.push(format!("--allow-read={}", temp.display()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut command = in_tree(fgro_command(&args), &scratch);
    command.env("TMPDIR", &linked);
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.contains(&format!(
            "temporary directory, {}, and --allow-read={} holds it",
            temp.display(),
            temp.display()
        )),
        "{stderr}"
    );
    // beside it, not holding it
    std::fs::create_dir(root.join("tmpx")).unwrap();
    let mut args = probe_args();
    args.push(format!("--allow-read={}", root.join("tmpx").display()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, stdout, stderr) = run(in_tree(fgro_command(&args), &scratch));
    assert_ne!(code, Some(2), "{stdout}{stderr}");
    assert!(!stderr.contains("holds it"), "{stderr}");
    // `format --check` starts no program, so makes no private directory
    let flag = format!("--allow-read={}", root.display());
    let (code, stdout, stderr) = run(in_tree(
        fgro_command(&["format", &flag, "--check"]),
        &scratch,
    ));
    assert_ne!(code, Some(2), "{stdout}{stderr}");
    assert!(!stderr.contains("holds it"), "{stderr}");
    assert!(!stderr.contains("expected no unknown keys"), "{stderr}");
}

/// A temporary directory inside the project is refused for a run that
/// makes its private directory there, before anything is made, and isn't
/// swept; a run that makes none runs.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_temporary_directory_in_the_project_is_refused() {
    let scratch = probe_tree("verb_box_temp");
    let project = scratch.0.join("project");
    // a leftover the sweep would remove, were it swept
    std::fs::create_dir(project.join("src/gro-999999999-1")).unwrap();
    let args = probe_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut command = in_tree(fgro_command(&args), &scratch);
    command.env("TMPDIR", project.join("src"));
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.ends_with(&format!(
            "error: the kernel box makes the run's private directory in the OS's temporary \
             directory, and {} is inside the project, where the run could write what later \
             commands read: point TMPDIR outside the project\n",
            project.join("src").display()
        )),
        "{stderr}"
    );
    let entries: Vec<_> = std::fs::read_dir(project.join("src"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("gro-"))
        .collect();
    assert_eq!(entries, ["gro-999999999-1"], "{stderr}");
    // the project by another path, `/proc/self/root`'s, which resolves to
    // it, is the project
    let other_name = Path::new("/proc/self/root").join(project.strip_prefix("/").unwrap());
    let mut command = in_tree(fgro_command(&args), &scratch);
    command.env("TMPDIR", other_name.join("src"));
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.contains("point TMPDIR outside the project"),
        "{stderr}"
    );
    // `format --check` starts no program, so makes no private directory
    let mut command = in_tree(fgro_command(&["format", "--check"]), &scratch);
    command.env("TMPDIR", project.join("src"));
    let (code, stdout, stderr) = run(command);
    assert_ne!(code, Some(2), "{stdout}{stderr}");
    assert!(!stderr.contains("point TMPDIR"), "{stderr}");
}

/// Why a private user and mount namespace can't bind-mount here, by trying
/// it with `unshare`, none when it can: the `AppArmor` policy restricting user
/// namespaces refuses one, as does a sandbox that refuses nested ones.
fn bind_mount_unavailable_reason(scratch: &Scratch) -> Option<String> {
    let (from, to) = (
        scratch.0.join("bind_probe_from"),
        scratch.0.join("bind_probe_to"),
    );
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let output = Command::new("unshare")
        .args(["-rm", "mount", "--bind"])
        .args([&from, &to])
        .output();
    match output {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(format!(
            "this case needs a private user and mount namespace that can bind-mount, and \
             `unshare -rm mount --bind` failed ({}: {})",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(error) => Some(format!(
            "this case needs `unshare` to make a private user and mount namespace, and it \
             didn't start ({error})"
        )),
    }
}

/// The project bind-mounted at another path is the project: a `TMPDIR`
/// beneath the mount, which the run's text check of the path misses, is
/// refused by the directory's identity, before anything is made. It runs
/// in a private user and mount namespace, and says why it skips where one
/// can't bind-mount (user namespaces refused).
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_temporary_directory_in_the_project_s_bind_mount_is_refused() {
    let scratch = probe_tree("verb_box_bind");
    if let Some(reason) = bind_mount_unavailable_reason(&scratch) {
        eprintln!("skipped: {reason}");
        return;
    }
    let project = scratch.0.join("project");
    let bind = scratch.0.join("bind");
    std::fs::create_dir(&bind).unwrap();
    let mut wrapper = Command::new("unshare");
    wrapper.args([
        "-rm",
        "sh",
        "-c",
        "mount --bind \"$1\" \"$2\" && shift 2 && exec \"$@\"",
        "sh",
    ]);
    wrapper.args([&project, &bind]);
    let args = probe_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut command = in_tree(support::wrapped_fgro_command(wrapper, &args), &scratch);
    command.env("TMPDIR", bind.join("src"));
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(
        stderr.ends_with(&format!(
            "error: the kernel box makes the run's private directory in the OS's temporary \
             directory, and {} is inside the project, where the run could write what later \
             commands read: point TMPDIR outside the project\n",
            bind.join("src").display()
        )),
        "{stderr}"
    );
    let made: Vec<_> = std::fs::read_dir(project.join("src"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("gro-"))
        .collect();
    assert!(made.is_empty(), "{made:?}");
}
