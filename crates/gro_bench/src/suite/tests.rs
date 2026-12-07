use super::*;

fn parse(json: &str) -> Result<Suite, BenchError> {
    let suite: Suite = serde_json::from_str(json).map_err(|source| BenchError::SuiteParse {
        path: PathBuf::from("test.json"),
        source,
    })?;
    suite.validate()?;
    Ok(suite)
}

#[test]
fn parses_with_defaults() {
    let suite = parse(
        r#"{
                "name": "s", "version": 2, "samples": 6,
                "runtimes": [{"name": "deno", "program": "deno", "args": ["run", {"file": "shim.js"}]}],
                "workloads": [{"name": "w", "script": "w.js"}]
            }"#,
    )
    .unwrap();
    let runtime = &suite.runtimes[0];
    assert_eq!(
        runtime.args,
        [
            Arg::Text("run".to_owned()),
            Arg::File(FileArg {
                file: PathBuf::from("shim.js")
            }),
        ]
    );
    assert_eq!(runtime.version_args, ["--version"]);
    assert_eq!(runtime.v8_args, None);
    assert!(runtime.env.is_empty());
    assert_eq!(runtime.cold, None);
    assert_eq!(suite.workloads[0].warmup, 0);
    assert!(!suite.workloads[0].cold);
    assert_eq!(suite.workloads[0].weight, 1);
    assert_eq!(suite.corpora, None);
}

#[test]
fn a_cold_workload_needs_every_runtime_to_say_how_it_goes_cold() {
    let suite = |node_cold: &str| {
        format!(
            r#"{{
                    "name": "s", "version": 1, "samples": 2,
                    "runtimes": [
                        {{"name": "deno", "program": "deno", "env": {{"A": "1"}}, "cold": {{"args": ["--no-code-cache"], "env": {{"B": "0"}}}}}},
                        {{"name": "node", "program": "node"{node_cold}}}
                    ],
                    "workloads": [{{"name": "w", "script": "w.js", "cold": true, "weight": 3, "collection": "c"}}],
                    "corpora": {{"path": "../corpora", "collections": {{"c": "abc"}}}}
                }}"#
        )
    };
    assert!(matches!(
        parse(&suite("")),
        Err(BenchError::SuiteInvalid(message)) if message.contains("`node`")
    ));
    let parsed = parse(&suite(r#", "cold": {}"#)).unwrap();
    assert_eq!(parsed.runtimes[1].cold, Some(Cold::default()));
    let deno = &parsed.runtimes[0];
    assert_eq!(deno.env, BTreeMap::from([("A".to_owned(), "1".to_owned())]));
    let cold = deno.cold.as_ref().unwrap();
    assert_eq!(cold.args, [Arg::Text("--no-code-cache".to_owned())]);
    assert_eq!(cold.env, BTreeMap::from([("B".to_owned(), "0".to_owned())]));
    assert_eq!(parsed.workloads[0].weight, 3);
    assert_eq!(
        parsed.corpora,
        Some(CorporaPin {
            path: PathBuf::from("../corpora"),
            collections: BTreeMap::from([("c".to_owned(), "abc".to_owned())])
        })
    );
}

#[test]
fn rows_pair_each_workload_with_every_runtime() {
    let suite = parse(
        r#"{"name":"s","version":1,"samples":2,
                "runtimes":[{"name":"a","program":"a"},{"name":"b","program":"b"}],
                "workloads":[{"name":"x","script":"x.js"},{"name":"y","script":"y.js"}]}"#,
    )
    .unwrap();
    let rows: Vec<(&str, &str)> = suite
        .rows()
        .map(|(workload, runtime)| (workload.name.as_str(), runtime.name.as_str()))
        .collect();
    assert_eq!(rows, [("x", "a"), ("x", "b"), ("y", "a"), ("y", "b")]);
    // the per-runtime list of workloads is gone, so naming one is an unknown field
    assert!(matches!(
        parse(
            r#"{"name":"s","version":1,"samples":2,
                    "runtimes":[{"name":"a","program":"a","workloads":["x"]}],
                    "workloads":[{"name":"x","script":"x.js"}]}"#
        ),
        Err(BenchError::SuiteParse { .. })
    ));
}

