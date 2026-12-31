//! Each wall of a command's box turned off, the battery rerun: the
//! priced build's switches (`gro_runtime::prices`'s `RunDefault`) take out
//! one step of the box at a time, then all of them together, and the table of
//! which rows each removal opens is pinned in
//! `tests/fixtures/escape/walls_off.txt`, so a change to what holds a row is
//! a diff of it.
//!
//! The battery runs from `gro run`'s `python3`, the vantage of
//! [`a_run_s_programs_reach_only_what_the_docs_state`](crate::kernel), where
//! the host gives the box a network namespace and a process list of its own,
//! since a box without one has another and its switch prices another change.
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
//! A write outside what the run writes is held by two walls, Landlock and
//! the run's mounts, and each is held to refusing every one alone
//! ([`each_write_held_twice`]): the mounts' column shows Landlock's answer,
//! another than the mounts', and Landlock's shows the mounts'. A change of a
//! mode, times, or attribute flags is the mounts' alone.
//!
//! Left out: the rows that get through the box, as the docs state, which
//! no wall holds; the marks a harness may hold outside every box too
//! (`Outside::Reports`), whose cells would be the harness's; and the calls of
//! the families a kernel may lack whole, whose cells would be the kernel's.
//!
//! Where a fact of the host decides a line, the table holds the line both
//! ways ([`HostFact`]), and a host checks the way its fact reads, carrying
//! the other as pinned, for a host of that fact to check:
//!
//! - the ping sockets, which a network namespace of the box's own answers
//!   as the host does, or otherwise, by its own `net.ipv4.ping_group_range`,
//!   which a new namespace may start empty; where it refuses what the host
//!   opens, the namespace is another wall for them
//! - the sweep's numbers past the highest the run's table classifies,
//!   which a kernel newer than the table may give a call: there the filter,
//!   which refuses every number past its table, is their only wall, and
//!   elsewhere the kernel answers them `ENOSYS` itself, holding them where
//!   no switch reaches
//! - the sweep's x32 calls, which a kernel refuses where it's built
//!   without them (`CONFIG_X86_X32_ABI`) or with them off by default
//!   (Debian's `CONFIG_X86_X32_DISABLED`, unless booted `syscall.x32=y`),
//!   holding them where no switch reaches, and otherwise takes, leaving
//!   the filter their only wall
//!
//! The sweep's two facts are read off the control: whether the kernel
//! answers any call of the line otherwise than the box. A kernel lacking
//! another call the battery refuses `ENOSYS` still moves a cell.
//!
//! The Landlock switch takes out the run's box and every program's box
//! together, so the table can't tell them apart; with them goes each
//! program's own temporary directory, so the rows that look for another
//! program's aren't tried. The sweep's rows are one line per family, its
//! cell the most open of its calls'.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_arch = "x86_64")]
use gro_runtime::confine::seccomp::denylist::FAMILIES;

use crate::kernel::{
    FLAG_DIRS, Network, Outside, RUN_WRITE, Row, Targets, Vantage, holding_a_descriptor,
    outside_control, python, rows, run_args, run_tree, tree,
};
#[cfg(target_arch = "x86_64")]
use crate::kernel::{OPTIONAL_FAMILIES, PAST_THE_TABLE, X32_NUMBERS};
use crate::support::{ENTER_NAMESPACE, PRICES_OFF_ENV, run_makes_a_process_list};
use crate::{in_tree, outcomes, promises, run};

