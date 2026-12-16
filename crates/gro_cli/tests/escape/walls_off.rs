//! Each wall of a command's box turned off, the battery rerun: the
//! priced build's switches (`gro_runtime::prices`'s `RunDefault`) take out
//! one step of the box at a time, then all of them together, and the table of
//! which rows each removal opens is pinned in
//! `tests/fixtures/escape/walls_off.txt`, so a change to what holds a row is
//! a diff of it.
//!
//! The battery runs from `gro run`'s `python3`, the vantage of
//! [`a_run_s_programs_reach_only_what_the_docs_state`](crate::kernel), where
//! the host gives the box a network namespace of its own, since a box
//! without one has another network and its switch prices another change.
//! Each outcome is read against the battery's run outside every box on the
//! same host, so a call's answer is the kernel's own only where it's the
//! control's. What the table shows:
//!
//! - a wall whose removal lets no row through is a wall no attack tests,
//!   which fails here
//! - a row opened only with every wall off is held by two walls or more
//! - a row no removal opens is held by what no switch turns off (the
//!   descriptors gro closes, the environment it clears, the marks it puts on
//!   its own process, the kernel's lack of a call) or its row tries nothing
//!
//! Left out: the rows that get through the box, as the docs state, which
//! no wall holds; the marks a harness may hold outside every box too
//! (`Outside::Reports`), whose cells would be the harness's; and the calls of
//! the families a kernel may lack whole, whose cells would be the kernel's.
//! A kernel lacking another call the battery refuses `ENOSYS`, or a host
//! refusing its user ping sockets (`net.ipv4.ping_group_range`), still moves
//! a cell.
//!
//! The Landlock switch takes out the run's box and every program's box
//! together, so the table can't tell them apart; with them goes each
//! program's own temporary directory, so the rows that look for another
//! program's aren't tried. The sweep's rows are one line per family, its
//! cell the most open of its calls'.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[cfg(target_arch = "x86_64")]
use gro_runtime::confine::seccomp::denylist::FAMILIES;

#[cfg(target_arch = "x86_64")]
use crate::kernel::OPTIONAL_FAMILIES;
use crate::kernel::{
    Network, Outside, RUN_WRITE, Row, Targets, Vantage, holding_a_descriptor, outside_control,
    python, rows, run_args, run_tree, tree,
};
use crate::support::PRICES_OFF_ENV;
use crate::{in_tree, outcomes, promises, run};

/// The walls, each by the letter heading its column and the switch that
/// turns it off. `run_sweep`, the priced build's fourth step, removes what
/// gone runs left and walls nothing in.
const WALLS: [(char, &str); 3] = [
    ('N', "run_namespace"),
    ('L', "run_landlock"),
    ('F', "run_filter"),
];

/// What a row prints with a wall off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cell {
    /// The box's answer.
    Held,
    /// Nothing, or the battery's note that the probe couldn't run.
    Untried,
    /// Another refusal than the box's, so another wall holds it.
    Answered,
    /// What it gets outside every box, the control's outcome: through, or
    /// for a call, the kernel's own answer.
    Through,
}

impl Cell {
    const fn symbol(self) -> char {
        match self {
            Self::Held => '.',
            Self::Untried => '-',
            Self::Answered => '~',
            Self::Through => 'o',
        }
    }

    /// The cell of `row` from `vantage`, given what each probe `printed`
    /// there and in the `control` outside every box.
    fn of(
        row: &Row,
        vantage: &Vantage,
        printed: &BTreeMap<String, String>,
        control: &BTreeMap<String, String>,
    ) -> Self {
        let got = printed.get(&row.probe).map_or("", String::as_str);
        if got == vantage.expected(row, Network::Namespace) {
            Self::Held
        } else if got.is_empty() || got.starts_with("broken") {
            Self::Untried
        } else if control
            .get(&row.probe)
            .is_some_and(|outside| got == outside)
        {
            Self::Through
        } else {
            Self::Answered
        }
    }
}

/// The battery's outcomes from `vantage` in a `gro run` with `off` as the
/// switches.
fn battery(vantage: &Vantage, off: &str) -> BTreeMap<String, String> {
    let name = format!("walls_off_{}", off.replace(',', "_"));
    let scratch = run_tree(&name, std::slice::from_ref(vantage));
    let _targets = Targets::make(&scratch);
    let mut command = holding_a_descriptor(&run_args());
    command.env(PRICES_OFF_ENV, off);
    let (code, output) = run(in_tree(command, &scratch));
    assert_eq!(code, Some(0), "{off:?}: {output}");
    outcomes(&output, vantage.prefix)
}