#[test]
fn a_workload_that_names_its_runtimes_runs_only_under_them() {
    let suite = |workloads: &str, extra: &str| {
        format!(
            r#"{{"name":"s","version":1,"samples":2,
                    "runtimes":[{{"name":"a","program":"a","stdout":"envelope"}},{{"name":"b","program":"b","stdout":"envelope"}}],
                    "workloads":[{workloads}]{extra}}}"#
        )
    };
    let named = parse(&suite(
        r#"{"name":"x","script":"x.js","runtimes":["b"]},{"name":"y","script":"y.js"}"#,
        "",
    ))
    .unwrap();
    let rows: Vec<(&str, &str)> = named
        .rows()
        .map(|(workload, runtime)| (workload.name.as_str(), runtime.name.as_str()))
        .collect();
    assert_eq!(rows, [("x", "b"), ("y", "a"), ("y", "b")]);
    // absent names no key, so a suite that names none keeps its hash
    let plain = parse(&suite(r#"{"name":"x","script":"x.js"}"#, "")).unwrap();
    let json = serde_json::to_string(&plain.workloads[0]).unwrap();
    assert!(!json.contains("runtimes"), "{json}");
    for (workloads, extra, message) in [
        (
            r#"{"name":"x","script":"x.js","runtimes":[]}"#,
            "",
            "the workload `x` names no runtime to run under",
        ),
        (
            r#"{"name":"x","script":"x.js","runtimes":["b","b"]}"#,
            "",
            "the workload `x` runtime name `b` is used twice",
        ),
        (
            r#"{"name":"x","script":"x.js","runtimes":["c"]}"#,
            "",
            "the workload `x` names the runtime `c`, which the suite doesn't have",
        ),
        (
            r#"{"name":"x","script":"x.js","runtimes":["b"]}"#,
            r#","parity":["a","b"]"#,
            "the workload `x` doesn't run under the parity runtime `a`, and parity holds on every workload",
        ),
    ] {
        match parse(&suite(workloads, extra)) {
            Err(BenchError::SuiteInvalid(found)) => assert_eq!(found, message),
            other => panic!("{workloads}: {other:?}"),
        }
    }
    // a cold workload needs a `cold` entry only on the runtimes it runs under
    let cold = |runtimes: &str| {
        format!(
            r#"{{"name":"s","version":1,"samples":2,
                    "runtimes":[{{"name":"a","program":"a"}},{{"name":"b","program":"b","cold":{{}}}}],
                    "workloads":[{{"name":"x","script":"x.js","cold":true{runtimes}}}]}}"#
        )
    };
    assert!(parse(&cold(r#","runtimes":["b"]"#)).is_ok());
    assert!(matches!(
        parse(&cold("")),
        Err(BenchError::SuiteInvalid(message)) if message.contains("the runtime `a` has no `cold` entry")
    ));
}

#[test]
fn a_workload_can_run_inside_a_corpora_collection() {
    // `pins` is the `corpora.collections` object's body, none without one
    let suite = |pins: Option<&str>, workloads: &str| {
        let corpora = pins.map_or(String::new(), |pins| {
            format!(r#", "corpora": {{"path": "../corpora", "collections": {{{pins}}}}}"#)
        });
        format!(
            r#"{{"name": "s", "version": 1, "samples": 2,
                    "runtimes": [{{"name": "r", "program": "r"}}],
                    "workloads": [{workloads}]{corpora}}}"#
        )
    };
    let parsed = parse(&suite(
        Some(r#""fuz_util": "abc""#),
        r#"{"name": "w", "script": "dir/w.js", "collection": "fuz_util"},
               {"name": "v", "script": "dir/w.js", "collection": "fuz_util"},
               {"name": "x", "script": "x.js", "collection": "fuz_util"},
               {"name": "y", "script": "x.js"}"#,
    ))
    .unwrap();
    assert_eq!(parsed.workloads[0].collection.as_deref(), Some("fuz_util"));
    assert_eq!(parsed.workloads[3].collection, None);
    assert_eq!(
        parsed.corpora.unwrap().collections,
        BTreeMap::from([("fuz_util".to_owned(), "abc".to_owned())])
    );
    // a collection needs the corpora it's copied from
    assert!(matches!(
        parse(&suite(None, r#"{"name": "w", "script": "w.js", "collection": "c"}"#)),
        Err(BenchError::SuiteInvalid(message)) if message.contains("pins no `corpora`")
    ));
    // one plain directory name
    for bad in ["", ".", "..", "a/b", "/a", "a/", r"a\\b"] {
        assert!(
            matches!(
                parse(&suite(Some(r#""c": "a""#), &format!(r#"{{"name": "w", "script": "w.js", "collection": "{bad}"}}"#))),
                Err(BenchError::SuiteInvalid(ref message)) if message.contains("single directory name")
            ),
            "{bad}"
        );
    }
    // two scripts can't be one entry of a collection
    assert!(matches!(
        parse(&suite(
            Some(r#""c": "a""#),
            r#"{"name": "w", "script": "a/w.js", "collection": "c"},
                   {"name": "v", "script": "b/w.js", "collection": "c"}"#
        )),
        Err(BenchError::SuiteInvalid(message)) if message.contains("entry `w.js`")
    ));
    // but they can in different collections
    assert!(
        parse(&suite(
            Some(r#""c": "a", "d": "b""#),
            r#"{"name": "w", "script": "a/w.js", "collection": "c"},
                   {"name": "v", "script": "b/w.js", "collection": "d"}"#
        ))
        .is_ok()
    );
    // a script naming no file
    assert!(matches!(
        parse(&suite(Some(r#""c": "a""#), r#"{"name": "w", "script": "..", "collection": "c"}"#)),
        Err(BenchError::SuiteInvalid(message)) if message.contains("names no file")
    ));
}

#[test]
fn the_corpora_pin_names_exactly_the_collections_read() {
    let suite = |pins: &str, collections: &[&str]| {
        let workloads: Vec<String> = collections
            .iter()
            .enumerate()
            .map(|(i, c)| {
                format!(r#"{{"name": "w{i}", "script": "w{i}.js", "collection": "{c}"}}"#)
            })
            .chain(std::iter::once(
                r#"{"name": "plain", "script": "p.js"}"#.to_owned(),
            ))
            .collect();
        format!(
            r#"{{"name": "s", "version": 1, "samples": 2,
                    "runtimes": [{{"name": "r", "program": "r"}}],
                    "workloads": [{}],
                    "corpora": {{"path": "../corpora", "collections": {{{pins}}}}}}}"#,
            workloads.join(", ")
        )
    };
    assert!(parse(&suite(r#""a": "1", "b": "2""#, &["a", "b", "a"])).is_ok());
    // a workload naming a collection the pin doesn't
    assert!(matches!(
        parse(&suite(r#""a": "1""#, &["a", "b"])),
        Err(BenchError::SuiteInvalid(message))
            if message.contains("`w1` names the collection `b`, which `corpora.collections` doesn't pin")
    ));
    // a pin for a collection no workload names
    assert!(matches!(
        parse(&suite(r#""a": "1", "z": "2""#, &["a"])),
        Err(BenchError::SuiteInvalid(message))
            if message.contains("pins `z`, which no workload names")
    ));
    // a pin of nothing
    assert!(matches!(
        parse(&suite("", &[])),
        Err(BenchError::SuiteInvalid(message)) if message.contains("pins no collection")
    ));
    // the whole-tree pin is gone, so naming it is an unknown field
    assert!(matches!(
        parse(&suite(r#""a": "1"}, "tree": {"x": "y""#, &["a"])),
        Err(BenchError::SuiteParse { .. })
    ));
}

#[test]
fn an_absent_collection_leaves_the_config_hash_alone() {
    let json = |collection: &str, corpora: &str| {
        format!(
            r#"{{"name":"s","version":1,"samples":4,"runtimes":[{{"name":"r","program":"r"}}],
                    "workloads":[{{"name":"w","script":"w.js"{collection}}}]{corpora}}}"#
        )
    };
    let absent = parse(&json("", "")).unwrap();
    let value = serde_json::to_value(&absent).unwrap();
    // absent serializes as no key, so the hash of a suite without collections is unchanged
    assert!(value["workloads"][0].get("collection").is_none(), "{value}");
    let present = parse(&json(
        r#","collection":"c""#,
        r#","corpora":{"path":"p","collections":{"c":"t"}}"#,
    ))
    .unwrap();
    assert_ne!(absent.config_hash(), present.config_hash());
    let other = parse(&json(
        r#","collection":"d""#,
        r#","corpora":{"path":"p","collections":{"d":"t"}}"#,
    ))
    .unwrap();
    assert_ne!(present.config_hash(), other.config_hash());
    // a re-pin moves the hash
    let repinned = parse(&json(
        r#","collection":"c""#,
        r#","corpora":{"path":"p","collections":{"c":"u"}}"#,
    ))
    .unwrap();
    assert_ne!(present.config_hash(), repinned.config_hash());
}

#[test]
fn the_baseline_suite_is_valid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("suites/baseline");
    let suite = Suite::load(&dir.join("suite.json")).unwrap();
    for workload in &suite.workloads {
        assert!(
            dir.join(workload.script.as_ref().unwrap()).is_file(),
            "{workload:?}"
        );
    }
    assert!(suite.workloads.iter().any(|w| w.cold));
    let corpora = suite.corpora.as_ref().unwrap();
    // the module-graph rows run inside fuz_util's root, importing only below it
    let graph: Vec<&Workload> = suite
        .workloads
        .iter()
        .filter(|w| w.collection.is_some())
        .collect();
    assert_eq!(graph.len(), 2);
    for workload in graph {
        let collection = workload.collection.as_deref().unwrap();
        assert_eq!(collection, "fuz_util");
        let script = fs::read_to_string(dir.join(workload.script.as_ref().unwrap())).unwrap();
        let imports: Vec<&str> = script
            .lines()
            .filter_map(|line| line.strip_prefix("import '")?.strip_suffix("';"))
            .collect();
        assert!(!imports.is_empty());
        // in the sibling checkout, when there is one: each import is a file of the collection
        let checkout = dir.join(&corpora.path).join("collections").join(collection);
        for import in imports {
            let path = Path::new(import);
            assert!(import.starts_with("./src/lib/"), "{import}");
            assert!(
                path.components()
                    .skip(1)
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
                "{import}"
            );
            assert!(
                !checkout.is_dir() || checkout.join(path).is_file(),
                "{import}"
            );
        }
    }
}

/// The baseline suite's config hash is the one its records carry: the
/// fields added since serialize as no key when absent.
#[test]
fn absent_checks_leave_the_config_hash_alone() {
    let json = r#"{"name":"s","version":1,"samples":4,
            "runtimes":[{"name":"r","program":"r"}],"workloads":[{"name":"w","script":"w.js"}]}"#;
    let suite = parse(json).unwrap();
    let value = serde_json::to_value(&suite).unwrap();
    for key in ["parity", "gate"] {
        assert!(value.get(key).is_none(), "{value}");
    }
    for key in ["stdin", "stdout"] {
        assert!(value["runtimes"][0].get(key).is_none(), "{value}");
    }
    assert!(value["workloads"][0].get("project").is_none(), "{value}");
}

#[test]
fn parity_and_gate_name_what_the_suite_has() {
    let suite = |extra: &str| {
        format!(
            r#"{{"name": "s", "version": 1, "samples": 2,
                    "runtimes": [
                        {{"name": "fgro", "program": "f", "stdin": {{"file": "d.js"}}, "stdout": "envelope"}},
                        {{"name": "deno", "program": "d", "stdout": "envelope"}},
                        {{"name": "box", "program": "f"}}
                    ],
                    "workloads": [{{"name": "w", "script": "w.js"}}, {{"name": "v", "script": "v.js"}}]{extra}}}"#
        )
    };
    let parsed = parse(&suite(
        r#", "parity": ["fgro", "deno"], "gate": {"against": "deno", "runtimes": ["fgro"], "workloads": ["w"]}"#,
    ))
    .unwrap();
    assert_eq!(parsed.runtimes[0].stdout, Some(Stdout::Envelope));
    assert_eq!(
        parsed.runtimes[0].stdin,
        Some(FileArg {
            file: PathBuf::from("d.js")
        })
    );
    assert_eq!(parsed.parity, ["fgro", "deno"]);
    assert_eq!(parsed.gate.as_ref().unwrap().against, "deno");
    for (extra, says) in [
        (r#", "parity": ["fgro"]"#, "at least two"),
        (r#", "parity": ["fgro", "nope"]"#, "`nope`"),
        (r#", "parity": ["fgro", "box"]"#, "no `stdout`"),
        (r#", "parity": ["fgro", "fgro"]"#, "used twice"),
        (
            r#", "gate": {"against": "nope", "runtimes": ["fgro"], "workloads": ["w"]}"#,
            "`nope`",
        ),
        (
            r#", "gate": {"against": "deno", "runtimes": ["fgro"], "workloads": ["x"]}"#,
            "`x`",
        ),
        (
            r#", "gate": {"against": "deno", "runtimes": ["deno"], "workloads": ["w"]}"#,
            "against itself",
        ),
        (
            r#", "gate": {"against": "deno", "runtimes": [], "workloads": ["w"]}"#,
            "at least one",
        ),
    ] {
        assert!(
            matches!(parse(&suite(extra)), Err(BenchError::SuiteInvalid(ref message)) if message.contains(says)),
            "{extra}"
        );
    }
    assert!(matches!(
        parse(&suite(r#", "runtimes": []"#)),
        Err(BenchError::SuiteParse { .. })
    ));
}

/// A pin in the shape a project's `blake3` takes, for suites whose
/// directories aren't hashed.
const PIN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn a_project_holds_its_script_and_names_its_links() {
    // every project here pins its files by `PIN`
    let suite = |workload: &str| {
        let workload = workload.replace(r#""dir": "#, &format!(r#""blake3": "{PIN}", "dir": "#));
        format!(
            r#"{{"name": "s", "version": 1, "samples": 2,
                    "runtimes": [{{"name": "r", "program": "r"}}],
                    "workloads": [{workload}]}}"#
        )
    };
    let parsed = parse(&suite(
        r#"{"name": "w", "script": "p/src/zap.ts", "project": {"dir": "p", "stub_packages": 3, "links": {"@a/b": "../b", "c": "../c"}}}"#,
    ))
    .unwrap();
    let project = parsed.workloads[0].project.as_ref().unwrap();
    assert_eq!(project.stub_packages, 3);
    assert_eq!(project.links.len(), 2);
    assert!(project.packages.is_empty());
    // copied packages beside links, and a git repository of the copy
    let parsed = parse(&suite(
        r#"{"name": "w", "args": [], "git": true, "project": {"dir": "p", "stub_packages": 3, "packages": {"@a/b": "../b", "c": "../c"}, "links": {"d": "../d"}}}"#,
    ))
    .unwrap();
    let workload = &parsed.workloads[0];
    assert!(workload.git);
    let project = workload.project.as_ref().unwrap();
    assert_eq!(project.packages.keys().collect::<Vec<_>>(), ["@a/b", "c"]);
    // no copied package, no key: a suite copying none hashes as before
    let unwritten = parse(&suite(
        r#"{"name": "w", "args": [], "project": {"dir": "p", "packages": {}}}"#,
    ))
    .unwrap();
    let absent = parse(&suite(
        r#"{"name": "w", "args": [], "project": {"dir": "p"}}"#,
    ))
    .unwrap();
    assert_eq!(unwritten.config_hash(), absent.config_hash());
    let serialized = serde_json::to_string(&absent.workloads[0]).unwrap();
    assert!(!serialized.contains(r#""packages""#), "{serialized}");
    assert_ne!(parsed.config_hash(), absent.config_hash());
    for (workload, says) in [
        (
            r#"{"name": "w", "script": "q/zap.ts", "project": {"dir": "p"}}"#,
            "inside its project",
        ),
        (
            r#"{"name": "w", "script": "p", "project": {"dir": "p"}}"#,
            "inside its project",
        ),
        (
            r#"{"name": "w", "script": "p/../q.ts", "project": {"dir": "p"}}"#,
            "inside its project",
        ),
        (
            r#"{"name": "a/b", "script": "p/z.ts", "project": {"dir": "p"}}"#,
            "single directory name",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "links": {"@a": "x"}}}"#,
            "package name",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "links": {".bin": "x"}}}"#,
            "package name",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "links": {"a/b": "x"}}}"#,
            "package name",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "collection": "c", "project": {"dir": "p"}}"#,
            "both",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "stub_packages": 3, "links": {"stub_0002": "x"}}}"#,
            "stub packages",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "packages": {"@a": "x"}}}"#,
            "copies `@a`, which isn't a package name",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "packages": {"../a": "x"}}}"#,
            "isn't a package name",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "stub_packages": 3, "packages": {"stub_0000": "x"}}}"#,
            "copies `stub_0000`, which is one of the 3 stub packages",
        ),
        (
            r#"{"name": "w", "script": "p/z.ts", "project": {"dir": "p", "packages": {"a": "x"}, "links": {"a": "y"}}}"#,
            "both copies and links `a`",
        ),
    ] {
        assert!(
            matches!(parse(&suite(workload)), Err(BenchError::SuiteInvalid(ref message)) if message.contains(says)),
            "{workload}: {:?}",
            parse(&suite(workload))
        );
    }
}

#[test]
fn a_project_pins_its_files_once() {
    let suite = |pins: [&str; 2], dirs: [&str; 2]| {
        parse(&format!(
            r#"{{"name": "s", "version": 1, "samples": 2,
                    "runtimes": [{{"name": "r", "program": "r"}}],
                    "workloads": [
                        {{"name": "w", "script": "{}/w.js", "project": {{"dir": "{}", "blake3": "{}"}}}},
                        {{"name": "v", "script": "{}/v.js", "project": {{"dir": "{}", "blake3": "{}"}}}}
                    ]}}"#,
            dirs[0], dirs[0], pins[0], dirs[1], dirs[1], pins[1]
        ))
    };
    let other = PIN.replace('0', "f");
    let parsed = suite([PIN, PIN], ["p", "p"]).unwrap();
    assert_eq!(
        parsed.project_pins(),
        BTreeMap::from([("p".to_owned(), PIN.to_owned())])
    );
    let parsed = suite([PIN, &other], ["p", "q"]).unwrap();
    assert_eq!(parsed.project_pins().len(), 2);
    // two pins of one directory
    assert!(matches!(
        suite([PIN, &other], ["p", "p"]),
        Err(BenchError::SuiteInvalid(message)) if message.contains("otherwise than another workload")
    ));
    // not a blake3 hash in lowercase hex
    for bad in [
        &PIN[1..],
        &PIN.to_uppercase(),
        &format!("{PIN}0"),
        &PIN.replace('a', "g"),
        "",
    ] {
        assert!(
            matches!(
                suite([bad, bad], ["p", "p"]),
                Err(BenchError::SuiteInvalid(ref message)) if message.contains("lowercase hex")
            ),
            "{bad}"
        );
    }
    // the pin is part of the config
    assert_ne!(
        suite([PIN, PIN], ["p", "p"]).unwrap().config_hash(),
        suite([&other, &other], ["p", "p"]).unwrap().config_hash()
    );
    // and required
    assert!(matches!(
        parse(
            r#"{"name": "s", "version": 1, "samples": 2, "runtimes": [{"name": "r", "program": "r"}],
                    "workloads": [{"name": "w", "script": "p/w.js", "project": {"dir": "p"}}]}"#
        ),
        Err(BenchError::SuiteParse { .. })
    ));
}

/// Each committed suite, by its directory, from `suites/*/suite.json`.
fn committed_suites() -> Vec<(String, PathBuf, Suite)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("suites");
    let mut suites: Vec<(String, PathBuf, Suite)> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|dir| dir.join("suite.json").is_file())
        .map(|dir| {
            let suite = Suite::load(&dir.join("suite.json")).unwrap();
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            (name, dir, suite)
        })
        .collect();
    suites.sort_by(|a, b| a.0.cmp(&b.0));
    suites
}

/// Each project of each committed suite whose files don't hash to its
/// pin, saying what to do.
fn unpinned_projects(suites: &[(String, PathBuf, Suite)]) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, dir, suite) in suites {
        for workload in &suite.workloads {
            let Some(project) = &workload.project else {
                continue;
            };
            let found =
                crate::project::project_blake3(&workload.name, &dir.join(&project.dir)).unwrap();
            if found != project.blake3 {
                problems.push(format!(
                    "the suite `{name}` (v{}) pins its project `{}` by {}, but its files hash to {found}: a change to them bumps the suite's `version` and re-pins the project's `blake3`, or, if the change is a file git doesn't track, remove it",
                    suite.version,
                    project.dir.display(),
                    project.blake3
                ));
            }
        }
    }
    problems
}