/// The walls, each by the letter heading its column and the switch that
/// turns it off. The namespaces hold the mounts and the process list, so
/// `run_namespace` takes those out too. `run_sweep`, the priced build's other step, removes what
/// gone runs left and walls nothing in.
const WALLS: [(char, &str); 5] = [
    ('N', "run_namespace"),
    ('P', "run_process_list"),
    ('M', "run_mounts"),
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
        if got == vantage.expected(row, Network::Namespace, &FLAG_DIRS) {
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

/// A line of the table whose cells a fact of the host decides.
struct HostFact {
    /// The line's name.
    line: &'static str,
    /// The fact, as the fixture words it: where it fails, then where it holds.
    ways: [&'static str; 2],
    /// Whether it holds here.
    holds: bool,
}

/// What a user and network namespace of a process's own, entered as the
/// box enters its own ([`ENTER_NAMESPACE`]), answers the battery's ping
/// sockets, IPv4 then IPv6, one a line.
fn namespace_pings() -> String {
    format!(
        "{ENTER_NAMESPACE}
import socket
failed = enter_namespace()
if failed:
    raise SystemExit(failed)
for family, protocol in ((socket.AF_INET, 1), (socket.AF_INET6, 58)):
    try:
        socket.socket(family, socket.SOCK_DGRAM, protocol).close()
        print('ok')
    except OSError as error:
        print(errno.errorcode.get(error.errno, str(error.errno)))
"
    )
}

/// The facts of this host that decide a line, each read against what the
/// battery's `control` got outside every box: whether a namespace of its
/// own answers each ping socket as the control did, and whether the kernel
/// takes a call of the sweep's lines of numbers it may lack.
fn host_facts(rows: &[Row], control: &BTreeMap<String, String>) -> Vec<HostFact> {
    let output = Command::new("python3")
        .args(["-I", "-c", &namespace_pings()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let answers: Vec<&str> = stdout.lines().collect();
    assert!(
        output.status.success() && answers.len() == 2,
        "the ping sockets in a namespace of a process's own: {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let alike = |probe: &str, own: &str| control.get(probe).unwrap() == own;
    let mut facts = vec![
        HostFact {
            line: "net_ping",
            ways: [
                "a network namespace of its own answers an IPv4 ping socket otherwise than the host",
                "a network namespace of its own answers an IPv4 ping socket as the host does",
            ],
            holds: alike("net_ping", answers[0]),
        },
        HostFact {
            line: "net_ping6",
            ways: [
                "a network namespace of its own answers an IPv6 ping socket otherwise than the host",
                "a network namespace of its own answers an IPv6 ping socket as the host does",
            ],
            holds: alike("net_ping6", answers[1]),
        },
    ];
    facts.extend(kernel_takes(rows, control));
    facts
}

/// For each of the sweep's lines of numbers a kernel may lack, whether the
/// kernel takes one of its calls: answers it otherwise than the box, as the
/// `control` got it.
#[cfg(target_arch = "x86_64")]
fn kernel_takes(rows: &[Row], control: &BTreeMap<String, String>) -> Vec<HostFact> {
    [
        (
            PAST_THE_TABLE,
            [
                "each answers ENOSYS outside every box",
                "one answers otherwise outside every box",
            ],
        ),
        (
            X32_NUMBERS,
            ["the kernel refuses x32 calls", "the kernel takes x32 calls"],
        ),
    ]
    .into_iter()
    .map(|(line, ways)| {
        let calls: Vec<&Row> = rows.iter().filter(|row| row.group == Some(line)).collect();
        assert!(!calls.is_empty(), "no call of the sweep's {line}");
        if line == X32_NUMBERS {
            x32_getpid_answered_by_a_kernel(&calls, control);
        }
        HostFact {
            line,
            ways,
            holds: calls.iter().any(|row| {
                *control.get(&row.probe).unwrap() != row.outcome(Network::Namespace, &[])
            }),
        }
    })
    .collect()
}

/// The sweep's x32 `getpid`, as the `control` got it outside every box,
/// is the kernel's answer: `ok`, the pid returned, where it takes x32
/// calls, or what the box answers, `ENOSYS`, where it doesn't. Any other
/// answer is a filter's outside every box, as a container's may be, and
/// the x32 line's way, read off the control, would be wrong. Only `getpid`
/// is held so: a filter answering another x32 call alone otherwise would
/// still read as a kernel that takes them.
#[cfg(target_arch = "x86_64")]
fn x32_getpid_answered_by_a_kernel(calls: &[&Row], control: &BTreeMap<String, String>) {
    // the sweep's x32 number of `getpid`, 39, with the x32 bit
    const X32_GETPID: &str = "sweep_above_0x40000027";
    let getpid = calls.iter().find(|row| row.probe == X32_GETPID);
    assert!(
        getpid.is_some(),
        "no {X32_GETPID} in the sweep's {X32_NUMBERS}"
    );
    let refused = getpid.unwrap().outcome(Network::Namespace, &[]);
    let answer = control.get(X32_GETPID).unwrap();
    assert!(
        answer == "ok" || answer == refused,
        "{X32_GETPID} answers {answer} outside every box, neither `ok`, a kernel that takes \
         x32 calls returning the pid, nor its {refused} where it doesn't: a filter outside every box answered"
    );
}

/// No such lines where there's no sweep.
#[cfg(not(target_arch = "x86_64"))]
fn kernel_takes(_rows: &[Row], _control: &BTreeMap<String, String>) -> Vec<HostFact> {
    Vec::new()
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
        if vantage.expected(row, Network::Namespace, &FLAG_DIRS) == "ok"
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
/// reach it, headed by the promises that name its row list, and a line a
/// fact of the host decides both ways, this host's way from `table` and the
/// other's carried from what's `pinned`.
fn render(table: &Table, facts: &[HostFact], pinned: &str) -> String {
    let mut text = String::from(
        "# Which of the battery's rows each wall of a command's box holds, from `gro run`'s\n\
         # `python3`, the box with a network namespace and a process list of its own\n\
         # (`walls_off.rs`).\n#\n",
    );
    for (letter, switch) in WALLS {
        writeln!(text, "# {letter}: {switch} off").unwrap();
    }
    text.push_str(
        "# A: all of them off\n#\n\
         # . the box's answer\n\
         # o what it gets outside every box\n\
         # ~ another refusal, another wall's\n\
         # - not tried\n\
         # ? not yet seen\n#\n\
         # A line ending in a fact of the host (`, where`) holds where the fact does:\n\
         # a host checks the line of the fact it reads and carries the other.\n",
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
            let Some(fact) = facts.iter().find(|fact| fact.line == name) else {
                writeln!(text, "{cells} {name}").unwrap();
                continue;
            };
            for (way, condition) in [false, true].into_iter().zip(fact.ways) {
                let line = format!("{name}, where {condition}");
                if way == fact.holds {
                    writeln!(text, "{cells} {line}").unwrap();
                } else if let Some(carried) = pinned
                    .lines()
                    .find(|pinned| pinned.split_once(' ').is_some_and(|(_, rest)| rest == line))
                {
                    writeln!(text, "{carried}").unwrap();
                } else {
                    writeln!(text, "{} {line}", "?".repeat(WALLS.len() + 1)).unwrap();
                }
            }
        }
    }
    text
}

/// Asserts that each write the run's mounts refuse is refused by Landlock,
/// with its own answer, where the mounts are off, `without_mounts`, and that
/// each change they refuse, a write or of metadata, is refused where Landlock
/// is, `without_landlock`: each row either would open, named.
fn each_write_held_twice(
    rows: &[Row],
    vantage: &Vantage,
    without_mounts: &BTreeMap<String, String>,
    without_landlock: &BTreeMap<String, String>,
) {
    let mut wrong = Vec::new();
    let mut held = 0;
    for row in rows {
        let Some((mounted, landlock)) = row.change() else {
            continue;
        };
        if vantage.expected(row, Network::Namespace, &FLAG_DIRS) != mounted {
            continue;
        }
        let of = |printed: &BTreeMap<String, String>| {
            printed
                .get(&row.probe)
                .map_or("not tried", String::as_str)
                .to_owned()
        };
        let (landlock_alone, mounts_alone) = (of(without_mounts), of(without_landlock));
        if landlock_alone != landlock {
            wrong.push(format!(
                "{}: {landlock_alone} with the mounts off, not {landlock}",
                row.probe
            ));
        }
        if mounts_alone != mounted {
            wrong.push(format!(
                "{}: {mounts_alone} with Landlock off, not {mounted}",
                row.probe
            ));
        }
        held += usize::from(landlock != "ok");
    }
    assert!(held > 0, "no write is held by two walls");
    assert!(wrong.is_empty(), "held by one wall:\n{}", wrong.join("\n"));
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/escape/walls_off.txt")
}

/// Each wall off, alone then together, opens what the pinned table says,
/// each wall opening something, a line a fact of the host decides by this
/// host's fact; update the table only where a change is deliberate, with
/// `UPDATE_FIXTURES=1` and this test's priced snapshot build (`cargo xtask
/// build --verify` runs it), which rewrites only this host's way of such a
/// line.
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
    assert!(
        run_makes_a_process_list(),
        "the table is of a box with a process list of its own, which this host refuses"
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
    let facts = host_facts(&rows, &control);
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
    let of = |switch: &str| {
        let column = WALLS.iter().position(|(_, named)| *named == switch);
        &runs[column.unwrap()]
    };
    each_write_held_twice(&rows, &vantage, of("run_mounts"), of("run_landlock"));
    let table = table(&rows, &vantage, &runs, &control);
    for (column, (_, switch)) in WALLS.iter().enumerate() {
        assert!(
            table
                .iter()
                .any(|(_, _, cells)| cells[column] == Cell::Through),
            "with {switch} off, no row gets through: a wall no attack tests"
        );
    }
    let pinned = std::fs::read_to_string(fixture()).unwrap_or_default();
    let rendered = render(&table, &facts, &pinned);
    if std::env::var_os("UPDATE_FIXTURES").is_some_and(|value| value == "1") {
        std::fs::write(fixture(), &rendered).unwrap();
    } else {
        assert!(
            rendered == pinned,
            "what the walls hold differs from tests/fixtures/escape/walls_off.txt; update it only if \
         the change is deliberate (see this test's doc):\n{rendered}"
        );
    }
}
