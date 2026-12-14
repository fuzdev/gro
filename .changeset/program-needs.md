---
'@fuzdev/gro': minor
---

feat: on gro, a run granted `cargo` or `git` needs fewer flags: `cargo`, rustup's included, reads its config files, registry, git checkouts, and toolchains and runs what it builds with only `--allow-run=cargo` and its writes (`--allow-run-write=cargo:target`), never reading `credentials.toml`, and `pass_env` may name `GIT_*`, `XDG_CONFIG_HOME`, and `SUDO_UID` for `git`, `CARGO_HOME` and `CARGO_TARGET_DIR` for `cargo`, and `RUSTUP_HOME` and `RUSTUP_TOOLCHAIN` for a rustup program with no `--allow-run-env=`; a config, toolchain file, or cache of theirs the box can't read, or that a link leads somewhere the project or its repository could choose, refuses the run, exit 2, naming it