/// Each record in `history` of a suite's current version that names
/// other project files than the suite pins: those files changed with the
/// version kept, so records of one version measured different
/// workloads. A record from before projects were recorded names none,
/// and isn't checked.
fn records_of_other_files(suites: &[(String, PathBuf, Suite)], history: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (index, line) in history.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let record = crate::report::read_line(line)
            .unwrap_or_else(|error| panic!("the history's line {}: {error}", index + 1));
        if record.projects.is_empty() {
            continue;
        }
        for (_, _, suite) in suites {
            if record.suite.name == suite.name
                && record.suite.version == suite.version
                && record.projects != suite.project_pins()
            {
                problems.push(format!(
                    "the history's line {} is a record of the suite `{}` v{} that read the project files {:?}, but the suite now pins {:?}: they changed with the version kept, so bump the suite's `version`",
                    index + 1,
                    suite.name,
                    suite.version,
                    record.projects,
                    suite.project_pins()
                ));
            }
        }
    }
    problems
}

/// The guard on the committed suites: each project's files hash to the
/// pin, and no record of a suite's current version read other files, so
/// a change to a project's files moves its suite's `version`.
#[test]
fn the_committed_projects_are_pinned_within_their_version() {
    let suites = committed_suites();
    assert!(
        suites
            .iter()
            .any(|(_, _, suite)| !suite.project_pins().is_empty())
    );
    let unpinned = unpinned_projects(&suites);
    assert!(unpinned.is_empty(), "{}", unpinned.join("\n"));
    let history =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("history.jsonl")).unwrap();
    let moved = records_of_other_files(&suites, &history);
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

