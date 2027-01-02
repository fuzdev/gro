//! Links `fgro` without its unwind tables (`no_unwind_tables.ld`) in a build
//! with the `snapshot` feature when `GRO_NO_UNWIND_TABLES` is `1`, which
//! `cargo xtask build` sets for the release profile alone.
//!
//! The variable and not the profile: this can't tell `profiling`, whose tables
//! a profiler walks stacks by, from `release` but by what cargo says of its
//! debug information, and cargo links a binary's own unit tests with the
//! binary's arguments, where a test catches a panic, which takes the tables.

/// The variable `cargo xtask build` sets (`crates/xtask/src/snapshot.rs`).
const NO_UNWIND_TABLES: &str = "GRO_NO_UNWIND_TABLES";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed={NO_UNWIND_TABLES}");
    let wanted = std::env::var_os(NO_UNWIND_TABLES).is_some_and(|value| value == "1");
    // a plain build keeps its tables whatever the shell sets
    if wanted && std::env::var_os("CARGO_FEATURE_SNAPSHOT").is_some() {
        // the linker names the file in no output
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/no_unwind_tables.ld");
        println!("cargo:rerun-if-changed=no_unwind_tables.ld");
        println!("cargo:rustc-link-arg-bins=-T{script}");
    }
}
