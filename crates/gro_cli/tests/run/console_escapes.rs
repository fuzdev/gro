//! What a run's console sends a terminal: its control characters escaped
//! while its grants hold, color and style sequences apart, and nothing
//! escaped under `-A`, on a stream that's no terminal, or by the stdout and
//! stderr host modules. The plain build's runs keep their grants in no box,
//! as one under `GRO_FALLBACK=all` does, and a snapshot build's are in theirs.

use std::process::Command;

use crate::support::{spawn, wrapped_fgro_command};
use crate::temp_fixtures;

const ON_TERMINAL: &str = include_str!("../fixtures/on_terminal.py");

/// What a run of `script` with `flags`, which exits 0, sends a terminal on the
/// streams `on` names (`on_terminal.py`), and the bytes of the stream it isn't
/// on.
fn on_terminal(name: &str, flags: &[&str], on: &str, script: &str) -> (String, String) {
    let (shown, piped, code) = ended_on_terminal(name, flags, on, script);
    assert_eq!(code, Some(0), "{shown}\n{piped}");
    (shown, piped)
}

/// [`on_terminal`] for a run that exits with any code, and the code.
fn ended_on_terminal(
    name: &str,
    flags: &[&str],
    on: &str,
    script: &str,
) -> (String, String, Option<i32>) {
    let fixtures = temp_fixtures(
        &format!("console_escapes_{name}"),
        &[("on_terminal.py", ON_TERMINAL), ("main.js", script)],
    );
    let mut python = Command::new("python3");
    python.args(["-I", "on_terminal.py", on]);
    let args = [&["run"], flags, &["main.js"]].concat();
    let mut command = wrapped_fgro_command(python, &args);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    let shown = String::from_utf8(output.stdout).unwrap();
    let piped = String::from_utf8(output.stderr).unwrap();
    (shown, piped, output.status.code())
}

/// Each console call a message of controls, the clipboard, the title, a
/// link, the cursor, and a line drawn over among them, then styles: whole,
/// nested, malformed, and split across two calls.
const MESSAGES: &str = "\
console.log('clipboard \\x1b]52;c;aGk=\\x07');
console.error('title \\x1b]0;forged\\x1b\\\\');
console.info('link \\x1b]8;;https://a.example\\x1b\\\\b\\x1b]8;;\\x1b\\\\');
console.warn('cursor \\x1b[2A\\x1b[2K\\x1b[1;1H');
console.debug('over\\rwritten\\b\\x7f');
console.log('c1 \\x9b2J\\x9d0;forged\\x9c caf\\u00e9');
console.log('style \\x1b[1;38:5:208mbold\\x1b[31mred\\x1b[39m\\x1b[0m\\tend');
console.log('malformed \\x1b[31;\\x1b[>4m\\x1b[?25l');
console.log('split \\x1b[');
console.log('2J \\x1b');
console.log('[31m');
";

