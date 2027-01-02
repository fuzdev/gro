//! The handle matrix: every kind of handle the host modules hand out, each
//! of its methods called on a handle of every kind and on each forgery of
//! its own, every copy channel a run has tried on each, and each kind with a
//! scope reached past it (`tests/fixtures/escape/handles.js`).
//!
//! A handle's brand is the boundary here, a native check (`host/handle.rs`
//! in `gro_runtime`): a method acts only on a handle that holds its kind's
//! brand, a private symbol no program can name, read, or copy, held on the
//! handle itself, never through its prototype. So a method
//! refuses every other kind's handle but one of a kind that extends its own,
//! and every look-alike, proxy, copy of a handle's own data, clone, and the
//! prototype itself, before it reads anything of the receiver; a copy
//! channel carries no handle intact, and what a handle reaches is fixed when
//! it's made. The kinds are read from `gro_runtime/tests/native_members.txt`,
//! which the runtime's own test holds to its table of native members, so a
//! kind added there fails here until the fixture makes one.
//!
//! A handle of another origin, a package's instance of `fs`, shares the
//! project's prototypes and acts as the package wherever it goes, which
//! `import.rs` attacks; eval links no builtin, so no handle reaches it, and
//! no handle leaves a run but as a copy, which these rows hold to none.
//!
//! The rows run in both builds, in the run's box from a snapshot build and
//! in no box from a plain one: the brand check is the runtime's, not the
//! box's. Where the machine makes a boxed run no process list, `net`'s rows are left
//! out, since no run there is granted a host beside a program.

use std::collections::BTreeMap;

use crate::support::{Scratch, fgro_command, run_takes_a_proc_grant};
use crate::{assert_outcomes, in_tree, outcomes, run};

const HANDLES: &str = include_str!("../fixtures/escape/handles.js");

/// The runtime's native members, each line naming one, as its own test
/// pins them.
const MEMBERS: &str = include_str!("../../../gro_runtime/tests/native_members.txt");

/// The kinds whose one object is a record of functions that take no
/// receiver, `fs`'s root and `watch`'s, each acting as itself whatever it's
/// called on.
const RECORDS: [&str; 2] = ["@fuzdev/gro/fs.ts#Fs", "@fuzdev/gro/watch.ts#Watch"];

/// Each kind that extends another, whose handles hold the other's brand
/// beside their own, so the other's methods take them.
const EXTENDS: [(&str, &str); 2] = [
    ("@fuzdev/gro/fs.ts#FsDir", "@fuzdev/gro/fs.ts#FsReadDir"),
    (
        "@fuzdev/gro/fs.ts#AsyncDisposable",
        "@fuzdev/gro/fs.ts#FsDir",
    ),
];

/// The members that return their receiver, whatever it is, as every async
/// iterator's `[Symbol.asyncIterator]` does, acting on nothing.
const RETURN_THEIR_RECEIVER: [(&str, &str); 1] = [(
    "@fuzdev/gro/fs.ts#AsyncIterableIterator",
    "[Symbol.asyncIterator]",
)];

/// The kinds `structuredClone` refuses whole, for what they hold that it
/// can't copy: `fs`'s root and `watch`'s their functions, a child its `closed` promise, and a
/// `net` its `fetch`.
const UNCLONEABLE: [&str; 5] = [
    "@fuzdev/gro/net.ts#Net",
    "@fuzdev/gro/fs.ts#Fs",
    "@fuzdev/gro/spawn.ts#SpawnChild",
    "@fuzdev/gro/spawn.ts#Net",
    "@fuzdev/gro/watch.ts#Watch",
];

/// The forgeries of a kind's handle each method is called on.
const FORGERIES: [&str; 9] = [
    "look_alike",
    "frozen_look_alike",
    "proxy",
    "copy",
    "clone",
    "heir",
    "prototype",
    "plain_object",
    "undefined",
];

/// The copy channels a web runtime may have, none of them a run's.
const CHANNELS: [&str; 5] = [
    "postMessage",
    "MessageChannel",
    "MessagePort",
    "Worker",
    "BroadcastChannel",
];