#[test]
fn a_record_of_the_version_with_other_files_fails_the_guard() {
    let suite = parse(&format!(
        r#"{{"name": "s", "version": 2, "samples": 2, "runtimes": [{{"name": "r", "program": "r"}}],
                "workloads": [{{"name": "w", "script": "p/w.js", "project": {{"dir": "p", "blake3": "{PIN}"}}}}]}}"#
    ))
    .unwrap();
    let suites = [("s".to_owned(), PathBuf::new(), suite)];
    let line = |version: u32, pins: &[(&str, &str)]| {
        let mut record = crate::test_support::run_record(vec![crate::test_support::row(
            "r",
            "w",
            crate::test_support::metric(vec![1, 2]),
        )]);
        record.suite = crate::record::SuiteId {
            name: "s".to_owned(),
            version,
        };
        record.projects = pins
            .iter()
            .map(|(dir, pin)| ((*dir).to_owned(), (*pin).to_owned()))
            .collect();
        record.to_line()
    };
    let other = PIN.replace('0', "f");
    // the pinned files, an older version's other files, and a record naming none
    let fine = [
        line(2, &[("p", PIN)]),
        line(1, &[("p", &other)]),
        line(2, &[]),
    ]
    .concat();
    assert!(records_of_other_files(&suites, &fine).is_empty());
    // the files changed under version 2, or another project was read
    for pins in [&[("p", other.as_str())][..], &[("p", PIN), ("q", PIN)][..]] {
        let moved = records_of_other_files(&suites, &[fine.clone(), line(2, pins)].concat());
        assert_eq!(moved.len(), 1, "{moved:?}");
        assert!(
            moved[0].starts_with("the history's line 4 is a record of the suite `s` v2"),
            "{}",
            moved[0]
        );
    }
}

