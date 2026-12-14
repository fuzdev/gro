use super::*;
use crate::record::{CheckoutState, GitState, NoiseRecord, SuiteId};
use crate::test_support::{self, metric, run_record};

fn record(sha: &str, quiet: MachineQuiet, wall: u64, instructions: Option<u64>) -> RunRecord {
    let row = RowRecord {
        instructions: instructions.map(|count| metric(vec![count, count])),
        cycles: instructions.map(|count| metric(vec![count * 2, count * 2])),
        kernel_instructions: instructions.map(|count| metric(vec![count * 3, count * 3])),
        // a peak a tenth of the wall time's nanoseconds, in KiB
        peak_rss_kib: Some(metric(vec![wall / 100, wall / 100 + 1000])),
        ..test_support::row("fgro", "empty", metric(vec![wall, wall]))
    };
    let base = run_record(vec![row]);
    RunRecord {
        mode: if instructions.is_some() {
            Mode::Counters
        } else {
            Mode::Wall
        },
        suite: SuiteId {
            name: "baseline".to_owned(),
            version: 5,
        },
        config_hash: "c".to_owned(),
        started_unix_s: 1_761_955_200,
        git: GitState {
            sha: sha.repeat(40),
            dirty: false,
        },
        machine_quiet: quiet,
        noise: NoiseRecord {
            median_deviation: 0.01,
            ..base.noise
        },
        rss_floor_kib: Some(10_000),
        ..base
    }
}

#[test]
fn compares_the_latest_against_the_previous_and_the_last_attested() {
    let lines = [
        record("a", MachineQuiet::Attested, 10_000_000, None),
        record("b", MachineQuiet::Unchecked, 10_050_000, None),
        record("c", MachineQuiet::Unchecked, 12_000_000, None),
    ]
    .map(|record| record.to_line())
    .concat();
    let report = report(&lines);
    assert!(report.contains("baseline v5, wall: 3 records"), "{report}");
    assert!(
        report.contains("latest:   2025-11-01 00:00 cccccccc unchecked"),
        "{report}"
    );
    assert!(
        report.contains("attested: 2025-11-01 00:00 aaaaaaaa attested"),
        "{report}"
    );
    // 12 against 10.05 is past the 1% floor, flagged; so is 12 against 10
    assert!(report.contains("1.194x!"), "{report}");
    assert!(report.contains("1.200x!"), "{report}");
    // the peaks, none near the floor
    assert!(report.contains("peak MB"), "{report}");
    assert!(report.contains("123.4 "), "{report}");
    // a peak at the floor is marked
    let mut near = record("d", MachineQuiet::Unchecked, 1_000_000, None);
    if let Some(peak) = &mut near.rows[0].peak_rss_kib {
        *peak = metric(vec![10_500, 30_000]);
    }
    let near = super::report(&near.to_line());
    assert!(near.contains("20.7*"), "{near}");
    // an attested previous isn't the attested column too
    let lines = [
        record("a", MachineQuiet::Attested, 10_000_000, None),
        record("b", MachineQuiet::Attested, 10_000_000, None),
    ]
    .map(|record| record.to_line())
    .concat();
    let report = super::report(&lines);
    assert!(
        report.contains("previous: 2025-11-01 00:00 aaaaaaaa"),
        "{report}"
    );
    assert!(report.contains("attested: none"), "{report}");
}

#[test]
fn a_moved_checkout_is_noted_by_its_path() {
    let state = |sha: &str, changes: Option<&str>| CheckoutState {
        sha: sha.repeat(40),
        dirty: changes.is_some(),
        changes_blake3: changes.map(str::to_owned),
    };
    let with = |checkouts: &[(&str, CheckoutState)]| {
        let mut record = record("a", MachineQuiet::Unchecked, 10_000_000, None);
        record.checkouts = checkouts
            .iter()
            .map(|(path, state)| ((*path).to_owned(), state.clone()))
            .collect();
        record
    };
    let zap = "../../../../../zap/crates/zap_core/src/config/driver.js";
    let forge = "../../../../../fuz_forge/zap.config.ts";
    let lines = |records: &[RunRecord]| records.iter().map(RunRecord::to_line).collect::<String>();
    // the same states: no note
    let same = report(&lines(&[
        with(&[(zap, state("a", None)), (forge, state("b", None))]),
        with(&[(zap, state("a", None)), (forge, state("b", None))]),
    ]));
    assert!(!same.contains("another state"), "{same}");
    // zap edited, uncommitted, with the config hash unchanged
    let edited = report(&lines(&[
        with(&[(zap, state("a", None)), (forge, state("b", None))]),
        with(&[(zap, state("a", Some("d1"))), (forge, state("b", None))]),
    ]));
    assert!(
        edited.contains(&format!(
            "(the previous record read another state of `{zap}`, so its rows may differ)"
        )),
        "{edited}"
    );
    assert!(!edited.contains("another config"), "{edited}");
    // a commit in both, and a checkout only one record read, which isn't named
    let moved = report(&lines(&[
        with(&[(zap, state("a", None)), (forge, state("b", None))]),
        with(&[
            (zap, state("c", None)),
            (forge, state("e", None)),
            ("../other.js", state("f", None)),
        ]),
    ]));
    assert!(
        moved.contains(&format!("another state of `{forge}`, `{zap}`,")),
        "{moved}"
    );
    assert!(!moved.contains("other.js"), "{moved}");
    // a record with no checkouts, as one from before they were recorded
    let none = report(&lines(&[
        with(&[]),
        with(&[(zap, state("a", None)), (forge, state("b", None))]),
    ]));
    assert!(!none.contains("another state"), "{none}");
}