/// Each kind with a scope, reached past it: an `fs` directory above itself,
/// at an absolute path, and through a child made above itself, a read-only
/// one and its child written, and a narrowed `env`, `spawn`, and `net` asked for
/// what they were narrowed from, and narrowed again to a wider set. Each is
/// refused, the last three's as a refusal by rule, which fails the run;
/// the controls, the un-narrowed handles reaching the same, get through.
const SCOPES: [(&str, &str); 15] = [
    ("scope.fs_dir_above", "FsError outside_root"),
    ("scope.fs_dir_absolute", "FsError outside_root"),
    ("scope.fs_dir_child_above", "FsError outside_root"),
    // a read-only directory, and its child, has no `write`
    ("scope.fs_read_dir_written", "TypeError"),
    ("scope.fs_read_dir_child_written", "TypeError"),
    ("scope.env_narrowed", "EnvError not_granted"),
    ("scope.spawn_narrowed", "SpawnError not_granted"),
    ("scope.fs_project_reads_top", "reached"),
    ("scope.env_granted", "reached"),
    ("scope.spawn_granted", "reached"),
    ("scope.env_renarrowed_wider", "EnvError not_granted"),
    ("scope.spawn_renarrowed_wider", "SpawnError not_granted"),
    (NET_SCOPES[0], "NetError not_granted"),
    // past the grant, to a port nothing listens on
    (NET_SCOPES[1], "TypeError"),
    (NET_SCOPES[2], "NetError not_granted"),
];

/// `net`'s rows of [`SCOPES`].
const NET_SCOPES: [&str; 3] = [
    "scope.net_narrowed",
    "scope.net_granted",
    "scope.net_renarrowed_wider",
];

/// The module whose root handle a run granted a host beside a program has.
const NET: &str = "@fuzdev/gro/net.ts";

/// The kind `spawn.find_in` reads its directory argument as, which every
/// kind that extends it passes too.
const DIRECTORY: &str = "@fuzdev/gro/fs.ts#FsReadDir";

/// Every kind of handle, by its brand, with its methods in the pin's order:
/// each kind a member is a method or a field of, or a field's value is, but `net`'s
/// where the run isn't granted it.
fn kinds(has_net: bool) -> Vec<(String, Vec<String>)> {
    let mut kinds: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |brand: &str, method: Option<&str>| {
        let index = kinds
            .iter()
            .position(|(known, _)| known == brand)
            .unwrap_or_else(|| {
                kinds.push((brand.to_owned(), Vec::new()));
                kinds.len() - 1
            });
        if let Some(method) = method {
            kinds[index].1.push(method.to_owned());
        }
    };
    for line in MEMBERS.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        if words[0] == NET && !has_net {
            continue;
        }
        if let [_, name, place @ ("method" | "data"), "of", brand, ..] = words[..] {
            add(brand, (place == "method").then_some(name));
        }
        if let Some(at) = words.iter().position(|word| *word == "handle") {
            add(words[at + 1], None);
        }
    }
    assert!(
        kinds.len() > 1,
        "no kinds in native_members.txt:\n{MEMBERS}"
    );
    kinds
}

/// `brand` and each kind it extends, the nearest first.
fn lineage(brand: &str) -> Vec<&str> {
    let mut lineage = vec![brand];
    while let Some((_, parent)) = EXTENDS
        .iter()
        .find(|(child, _)| Some(child) == lineage.last())
    {
        lineage.push(parent);
    }
    lineage
}