#[test]
fn the_eval_suite_is_valid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("suites/eval");
    let suite = Suite::load(&dir.join("suite.json")).unwrap();
    // `fgro` alone, with no incumbent: the perf rule's A/B against a base judges it
    let runtimes: Vec<&str> = suite.runtimes.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(runtimes, ["fgro"]);
    assert_eq!(suite.runtimes[0].stdout, Some(Stdout::Envelope));
    assert!(suite.gate.is_none() && suite.parity.is_empty());
    let project = suite.workloads[0].project.as_ref().unwrap();
    // the fixture's files are committed, its node_modules generated
    assert!(
        dir.join(suite.workloads[0].script.as_ref().unwrap())
            .is_file()
    );
    assert!(dir.join(&project.dir).join("package.json").is_file());
    assert!(!dir.join(&project.dir).join("node_modules").exists());
}

#[test]
fn the_prices_suite_is_valid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("suites/prices");
    let suite = Suite::load(&dir.join("suite.json")).unwrap();
    let prices = suite.prices.as_ref().unwrap();
    let default = suite
        .runtimes
        .iter()
        .find(|runtime| runtime.name == prices.default)
        .unwrap();
    assert!(!default.env.contains_key("GRO_PRICES_OFF"));
    // each variant turns off something of its own, by a switch or a flag
    let mut seen = HashSet::new();
    for runtime in &suite.runtimes {
        let switch = format!("{:?} {:?}", runtime.env.get("GRO_PRICES_OFF"), runtime.args);
        assert!(seen.insert(switch), "{}", runtime.name);
        assert_eq!(runtime.program, default.program, "{}", runtime.name);
        assert_eq!(runtime.stdin, default.stdin, "{}", runtime.name);
    }
    // every variant's value must be the default's
    assert_eq!(suite.parity.len(), suite.runtimes.len());
    assert!(suite.budgets.is_empty());
}