#[test]
fn a_moved_project_is_noted_by_its_directory() {
    let with = |config: &str, projects: &[(&str, &str)]| {
        let mut record = record("a", MachineQuiet::Unchecked, 10_000_000, None);
        record.config_hash = config.to_owned();
        record.projects = projects
            .iter()
            .map(|(dir, pin)| ((*dir).to_owned(), (*pin).to_owned()))
            .collect();
        record
    };
    let lines = |records: &[RunRecord]| records.iter().map(RunRecord::to_line).collect::<String>();
    // the same files: no note
    let same = report(&lines(&[
        with("c", &[("fixture", "1"), ("tiny", "2")]),
        with("c", &[("fixture", "1"), ("tiny", "2")]),
    ]));
    assert!(!same.contains("other files"), "{same}");
    // the fixture's files moved, and with them the config
    let moved = report(&lines(&[
        with("c", &[("fixture", "1"), ("tiny", "2")]),
        with("d", &[("fixture", "3"), ("tiny", "2"), ("new", "4")]),
    ]));
    assert!(
        moved.contains(
            "(the previous record read other files of the project `fixture`, so its rows may differ)"
        ),
        "{moved}"
    );
    assert!(moved.contains("another config"), "{moved}");
    assert!(
        !moved.contains("`tiny`") && !moved.contains("`new`"),
        "{moved}"
    );
    // a record from before projects were recorded
    let none = report(&lines(&[with("b", &[]), with("d", &[("fixture", "3")])]));
    assert!(!none.contains("other files"), "{none}");
    assert!(none.contains("another config"), "{none}");
}

#[test]
fn a_moved_package_is_noted_with_both_versions() {
    let with = |packages: &[&str]| {
        let mut record = record("a", MachineQuiet::Unchecked, 10_000_000, None);
        record.packages = packages.iter().map(|&package| package.to_owned()).collect();
        record
    };
    let lines = |records: &[RunRecord]| records.iter().map(RunRecord::to_line).collect::<String>();
    // the same versions: no note
    let same = report(&lines(&[
        with(&["svelte@5.1.0", "@sveltejs/kit@2.0.0", "clsx"]),
        with(&["svelte@5.1.0", "@sveltejs/kit@2.0.0", "clsx"]),
    ]));
    assert!(!same.contains("other versions"), "{same}");
    // a reinstall moved svelte, a scoped package, and two named with no
    // version, one of them scoped, with the config hash unchanged; a package
    // only one record copied isn't named
    let moved = report(&lines(&[
        with(&[
            "svelte@5.1.0",
            "@sveltejs/kit@2.0.0",
            "clsx",
            "@fuzdev/x",
            "devalue@5.0.0",
        ]),
        with(&[
            "svelte@5.2.0",
            "@sveltejs/kit@2.1.0",
            "clsx@2.1.1",
            "@fuzdev/x@1.0.0",
            "devalue@5.0.0",
            "new@1.0.0",
        ]),
    ]));
    assert!(
        moved.contains(
            "(the previous record copied other versions of `@fuzdev/x` no version → 1.0.0, \
             `@sveltejs/kit` 2.0.0 → 2.1.0, `clsx` no version → 2.1.1, `svelte` 5.1.0 → 5.2.0, so its rows may differ)"
        ),
        "{moved}"
    );
    assert!(!moved.contains("another config"), "{moved}");
    assert!(
        !moved.contains("`devalue`") && !moved.contains("`new`"),
        "{moved}"
    );
    // a record from before packages were recorded
    let none = report(&lines(&[with(&[]), with(&["svelte@5.2.0"])]));
    assert!(!none.contains("other versions"), "{none}");
}

