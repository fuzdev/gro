use super::*;
use crate::test_support::metric;

fn record() -> RunRecord {
    RunRecord {
        packages: BTreeSet::from(["@fuzdev/fuz_util@0.83.0".to_owned()]),
        record_version: RECORD_VERSION,
        mode: Mode::Counters,
        counters: Some(CounterTool {
            version: "perf version 6.12.0".to_owned(),
            events: vec!["instructions:u".to_owned(), "cycles:u".to_owned()],
        }),
        suite: SuiteId {
            name: "smoke".to_owned(),
            version: 1,
        },
        config_hash: "c0ffee".to_owned(),
        started_unix_s: 1_760_000_000,
        git: GitState {
            sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            dirty: true,
        },
        machine: Machine {
            cpu_model: Some("Example CPU @ 3.00GHz".to_owned()),
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
        },
        machine_quiet: MachineQuiet::Attested,
        collections: BTreeMap::from([(
            "fuz_util".to_owned(),
            "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_owned(),
        )]),
        projects: BTreeMap::from([("fixture".to_owned(), "45".repeat(32))]),
        runtimes: vec![
            RuntimeInfo {
                name: "node".to_owned(),
                version: "v24.14.1".to_owned(),
                v8: Some("13.6.233.17-node.44".to_owned()),
                blake3: "ab".repeat(32),
                bytes: 122_502_392,
                gzip_bytes: 43_625_117,
            },
            RuntimeInfo {
                name: "bun".to_owned(),
                version: "1.4.3".to_owned(),
                v8: None,
                blake3: "cd".repeat(32),
                bytes: 88_979_072,
                gzip_bytes: 30_000_001,
            },
        ],
        artifacts: BTreeMap::from([
            ("empty.js".to_owned(), "ef".repeat(32)),
            ("shims/deno.js".to_owned(), "01".repeat(32)),
        ]),
        checkouts: BTreeMap::from([(
            "../zap".to_owned(),
            CheckoutState {
                sha: "89abcdef0123456789abcdef0123456789abcdef".to_owned(),
                dirty: true,
                changes_blake3: Some("23".repeat(32)),
            },
        )]),
        rows: vec![RowRecord {
            runtime: "node".to_owned(),
            workload: "empty".to_owned(),
            warmup: 1,
            // includes values a lossy float parse would round wrong
            wall_ns: metric(vec![
                41_234_567,
                40_987_654,
                43_000_001,
                39_999_999,
                120_000_000,
            ]),
            instructions: Some(metric(vec![9_000_001, 9_000_003, 9_000_002])),
            cycles: Some(metric(vec![7_000_001, 7_000_003, 7_000_002])),
            kernel_instructions: Some(metric(vec![3_000_001, 3_000_003])),
            phases: vec![PhaseMetric {
                name: "start".to_owned(),
                ns: metric(vec![300_001, 300_002, 300_003]),
            }],
            peak_rss_kib: Some(metric(vec![40_001, 40_003, 40_002])),
        }],
        noise: NoiseRecord {
            runtime: "node".to_owned(),
            workload: "empty".to_owned(),
            wall_ns: metric(vec![41_000_003, 40_100_007, 42_222_229]),
            median_deviation: 0.012_345_678_901_234_5,
            instructions: Some(metric(vec![9_000_002, 9_000_004])),
            instructions_median_deviation: Some(0.000_000_3),
        },
        rss_floor_kib: Some(9_001),
        snapshot_bytes: Some(7_000_001),
    }
}

#[test]
fn round_trips_through_a_line() {
    let record = record();
    let line = record.to_line();
    assert!(line.ends_with('\n'));
    assert_eq!(line.matches('\n').count(), 1, "one line per run");
    let parsed: RunRecord = serde_json::from_str(&line).unwrap();
    assert_eq!(parsed, record);
}