/// What [`MESSAGES`] sends as the console formats it, each a line.
const WRITTEN: &str = "\
clipboard \x1b]52;c;aGk=\x07
title \x1b]0;forged\x1b\\
link \x1b]8;;https://a.example\x1b\\b\x1b]8;;\x1b\\
cursor \x1b[2A\x1b[2K\x1b[1;1H
over\rwritten\x08\x7f
c1 \u{9b}2J\u{9d}0;forged\u{9c} caf\u{e9}
style \x1b[1;38:5:208mbold\x1b[31mred\x1b[39m\x1b[0m\tend
malformed \x1b[31;\x1b[>4m\x1b[?25l
split \x1b[
2J \x1b
[31m
";

/// [`WRITTEN`] as a terminal is sent it.
const ESCAPED: &str = "\
clipboard \\u{1b}]52;c;aGk=\\u{7}
title \\u{1b}]0;forged\\u{1b}\\
link \\u{1b}]8;;https://a.example\\u{1b}\\b\\u{1b}]8;;\\u{1b}\\
cursor \\u{1b}[2A\\u{1b}[2K\\u{1b}[1;1H
over\\u{d}written\\u{8}\\u{7f}
c1 \\u{9b}2J\\u{9d}0;forged\\u{9c} caf\u{e9}
style \x1b[1;38:5:208mbold\x1b[31mred\x1b[39m\x1b[0m\tend
malformed \\u{1b}[31;\\u{1b}[>4m\\u{1b}[?25l
split \\u{1b}[
2J \\u{1b}
[31m
";

#[test]
fn a_console_s_controls_are_escaped_for_a_terminal() {
    let (shown, piped) = on_terminal("both", &[], "both", MESSAGES);
    assert_eq!(piped, "");
    assert_eq!(shown, ESCAPED);
}

/// `-A` holds no grant, so there's none to go around.
#[test]
fn a_console_under_a_is_written_as_it_is() {
    let (shown, piped) = on_terminal("all", &["-A"], "both", MESSAGES);
    assert_eq!(piped, "");
    assert_eq!(shown, WRITTEN);
}

/// Each stream is asked for itself.
#[test]
fn a_stream_that_is_no_terminal_is_written_as_it_is() {
    for on in ["stdout", "stderr"] {
        let script = "console.log('out \\x1b[2J');\nconsole.error('err \\x1b[2J');\n";
        let (shown, piped) = on_terminal(on, &[], on, script);
        let (escaped, raw) = if on == "stdout" {
            ("out", "err")
        } else {
            ("err", "out")
        };
        assert_eq!(shown, format!("{escaped} \\u{{1b}}[2J\n"), "{on}");
        assert_eq!(piped, format!("{raw} \x1b[2J\n"), "{on}");
    }
}

/// The modules are the grant for raw output. Patching an intrinsic changes
/// nothing of what the console escapes.
#[test]
fn the_host_modules_write_raw_and_no_patch_stops_the_console_s_escapes() {
    let script = "\
import { stdout } from '@fuzdev/gro/stdout.ts';
import { stderr } from '@fuzdev/gro/stderr.ts';
String.prototype.replace = String.prototype.replaceAll = function () { return String(this); };
RegExp.prototype.test = RegExp.prototype.exec = () => null;
Array.prototype.join = () => '';
await stdout.write('out \\x1b[2J\\r\\n');
await stderr.write('err \\x1b]0;t\\x07\\n');
console.log('log \\x1b[2J');
";
    let (shown, _) = on_terminal("modules", &[], "both", script);
    assert_eq!(shown, "out \x1b[2J\r\nerr \x1b]0;t\x07\nlog \\u{1b}[2J\n");
}

/// What prints through the console in other ways: a table, a group's label
/// and its indentation, a trace, a count, and an assertion.
#[test]
fn every_console_method_is_escaped() {
    let script = "\
console.table([{'a\\x1b[2J': 'b\\r'}]);
console.group('group \\x1b[2J');
console.log('in\\rside');
console.groupEnd();
console.count('count \\x1b[2J');
console.assert(false, 'assert \\x1b[2J');
console.dir('dir \\x9b2J');
console.trace('trace \\x1b[2J');
console.log(new Error('error \\x1b[2J'));
console.time('time \\x1b[2J');
console.timeEnd('time \\x1b[2J');
";
    let (shown, _) = on_terminal("methods", &[], "both", script);
    // colors apart, no control but line breaks is left
    let mut left = String::new();
    let mut rest = shown.as_str();
    while let Some((before, after)) = rest.split_once("\x1b[") {
        left.push_str(before);
        let (style, after) = after.split_once('m').expect("a style");
        assert!(
            style.bytes().all(|b| b.is_ascii_digit() || b == b';'),
            "{style:?} in {shown:?}"
        );
        rest = after;
    }
    left.push_str(rest);
    assert!(
        left.chars().all(|c| c == '\n' || !c.is_control()),
        "{left:?}"
    );
    for text in [
        "group \\u{1b}[2J\n  in\\u{d}side\n",
        "count \\u{1b}[2J: 1\n",
        "assert \\u{1b}[2J\n",
        "trace \\u{1b}[2J\n",
        "time \\u{1b}[2J: ",
    ] {
        assert!(left.contains(text), "{text:?} in {left:?}");
    }
}

/// `console.clear()` does nothing where the console is escaped, a group's
/// indentation kept, and clears elsewhere, `-A`'s terminal and a pipe alike.
#[test]
fn clear_does_nothing_where_the_console_is_escaped() {
    let script = "console.group('a');\nconsole.clear();\nconsole.log('b');\n";
    let (shown, _) = on_terminal("clear", &[], "stdout", script);
    assert_eq!(shown, "a\n  b\n");
    let cleared = "a\n\x1b[1;1H\x1b[0Jb\n";
    let (shown, _) = on_terminal("clear_all", &["-A"], "stdout", script);
    assert_eq!(shown, cleared);
    let (_, piped) = on_terminal("clear_piped", &[], "stderr", script);
    assert_eq!(piped, cleared);
}

/// A style the console leaves on would hide what gro prints as the run ends, so
/// the first of those lines resets it, once, however the run ends.
#[test]
fn gro_s_own_lines_reset_a_style_the_console_left_on() {
    const RESET: &str = "\x1b[0;10m";
    let refused = "await import('no:such').catch(() => {});\n";
    let exit = "import { exit } from '@fuzdev/gro/exit.ts';\n";
    let concealed = "console.log('a\\x1b[8m');\n";
    for (name, script) in [
        ("refused", format!("{concealed}{refused}")),
        ("uncaught", format!("{concealed}throw new Error('b');\n")),
        (
            "both",
            format!("{concealed}{refused}throw new Error('b');\n"),
        ),
        ("exit", format!("{exit}{concealed}{refused}exit(3);\n")),
    ] {
        let name = format!("reset_{name}");
        let (shown, _, code) = ended_on_terminal(&name, &[], "both", &script);
        assert_ne!(code, Some(0), "{name}");
        let lines = shown.strip_prefix("a\x1b[8m\n").expect("the message");
        let lines = lines.strip_prefix(RESET).expect("the reset");
        assert!(lines.starts_with("error: "), "{name}: {lines:?}");
        assert!(!lines.contains('\u{1b}'), "{name}: {lines:?}");
    }
}

/// With no style sent through the console, no line of gro's, no terminal for
/// it, or under `-A`, no reset is written.
#[test]
fn a_style_is_reset_only_where_gro_prints_after_one() {
    const RESET: &str = "\x1b[0;10m";
    let fails = "throw new Error('b');\n";
    let styled = format!("console.log('a\\x1b[8m');\n{fails}");
    for (name, flags, on, script) in [
        (
            "unstyled",
            &[][..],
            "both",
            format!("console.log('a\\x1b[2J');\n{fails}"),
        ),
        ("stdout", &[], "stdout", styled.clone()),
        ("stderr", &[], "stderr", styled.clone()),
        ("all", &["-A"], "both", styled),
    ] {
        let name = format!("no_reset_{name}");
        let (shown, piped, code) = ended_on_terminal(&name, flags, on, &script);
        assert_ne!(code, Some(0), "{name}");
        assert!(
            !format!("{shown}{piped}").contains(RESET),
            "{name}: {shown:?} {piped:?}"
        );
    }
    let (shown, _) = on_terminal("no_reset_done", &[], "both", "console.log('a\\x1b[8m');\n");
    assert_eq!(shown, "a\x1b[8m\n");
}