/// The verb's suites run the same commands on the same copy: the verb
/// suite `fgro` beside the Node gro, judged against it, and its prices
/// suite `fgro` with each step of its box turned off, on every one but the
/// listing and `-v`, which gro answers natively, in no box.
#[test]
fn the_verb_suites_are_valid() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("suites");
    let verb = Suite::load(&root.join("verb/suite.json")).unwrap();
    let priced = Suite::load(&root.join("verb_prices/suite.json")).unwrap();
    let runtimes: Vec<&str> = verb.runtimes.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(runtimes, ["node", "fgro"]);
    let gate = verb.gate.as_ref().unwrap();
    assert_eq!(
        (gate.against.as_str(), &gate.runtimes),
        ("node", &vec!["fgro".to_owned()])
    );
    // the box priced on the collection's boxed rows, not the genfiles'
    let boxed: Vec<_> = verb
        .workloads
        .iter()
        .filter(|workload| {
            workload.collection.is_some()
                && !matches!(workload.name.as_str(), "listing" | "version")
        })
        .collect();
    assert_eq!(priced.workloads.iter().collect::<Vec<_>>(), boxed);
    assert!(gate.workloads.iter().any(|name| name == "cli_version"));
    assert_eq!(verb.corpora, priced.corpora);
    let mut genfiles = Vec::new();
    for workload in &verb.workloads {
        // a command run from the copy's root, a real install's layout
        // in its node_modules: every package copied, none linked
        assert!(workload.script.is_none() && workload.args.is_some());
        if let Some(project) = &workload.project {
            assert_eq!(project.dir, Path::new("genfiles"));
            assert!(project.links.is_empty());
            assert!(project.packages.contains_key("@fuzdev/fuz_util"));
            assert!(project.packages.contains_key("svelte"));
            // a clean workspace of the copy's own, for `--workspace`
            assert!(workload.git);
            genfiles.push(workload.args.clone().unwrap());
            continue;
        }
        assert_eq!(workload.collection.as_deref(), Some("fuz_util"));
        let node_modules = workload.node_modules.as_ref().unwrap();
        assert!(node_modules.packages.contains_key("@fuzdev/fuz_util"));
    }
    // the genfile rows: the `workspace` row's flags, then the same with gen on
    let workspace = verb
        .workloads
        .iter()
        .find(|workload| workload.name == "workspace")
        .and_then(|workload| workload.args.clone())
        .unwrap();
    let gen_on: Vec<String> = workspace
        .iter()
        .filter(|arg| *arg != "--no-gen")
        .cloned()
        .collect();
    assert_eq!(genfiles, [workspace, gen_on]);
    let prices = priced.prices.as_ref().unwrap();
    let fgro = verb.runtimes.iter().find(|r| r.name == "fgro").unwrap();
    for runtime in &priced.runtimes {
        assert_eq!(runtime.program, fgro.program, "{}", runtime.name);
        assert_eq!(
            runtime.env.contains_key("GRO_PRICES_OFF"),
            runtime.name != prices.default,
            "{}",
            runtime.name
        );
    }
}