#[test]
fn flags_an_instruction_move_past_two_percent() {
    let lines = [
        record("a", MachineQuiet::Unchecked, 10_000_000, Some(1_000_000)),
        record("b", MachineQuiet::Unchecked, 10_000_000, Some(1_010_000)),
    ]
    .map(|record| record.to_line())
    .concat();
    let report = report(&lines);
    assert!(report.contains("baseline v5, counters"), "{report}");
    assert!(report.contains("1.010x "), "{report}");
    let lines = [
        record("a", MachineQuiet::Unchecked, 10_000_000, Some(1_000_000)),
        record("b", MachineQuiet::Unchecked, 10_000_000, Some(1_030_000)),
    ]
    .map(|record| record.to_line())
    .concat();
    assert!(super::report(&lines).contains("1.030x!"));
}

#[test]
fn a_rise_and_a_drop_of_one_size_are_flagged_alike() {
    // within 2% either way
    assert_eq!(format_move(1.0, 1.0198, INSTRUCTIONS_FLAG), "0.981x ");
    assert_eq!(format_move(1.0198, 1.0, INSTRUCTIONS_FLAG), "1.020x ");
    // past it either way: the drop's `|ratio - 1|` is under 2% (1.9992%)
    assert_eq!(format_move(1.0, 1.0204, INSTRUCTIONS_FLAG), "0.980x!");
    assert_eq!(format_move(1.0204, 1.0, INSTRUCTIONS_FLAG), "1.020x!");
}

#[test]
fn a_wall_move_within_the_rows_mads_is_not_flagged() {
    let mut previous = record("a", MachineQuiet::Unchecked, 10_000_000, None);
    let mut latest = record("b", MachineQuiet::Unchecked, 10_300_000, None);
    // the A/A draws landed close, but each row spreads 2% sample to sample
    for (record, wall) in [(&mut previous, 10_000_000), (&mut latest, 10_300_000)] {
        record.noise.median_deviation = 0.001;
        record.rows[0].wall_ns = metric(vec![wall - 200_000, wall, wall + 200_000]);
    }
    let lines = [&previous, &latest].map(RunRecord::to_line).concat();
    let report = report(&lines);
    assert!(report.contains("1.030x "), "{report}");
    // a move past the MADs is flagged
    latest.rows[0].wall_ns = metric(vec![10_400_000, 10_600_000, 10_800_000]);
    let lines = [&previous, &latest].map(RunRecord::to_line).concat();
    assert!(super::report(&lines).contains("1.060x!"));
}

/// An A/A row with a zero median, whose deviation is `f64::MAX`, is no
/// noise row: it neither disables flagging nor prints as a percent.
#[test]
fn an_unusable_noise_row_is_left_out() {
    let mut previous = record("a", MachineQuiet::Unchecked, 10_000_000, None);
    let mut latest = record("b", MachineQuiet::Unchecked, 10_600_000, None);
    for record in [&mut previous, &mut latest] {
        record.noise.median_deviation = f64::MAX;
    }
    let lines = [&previous, &latest].map(RunRecord::to_line).concat();
    let report = report(&lines);
    assert!(report.contains("1.060x!"), "{report}");
    assert!(
        describe(&latest).ends_with(", noise -"),
        "{}",
        describe(&latest)
    );
    latest.noise.median_deviation = 0.001;
    assert!(
        describe(&latest).ends_with(", noise 0.10%"),
        "{}",
        describe(&latest)
    );
}

#[test]
fn modes_compare_apart_and_unreadable_lines_are_named() {
    let mut lines = [
        record("a", MachineQuiet::Unchecked, 10_000_000, None),
        record("b", MachineQuiet::Unchecked, 10_000_000, Some(1)),
    ]
    .map(|record| record.to_line())
    .concat();
    lines.push_str("not json\n");
    lines.push_str("{\"record_version\": 99}\n");
    lines.push_str("{\"record_version\": 2, \"suite\": 1}\n");
    let report = report(&lines);
    assert!(report.contains("baseline v5, wall: 1 record\n"), "{report}");
    assert!(
        report.contains("baseline v5, counters: 1 record\n"),
        "{report}"
    );
    assert!(report.contains("line 3: not JSON"), "{report}");
    assert!(
        report.contains("line 4: record version 99, newer"),
        "{report}"
    );
    assert!(
        report.contains("line 5: record version 2 doesn't read as a record"),
        "{report}"
    );
}

#[test]
fn the_history_reads() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("history.jsonl");
    let report = report(&std::fs::read_to_string(path).unwrap());
    assert!(!report.contains("skipped"), "{report}");
}

#[test]
fn dates_are_utc() {
    assert_eq!(format_date(0), "1970-01-01 00:00");
    assert_eq!(format_date(951_782_400), "2000-02-29 00:00");
    assert_eq!(format_date(1_761_955_200 + 3_660), "2025-11-01 01:01");
}