#[test]
fn a_record_of_zero_samples_round_trips() {
    // a counter that read 0, against a copy that read 0 and one that didn't
    let mut record = record();
    record.rows[0].kernel_instructions = Some(metric(vec![0, 0, 0]));
    record.noise.instructions_median_deviation = Some(crate::stats::ratio_deviation(0.0, 0.0));
    record.noise.median_deviation = crate::stats::ratio_deviation(0.0, 5.0);
    let parsed: RunRecord = serde_json::from_str(&record.to_line()).unwrap();
    assert_eq!(parsed, record);
}

#[test]
fn a_mode_displays_and_orders_by_its_name() {
    let modes = [Mode::Counters, Mode::Phases, Mode::Wall];
    let names = modes.map(|mode| mode.to_string());
    assert_eq!(names, ["counters", "phases", "wall"]);
    let mut sorted = [Mode::Wall, Mode::Counters, Mode::Phases];
    sorted.sort();
    assert_eq!(sorted, modes);
    for (mode, name) in modes.iter().zip(&names) {
        assert_eq!(serde_json::to_value(mode).unwrap(), name.as_str());
    }
}

#[test]
fn line_shape() {
    let value: serde_json::Value = serde_json::from_str(&record().to_line()).unwrap();
    assert_eq!(value["machine_quiet"], "attested");
    assert_eq!(value["runtimes"][1]["v8"], serde_json::Value::Null);
    assert_eq!(value["rows"][0]["wall_ns"]["stats"]["n"], 5);
    assert_eq!(value["rows"][0]["wall_ns"]["samples"][4], 120_000_000);
    assert_eq!(value["artifacts"]["shims/deno.js"], "01".repeat(32));
    assert_eq!(value["runtimes"][0]["gzip_bytes"], 43_625_117);
}

/// The record's top-level keys, pinned with [`RECORD_VERSION`]: a change
/// to this list is a change to the line shape, so it bumps the version in
/// the same edit (the history is append-only, and older lines keep theirs).
#[test]
fn the_line_shape_is_pinned_with_its_version() {
    let value: serde_json::Value = serde_json::from_str(&record().to_line()).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        (RECORD_VERSION, keys),
        (
            10,
            vec![
                "artifacts",
                "checkouts",
                "collections",
                "config_hash",
                "counters",
                "git",
                "machine",
                "machine_quiet",
                "mode",
                "noise",
                "packages",
                "projects",
                "record_version",
                "rows",
                "rss_floor_kib",
                "runtimes",
                "snapshot_bytes",
                "started_unix_s",
                "suite",
            ]
        )
    );
    assert_eq!(value["record_version"], RECORD_VERSION);
}