/// The rows' cells with each of [`WALLS`] off, then all of them, each
/// row's or family's.
type Table = Vec<(Option<&'static str>, String, Vec<Cell>)>;

/// Whether `row` is a call of a family a kernel may lack whole: a call of
/// the battery's own, or one of the sweep's.
#[cfg(target_arch = "x86_64")]
fn optional(row: &Row) -> bool {
    FAMILIES
        .iter()
        .filter(|family| OPTIONAL_FAMILIES.contains(&family.name))
        .any(|family| {
            row.group == Some(family.name)
                || family
                    .calls
                    .iter()
                    .any(|call| row.probe == format!("call_{}", call.name))
        })
}

/// No family where there's no sweep.
#[cfg(not(target_arch = "x86_64"))]
const fn optional(_row: &Row) -> bool {
    false
}

/// The table, from the battery's outcomes with each set of switches off and
/// outside every box, but for the rows the module doc leaves out.
fn table(
    rows: &[Row],
    vantage: &Vantage,
    runs: &[BTreeMap<String, String>],
    control: &BTreeMap<String, String>,
) -> Table {
    let mut table: Table = Vec::new();
    for row in rows {
        if vantage.expected(row, Network::Namespace) == "ok"
            || matches!(row.outside, Outside::Reports(_))
            || optional(row)
        {
            continue;
        }
        let cells: Vec<Cell> = runs
            .iter()
            .map(|printed| Cell::of(row, vantage, printed, control))
            .collect();
        if row.outside != Outside::Swept {
            table.push((row.group, row.probe.clone(), cells));
            continue;
        }
        let family = row.group.unwrap();
        let line = (Some("the sweep"), family.to_owned(), cells);
        match table
            .iter_mut()
            .find(|(group, name, _)| *group == line.0 && *name == line.1)
        {
            Some((_, _, cells)) => {
                for (cell, other) in cells.iter_mut().zip(line.2) {
                    *cell = (*cell).max(other);
                }
            }
            None => table.push(line),
        }
    }
    table
}

/// The table as the fixture holds it: each group in the order the rows
/// reach it, headed by the promises that name its row list.
fn render(table: &Table) -> String {
    let mut text = String::from(
        "# Which of the battery's rows each wall of a command's box holds, from `gro run`'s\n\
         # `python3`, the box with a network namespace of its own (`walls_off.rs`).\n#\n",
    );
    for (letter, switch) in WALLS {
        writeln!(text, "# {letter}: {switch} off").unwrap();
    }
    text.push_str(
        "# A: all of them off\n#\n\
         # . the box's answer\n\
         # o what it gets outside every box\n\
         # ~ another refusal, another wall's\n\
         # - not tried\n",
    );
    let mut groups: Vec<Option<&str>> = Vec::new();
    for (group, _, _) in table {
        if !groups.contains(group) {
            groups.push(*group);
        }
    }
    for group in groups {
        let heading = group.map_or_else(
            || "the other rows".to_owned(),
            |list| {
                let ids = promises::holding_list(list);
                if ids.is_empty() {
                    list.to_owned()
                } else {
                    format!("{list} ({})", ids.join(", "))
                }
            },
        );
        writeln!(text, "\n{heading}").unwrap();
        for (_, name, cells) in table.iter().filter(|(of, _, _)| *of == group) {
            let cells: String = cells.iter().map(|cell| cell.symbol()).collect();
            writeln!(text, "{cells} {name}").unwrap();
        }
    }
    text
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/escape/walls_off.txt")
}

/// Each wall off, alone then together, opens what the pinned table says,
/// each wall opening something; update the table only where a change is
/// deliberate, with `UPDATE_FIXTURES=1` and this test's priced snapshot
/// build (`cargo xtask build --verify` runs it).
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn each_wall_off_opens_what_the_table_pins() {
    assert_eq!(
        Network::of_host(),
        Network::Namespace,
        "the table is of a box with a network namespace of its own, which this host refuses"
    );
    let vantage = python("run", &[RUN_WRITE]);
    let rows = rows();
    let scratch = tree("walls_off_control", &[], false);
    let control = {
        let _targets = Targets::make(&scratch);
        let (code, output) = outside_control(&scratch);
        assert_eq!(code, Some(0), "{output}");
        outcomes(&output, "control")
    };
    // every default on, the priced build's box is the box
    let printed = battery(&vantage, "");
    let open: Vec<&str> = rows
        .iter()
        .filter(|row| Cell::of(row, &vantage, &printed, &control) != Cell::Held)
        .map(|row| row.probe.as_str())
        .collect();
    assert!(open.is_empty(), "open with every wall up: {open:?}");
    let all = WALLS.map(|(_, switch)| switch).join(",");
    let runs: Vec<BTreeMap<String, String>> = WALLS
        .iter()
        .map(|(_, switch)| *switch)
        .chain([all.as_str()])
        .map(|off| battery(&vantage, off))
        .collect();
    let table = table(&rows, &vantage, &runs, &control);
    for (column, (_, switch)) in WALLS.iter().enumerate() {
        assert!(
            table
                .iter()
                .any(|(_, _, cells)| cells[column] == Cell::Through),
            "with {switch} off, no row gets through: a wall no attack tests"
        );
    }
    let rendered = render(&table);
    if std::env::var_os("UPDATE_FIXTURES").is_some_and(|value| value == "1") {
        std::fs::write(fixture(), &rendered).unwrap();
    }
    let pinned = std::fs::read_to_string(fixture()).unwrap_or_default();
    assert!(
        rendered == pinned,
        "what the walls hold differs from tests/fixtures/escape/walls_off.txt; update it only if \
         the change is deliberate (see this test's doc):\n{rendered}"
    );
}