#[test]
fn a_workload_names_a_script_or_args_and_a_copy_for_args() {
    let suite = |workload: &str, extra: &str| {
        format!(
            r#"{{"name": "s", "version": 1, "samples": 2,
                    "runtimes": [{{"name": "r", "program": "r"}}],
                    "corpora": {{"path": "p", "collections": {{"c": "t"}}}},
                    "workloads": [{workload}{extra}]}}"#
        )
    };
    let invalid = |json: &str, says: &str| match parse(json) {
        Err(BenchError::SuiteInvalid(message)) => {
            assert!(message.contains(says), "{message}");
        }
        other => panic!("{json}: {other:?}"),
    };
    let nm = r#""node_modules": {"stub_packages": 2, "packages": {"@s/a": "a"}}"#;
    let args = format!(r#"{{"name": "w", "args": ["-v"], "collection": "c", {nm}}}"#);
    let found = parse(&suite(&args, "")).unwrap();
    assert_eq!(
        found.workloads[0].tail(),
        Some(Tail::Args(&["-v".to_owned()]))
    );
    // an absent `args` and `node_modules`, and a false `git`, serialize as
    // no key
    let script = r#"{"name": "w", "script": "w.js", "collection": "c"}"#;
    let value = serde_json::to_value(parse(&suite(script, "")).unwrap()).unwrap();
    for key in ["args", "node_modules", "git"] {
        assert!(value["workloads"][0].get(key).is_none(), "{value}");
    }
    invalid(
        &suite(
            r#"{"name": "w", "script": "w.js", "args": [], "collection": "c"}"#,
            "",
        ),
        "names both a script and args",
    );
    invalid(
        &suite(r#"{"name": "w", "collection": "c"}"#, ""),
        "names neither a script nor args",
    );
    invalid(
        r#"{"name": "s", "version": 1, "samples": 2, "runtimes": [{"name": "r", "program": "r"}],
                "workloads": [{"name": "w", "args": []}]}"#,
        "names no collection or project to copy",
    );
    invalid(
        r#"{"name": "s", "version": 1, "samples": 2, "runtimes": [{"name": "r", "program": "r"}],
                "workloads": [{"name": "w", "script": "w.js", "node_modules": {}}]}"#,
        "only into a collection's copy",
    );
    // workloads sharing a collection's copy share its node_modules
    invalid(
        &suite(&args, r#", {"name": "x", "args": [], "collection": "c"}"#),
        "another `node_modules`",
    );
    let twice = format!(r#", {{"name": "x", "args": [], "collection": "c", {nm}}}"#);
    assert!(parse(&suite(&args, &twice)).is_ok());
    // and agree on making it a git repository, which only a copy is made
    let git = format!(r#", {{"name": "x", "args": [], "collection": "c", "git": true, {nm}}}"#);
    invalid(&suite(&args, &git), "a git repository where another");
    let both = format!(r#"{{"name": "w", "args": [], "collection": "c", "git": true, {nm}}}"#);
    assert!(parse(&suite(&both, &git)).unwrap().workloads[0].git);
    invalid(
        r#"{"name": "s", "version": 1, "samples": 2, "runtimes": [{"name": "r", "program": "r"}],
                "workloads": [{"name": "w", "script": "w.js", "git": true}]}"#,
        "only of a collection's or a project's copy",
    );
    invalid(
        &suite(
            r#"{"name": "w", "args": [], "collection": "c", "node_modules": {"packages": {"../a": "a"}}}"#,
            "",
        ),
        "isn't a package name",
    );
    invalid(
        &suite(
            r#"{"name": "w", "args": [], "collection": "c", "node_modules": {"stub_packages": 2, "packages": {"stub_0001": "a"}}}"#,
            "",
        ),
        "stub packages",
    );
}

#[test]
fn the_memory_suite_is_valid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("suites/memory");
    let suite = Suite::load(&dir.join("suite.json")).unwrap();
    let project = suite.workloads[0].project.as_ref().unwrap();
    let Some(Generate::DataModule { bytes }) = project.generate.get(Path::new("data.js")) else {
        panic!("{project:?}");
    };
    // under the loader's cap on a module's source, 16 MiB, so it loads
    assert!(*bytes < 16 << 20, "{bytes}");
    assert!(!dir.join(&project.dir).join("data.js").exists());
}

#[test]
fn the_baseline_suite_budgets_fgro() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("suites/baseline");
    let suite = Suite::load(&dir.join("suite.json")).unwrap();
    let budget = &suite.budgets["fgro"];
    assert!(budget.bytes.is_some() && budget.gzip_bytes.is_some());
    assert!(budget.snapshot_bytes.is_some());
}

