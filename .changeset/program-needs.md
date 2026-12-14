---
'@fuzdev/gro': minor
---

feat: on gro, a run granted `cargo` or `git` needs fewer flags
- `cargo`, rustup's included, needs only `--allow-run=cargo` and its writes (`--allow-run-write=cargo:target`): it reads its config files, registry, git checkouts, and toolchains, never `credentials.toml`, and runs what it builds
- `pass_env` needs no `--allow-run-env=` for `GIT_*`, `XDG_CONFIG_HOME`, and `SUDO_UID` for `git`, `CARGO_HOME` and `CARGO_TARGET_DIR` for `cargo`, and `RUSTUP_HOME` and `RUSTUP_TOOLCHAIN` for a rustup program
- a config, toolchain file, or cache of theirs that the box can't read, or that a link leads somewhere the project or its repository could choose, refuses the run, exit 2, naming it