#[test]
fn a_wall_run_leaves_out_the_counter_and_phase_keys() {
    let mut record = record();
    record.mode = Mode::Wall;
    record.counters = None;
    for row in &mut record.rows {
        row.instructions = None;
        row.cycles = None;
        row.kernel_instructions = None;
        row.phases.clear();
    }
    record.noise.instructions = None;
    record.noise.instructions_median_deviation = None;
    let line = record.to_line();
    for key in ["counters", "instructions", "cycles", "phases"] {
        assert!(!line.contains(key), "{key}: {line}");
    }
    assert!(line.contains(r#""mode":"wall""#), "{line}");
    assert_eq!(serde_json::from_str::<RunRecord>(&line).unwrap(), record);
}

/// A line from before version 6 reads as a wall run with the new
/// fields empty.
#[test]
fn an_older_line_reads_as_a_wall_run() {
    let mut value: serde_json::Value = serde_json::from_str(&record().to_line()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.insert("record_version".to_owned(), 5.into());
    object.remove("mode");
    object.remove("counters");
    let row = value["rows"][0].as_object_mut().unwrap();
    for key in ["instructions", "cycles", "phases"] {
        row.remove(key);
    }
    let parsed: RunRecord = serde_json::from_value(value).unwrap();
    assert_eq!(parsed.record_version, 5);
    assert_eq!(parsed.mode, Mode::Wall);
    assert_eq!(parsed.counters, None);
    assert_eq!(parsed.rows[0].instructions, None);
    assert!(parsed.rows[0].phases.is_empty());
}

/// A line from before version 8, with the whole-tree `corpora` (a tree
/// id, or null), reads with no `collections`.
#[test]
fn a_line_with_the_whole_tree_pin_reads_without_collections() {
    let mut value: serde_json::Value = serde_json::from_str(&record().to_line()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.insert("record_version".to_owned(), 7.into());
    object.remove("collections");
    for corpora in [
        serde_json::Value::from("1a".repeat(20)),
        serde_json::Value::Null,
    ] {
        let mut value = value.clone();
        value["corpora"] = corpora;
        let parsed: RunRecord = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.record_version, 7);
        assert!(parsed.collections.is_empty());
    }
}

#[test]
fn no_collections_leave_the_line_without_the_key() {
    let mut record = record();
    record.collections.clear();
    let line = record.to_line();
    assert!(!line.contains("collections"), "{line}");
    assert_eq!(serde_json::from_str::<RunRecord>(&line).unwrap(), record);
}

/// A line from before version 9 reads with no `projects`, and a record
/// without projects leaves the key out.
#[test]
fn a_line_without_projects_reads_with_none() {
    let mut value: serde_json::Value = serde_json::from_str(&record().to_line()).unwrap();
    let object = value.as_object_mut().unwrap();
    object.insert("record_version".to_owned(), 8.into());
    object.remove("projects");
    let parsed: RunRecord = serde_json::from_value(value).unwrap();
    assert_eq!(parsed.record_version, 8);
    assert!(parsed.projects.is_empty());
    let mut record = record();
    record.projects.clear();
    let line = record.to_line();
    assert!(!line.contains("projects"), "{line}");
    assert_eq!(serde_json::from_str::<RunRecord>(&line).unwrap(), record);
}

/// A line from before version 10 reads with no `packages`, and a record
/// that copied none leaves the key out.
#[test]
fn a_line_without_packages_reads_with_none() {
    let mut value: serde_json::Value = serde_json::from_str(&record().to_line()).unwrap();
    assert_eq!(value["packages"][0], "@fuzdev/fuz_util@0.83.0");
    let object = value.as_object_mut().unwrap();
    object.insert("record_version".to_owned(), 9.into());
    object.remove("packages");
    let parsed: RunRecord = serde_json::from_value(value).unwrap();
    assert!(parsed.packages.is_empty());
    let mut record = record();
    record.packages.clear();
    let line = record.to_line();
    assert!(!line.contains("packages"), "{line}");
    assert_eq!(serde_json::from_str::<RunRecord>(&line).unwrap(), record);
}

#[test]
fn no_checkouts_leave_the_line_without_the_key() {
    let mut record = record();
    record.checkouts.clear();
    let line = record.to_line();
    assert!(!line.contains("checkouts"), "{line}");
    assert_eq!(serde_json::from_str::<RunRecord>(&line).unwrap(), record);
}

#[test]
fn appends_after_an_unterminated_line() {
    let dir = std::env::temp_dir().join(format!(
        "gro_bench_history_unterminated_{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("history.jsonl");
    // an interrupted write left half a line
    fs::write(&path, "{\"record_version\":").unwrap();
    let record = record();
    record.append_to(&path).unwrap();
    record.append_to(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], "{\"record_version\":");
    for line in &lines[1..] {
        assert_eq!(serde_json::from_str::<RunRecord>(line).unwrap(), record);
    }
}

#[test]
fn appends_lines() {
    let dir = std::env::temp_dir().join(format!("gro_bench_history_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("history.jsonl");
    let record = record();
    record.append_to(&path).unwrap();
    record.append_to(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    for line in lines {
        assert_eq!(serde_json::from_str::<RunRecord>(line).unwrap(), record);
    }
}