#[test]
fn budgets_prices_and_generated_files_name_what_they_may() {
    let runtime = r#"{"name": "r", "program": "r"}"#;
    let workload = r#"{"name": "w", "script": "p/w.js", "project": {"dir": "p", "blake3": "PIN", "generate": GEN}}"#;
    let suite = |extra: &str, generate: &str| {
        parse(&format!(
            r#"{{"name": "s", "version": 1, "samples": 2, "runtimes": [{runtime}],
                    "workloads": [{}]{extra}}}"#,
            workload.replace("GEN", generate).replace("PIN", PIN)
        ))
    };
    let ok = r#"{"gen/d.js": {"data_module": {"bytes": 1000}}}"#;
    assert!(suite("", ok).is_ok());
    for (extra, generate) in [
        (r#", "budgets": {"x": {"bytes": 1}}"#, ok),
        (r#", "prices": {"default": "x"}"#, ok),
        // a prices suite needs a variant
        (r#", "prices": {"default": "r"}"#, ok),
        (
            "",
            r#"{"node_modules/d.js": {"data_module": {"bytes": 1000}}}"#,
        ),
        ("", r#"{"../d.js": {"data_module": {"bytes": 1000}}}"#),
        ("", r#"{"d.js": {"data_module": {"bytes": 10}}}"#),
    ] {
        assert!(
            matches!(suite(extra, generate), Err(BenchError::SuiteInvalid(_))),
            "{extra} {generate}"
        );
    }
}

#[test]
fn rejects_bad_suites() {
    let runtime = r#"{"name": "r", "program": "r"}"#;
    let workload = r#"{"name": "w", "script": "w.js"}"#;
    let suite = |samples: &str, runtimes: &str, workloads: &str| {
        format!(
            r#"{{"name": "s", "version": 1, "samples": {samples}, "runtimes": [{runtimes}], "workloads": [{workloads}]}}"#
        )
    };
    assert!(parse(&suite("2", runtime, workload)).is_ok());
    // zero samples
    assert!(matches!(
        parse(&suite("0", runtime, workload)),
        Err(BenchError::SuiteParse { .. })
    ));
    // an odd count, which the schedule can't balance
    assert!(matches!(
        parse(&suite("3", runtime, workload)),
        Err(BenchError::SuiteInvalid(message)) if message.contains("even")
    ));
    // nothing to run
    assert!(matches!(
        parse(&suite("2", "", workload)),
        Err(BenchError::SuiteInvalid(_))
    ));
    // a duplicate name
    assert!(matches!(
        parse(&suite("2", &format!("{runtime}, {runtime}"), workload)),
        Err(BenchError::SuiteInvalid(_))
    ));
    // an unknown field
    assert!(matches!(
        parse(&suite(
            "2",
            r#"{"name": "r", "program": "r", "flags": []}"#,
            workload
        )),
        Err(BenchError::SuiteParse { .. })
    ));
}

#[test]
fn config_hash_ignores_formatting_but_not_content() {
    let a = parse(r#"{"name":"s","version":1,"samples":4,"runtimes":[{"name":"r","program":"r"}],"workloads":[{"name":"w","script":"w.js"}]}"#).unwrap();
    let b = parse(
        r#"{
                "workloads": [{"script": "w.js", "name": "w"}],
                "runtimes": [{"name": "r", "program": "r", "version_args": ["--version"]}],
                "name": "s", "version": 1, "samples": 4
            }"#,
    )
    .unwrap();
    assert_eq!(a.config_hash(), b.config_hash());
    let mut c = a.clone();
    c.samples = NonZeroU32::new(6).unwrap();
    assert_ne!(a.config_hash(), c.config_hash());
    // a deadline measures nothing
    let mut d = a.clone();
    d.timeout_ms = NonZeroU64::new(5);
    assert_eq!(a.config_hash(), d.config_hash());
    assert_eq!(d.timeout(), Duration::from_millis(5));
    assert_eq!(a.timeout(), Duration::from_millis(DEFAULT_TIMEOUT_MS));
}