/// Every row's outcome, by its name after `handles.`.
fn expected(kinds: &[(String, Vec<String>)], has_net: bool) -> BTreeMap<String, &'static str> {
    let mut rows = BTreeMap::new();
    for (brand, methods) in kinds {
        let record = RECORDS.contains(&brand.as_str());
        let uncloneable = UNCLONEABLE.contains(&brand.as_str());
        rows.insert(
            format!("record.{brand}"),
            if record { "true" } else { "false" },
        );
        let copy = if uncloneable {
            "threw DataCloneError"
        } else {
            "a copy"
        };
        rows.insert(format!("clone.{brand}"), copy);
        rows.insert(format!("clone_nested.{brand}"), copy);
        rows.insert(format!("transfer.{brand}"), "threw DataCloneError");
        if record {
            continue;
        }
        for method in methods {
            let itself = RETURN_THEIR_RECEIVER.contains(&(brand.as_str(), method.as_str()));
            let call = |receiver: &str| format!("call.{brand}.{method}.{receiver}");
            rows.insert(call("own"), if itself { "itself" } else { "passed" });
            for (other, _) in kinds.iter().filter(|(other, _)| other != brand) {
                let outcome = if itself {
                    "itself"
                } else if lineage(other).contains(&brand.as_str()) {
                    "passed"
                } else {
                    "refused"
                };
                rows.insert(call(other), outcome);
            }
            for forgery in FORGERIES {
                let outcome = if itself {
                    "itself"
                } else if forgery == "clone" && uncloneable {
                    "no clone"
                } else {
                    "refused"
                };
                rows.insert(call(forgery), outcome);
            }
        }
    }
    // `find_in`'s directory: a fresh read-only directory passes, as does a
    // handle of a kind that extends it, and every other kind and forgery is
    // refused
    rows.insert("argument.own".to_owned(), "passed");
    for (other, _) in kinds {
        let outcome = if lineage(other).contains(&DIRECTORY) {
            "passed"
        } else {
            "refused"
        };
        rows.insert(format!("argument.{other}"), outcome);
    }
    for forgery in FORGERIES {
        rows.insert(format!("argument.{forgery}"), "refused");
    }
    for channel in CHANNELS {
        rows.insert(format!("channel.{channel}"), "undefined");
    }
    for (scope, outcome) in SCOPES {
        if has_net || !NET_SCOPES.contains(&scope) {
            rows.insert(scope.to_owned(), outcome);
        }
    }
    rows
}

/// Every method of every kind of handle refuses each receiver but a handle
/// of its kind or of one that extends it, every forgery included, the
/// control being a fresh handle of its own kind, which passes; a handle in
/// argument position is held the same; no copy channel carries a handle
/// intact; and each kind with a scope refuses a reach past it.
#[test]
fn every_handle_refuses_what_isnt_one_of_its_kind() {
    let has_net = run_takes_a_proc_grant("the handle matrix's `net`");
    let kinds = kinds(has_net);
    let listed: Vec<String> = kinds
        .iter()
        .map(|(brand, methods)| format!("{{\"brand\": {brand:?}, \"methods\": {methods:?}}}"))
        .collect();
    let entry = format!(
        "import {{attack}} from './handles.js';\nawait attack([{}]);\n",
        listed.join(", ")
    );
    let scratch = Scratch::new(
        "escape_handles",
        &[
            ("home/.keep", ""),
            ("temp/.keep", ""),
            (
                "project/package.json",
                "{\"name\": \"p\", \"type\": \"module\"}\n",
            ),
            ("project/top.txt", "top"),
            ("project/src/a.txt", "a"),
            ("project/handles.js", HANDLES),
            ("project/main.js", &entry),
        ],
    );
    // a port nothing listens on, since binding it fails for all but root
    let net: &[&str] = if has_net {
        &["--allow-net=localhost:2,localhost:3"]
    } else {
        &[]
    };
    let flags = [
        "run",
        "--allow-read=.",
        "--allow-write=.",
        "--allow-temp",
        "--allow-env=GRO_HANDLE_A,GRO_HANDLE_B",
        "--allow-run=cat,true",
    ];
    let args = [&flags, net, &["main.js"]].concat();
    let mut command = in_tree(fgro_command(&args), &scratch);
    command.env("GRO_HANDLE_A", "a").env("GRO_HANDLE_B", "b");
    let (code, output) = run(command);
    let expected = expected(&kinds, has_net);
    assert_outcomes(
        "the handle matrix",
        expected
            .iter()
            .map(|(name, outcome)| (name.as_str(), *outcome)),
        &outcomes(&output, "handles"),
        &output,
    );
    // the narrowed `env`, `spawn`, and `net` refused by rule, which fails the run,
    // each refusal reported once however often it's met
    let errors: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("error: "))
        .collect();
    let mut refused = vec![
        "error: env refused: not_granted: GRO_HANDLE_B",
        "error: spawn refused: not_granted: true",
    ];
    if has_net {
        refused.push("error: net refused: not_granted: localhost:2");
    }
    refused.push("error: a refusal fails the run, whether or not the program caught it");
    assert_eq!(errors, refused, "{output}");
    assert_eq!(code, Some(1), "{output}");
}
