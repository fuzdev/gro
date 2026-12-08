//! Reports of a failed run: an uncaught error as its message and V8's frames.

use std::error::Error as _;
use std::fmt::{self, Write as _};

use deno_core::error::{CoreError, CoreErrorKind, JsError, JsStackFrame};

use crate::RunError;
use crate::stack::push_file_name;

/// A failed run's report, as its lines.
///
/// A line can hold text the program chose, line breaks among it: an error's
/// message, a thrown value, a frame of a stack it set. The lines are the
/// report's own breaks: between a message and its frames, a frame and the
/// next, a `cause` and the frames before it, and, inside a message, before
/// a frame's `at` (a module that failed to strip names its position so),
/// so the only line a program's text can start is a frame's, as its stack
/// can. A frame is a line up to the next frame's, so a break in its own
/// text (a module's file name holding one) stays inside it, unless what
/// follows it reads as a frame's start (four spaces and `at `), as in a
/// stack V8 formats. An embedder
/// that shows the report to a person escapes each line whole, its breaks
/// included, and breaks only between lines. Displayed, the lines join with
/// `\n`, unescaped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    lines: Vec<String>,
}

impl Report {
    /// The report's lines, in order, each as the run gave its text.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Appends `line` as a line of its own.
    fn push(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    /// Appends `text` as [`Self::push_message`] does, each line it makes
    /// after `indent`, so a frame's `at` in it starts a line no shallower
    /// than the text's own.
    fn push_message_at(&mut self, indent: &str, text: &str) {
        let start = self.lines.len();
        self.push_message(text);
        for line in &mut self.lines[start..] {
            line.insert_str(0, indent);
        }
    }

    /// Appends `text` to the last line.
    fn end_last(&mut self, text: &str) {
        if let Some(line) = self.lines.last_mut() {
            line.push_str(text);
        }
    }

    /// Appends `text`, a message, as lines broken before each frame's `at`
    /// in it, [`FRAME_BREAK`] as a stack breaks before one, and nowhere
    /// else.
    fn push_message(&mut self, text: &str) {
        let mut line = String::new();
        for (index, part) in text.split('\n').enumerate() {
            if index > 0 {
                if part.starts_with(&FRAME_BREAK[1..]) {
                    self.lines.push(std::mem::take(&mut line));
                } else {
                    line.push('\n');
                }
            }
            line.push_str(part);
        }
        self.lines.push(line);
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.lines.join("\n"))
    }
}

impl From<Report> for String {
    fn from(report: Report) -> Self {
        report.to_string()
    }
}

/// Renders a failed run: a JS error as its message and stack frames, with
/// each `cause`; anything else by its message chain.
pub fn uncaught(error: &CoreError) -> RunError {
    RunError::Uncaught(report(error))
}

/// The report [`uncaught`] makes of `error`: [`report_js`]'s of a JS error,
/// else the error's message, then, after a blank line, `Caused by:` and its
/// source's message indented, as `deno_core` prints it.
pub fn report(error: &CoreError) -> Report {
    if let CoreErrorKind::Js(error) = &*error.0 {
        return report_js(error);
    }
    let mut report = Report { lines: Vec::new() };
    report.push_message(&error.to_string());
    if let Some(source) = error.source() {
        report.push("");
        report.push("Caused by:");
        report.push_message(&format!(
            "    {}",
            source.to_string().replace('\n', "\n    ")
        ));
    }
    report
}

/// The most errors a report prints among `AggregateError`s' members, a
/// member and every error beneath it (its `cause`, its own members) each
/// counted, so a report holds the text of few errors more than its cause
/// chain's, however many members `deno_core` converted (up to 256), each
/// with a stack as long as the program likes. It is the bound a usage
/// error puts on the arguments it prints; the console's, 100 members,
/// bounds one list, not the lists beneath it.
const MAX_MEMBER_ERRORS: usize = 16;

/// `Uncaught Error: message`, then V8's frames, each `at
/// file:///path:line:column`, then an `AggregateError`'s members
/// ([`push_members`], up to [`MAX_MEMBER_ERRORS`] in all), then each
/// `cause` as `Caused by: Error: message` with its frames and members, each
/// a line of the report. A module's top-level throw reads `Uncaught (in
/// promise)`, since evaluating a module settles a promise. A cyclic chain
/// prints its repeated error once more and ends there: `deno_core` converts
/// the repeat without its `cause` or members, matching objects by identity.
/// The report doesn't mark the repeat, because the converted errors are
/// copies, and errors made at one site (a retry loop's) are equal by value
/// without being the same object.
pub fn report_js(error: &JsError) -> Report {
    let mut report = Report { lines: Vec::new() };
    let mut budget = MAX_MEMBER_ERRORS;
    report.push_message(&error.exception_message);
    push_frames(&mut report, error, "");
    push_members(&mut report, error, "", &mut budget);
    let mut next = error.cause.as_deref();
    while let Some(cause) = next {
        report.push_message(&format!("Caused by: {}", describe(cause)));
        push_frames(&mut report, cause, "");
        push_members(&mut report, cause, "", &mut budget);
        next = cause.cause.as_deref();
    }
    report
}

/// The members `deno_core` converted of an `AggregateError`, none for one
/// with no members, whose list it leaves unset, or any other error.
fn members(error: &JsError) -> &[JsError] {
    error.aggregated.as_deref().unwrap_or_default()
}

/// Appends an `AggregateError`'s members as `console.error` prints them,
/// Node's form: ` {` after its last line, then `[errors]: [`, each member
/// as [`push_inspected`] prints it four spaces deeper, a comma after each
/// but the last, then `]` and `}`, each line after `indent`, while
/// `budget` remains ([`push_member_list`]). A placeholder `deno_core` made
/// for a member it couldn't read prints as its message.
fn push_members(report: &mut Report, error: &JsError, indent: &str, budget: &mut usize) {
    let members = members(error);
    if members.is_empty() {
        return;
    }
    report.end_last(" {");
    push_member_list(report, members, indent, budget);
    report.push(format!("{indent}}}"));
}

/// Appends `[errors]: [`, each of `members` four spaces deeper than
/// `indent`, a comma after each but the last, then `]`, as two spaces
/// deeper than `indent` as the braces holding them. As many members print
/// as `budget` has errors left, each printed taking one, and each keeping
/// one for every member after it that prints, so what lies beneath a
/// member (its `cause`, its own members) spends only what the members
/// after it leave; the members past those are counted on a line of their
/// own, `… (N more)`, the console's `... N more items`.
fn push_member_list(report: &mut Report, members: &[JsError], indent: &str, budget: &mut usize) {
    report.push(format!("{indent}  [errors]: ["));
    let deeper = format!("{indent}    ");
    let shown = members.len().min(*budget);
    for (index, member) in members[..shown].iter().enumerate() {
        let kept = shown - index - 1;
        let mut share = *budget - kept;
        push_inspected(report, member, &deeper, "", &mut share);
        *budget = share + kept;
        if index + 1 < members.len() {
            report.end_last(",");
        }
    }
    if shown < members.len() {
        report.push(format!("{deeper}… ({} more)", members.len() - shown));
    }
    report.push(format!("{indent}  ]"));
}

/// Appends `error` as `console.error` prints one inside another, Node's
/// form: `label` and its header ([`describe`]), then its frames, each line
/// after `indent`, then, when it has a `cause` or members, ` {` after its
/// last line, `[cause]:` and the cause printed two spaces deeper, a comma
/// before the members, its members ([`push_member_list`]), and `}`. It
/// takes one error from `budget`, which the caller checked holds one, and
/// its cause prints while one is left beside one for each member that
/// prints, else as `[cause]: … (N more)`, counting the causes of its chain.
/// Every line of a message is indented, so a frame its text forges reads
/// as its own, never as an error's around it.
fn push_inspected(
    report: &mut Report,
    error: &JsError,
    indent: &str,
    label: &str,
    budget: &mut usize,
) {
    *budget = budget.saturating_sub(1);
    report.push_message_at(indent, &format!("{label}{}", describe(error)));
    push_frames(report, error, indent);
    let members = members(error);
    let cause = error.cause.as_deref();
    if cause.is_none() && members.is_empty() {
        return;
    }
    report.end_last(" {");
    if let Some(cause) = cause {
        let deeper = format!("{indent}  ");
        if *budget > 0 {
            let kept = members.len().min(*budget - 1);
            let mut share = *budget - kept;
            push_inspected(report, cause, &deeper, "[cause]: ", &mut share);
            *budget = share + kept;
        } else {
            let causes = std::iter::successors(Some(cause), |cause| cause.cause.as_deref()).count();
            report.push(format!("{deeper}[cause]: … ({causes} more)"));
        }
        if !members.is_empty() {
            report.end_last(",");
        }
    }
    if !members.is_empty() {
        push_member_list(report, members, indent, budget);
    }
    report.push(format!("{indent}}}"));
}

/// An error object's [`header`], as its stack starts, else, for a thrown
/// value that isn't one or an error whose `name` or `message` `deno_core`
/// couldn't read as a string (it then has neither), the value as V8
/// printed it.
fn describe(error: &JsError) -> String {
    match (error.name.as_deref(), error.message.as_deref()) {
        (None, None) => error
            .exception_message
            .strip_prefix("Uncaught (in promise) ")
            .or_else(|| error.exception_message.strip_prefix("Uncaught "))
            .unwrap_or(&error.exception_message)
            .to_owned(),
        (name, message) => header(name, message),
    }
}

/// Appends the error's frames, each after `indent`: those of its stack
/// ([`push_stack`]), or when it has none (a syntax error's stack is its
/// message alone), the location V8 reported for it ([`location`]).
fn push_frames(report: &mut Report, error: &JsError, indent: &str) {
    let pushed = error.stack.as_deref().is_some_and(|stack| {
        push_stack(
            report,
            stack,
            &header(error.name.as_deref(), error.message.as_deref()),
            indent,
        )
    });
    if !pushed && let Some(line) = error.frames.first().and_then(location) {
        report.push(format!("{indent}{line}"));
    }
}

/// A frame's location as its own line, `    at <file>:<line>:<column>`, its
/// file name percent-decoded as V8's frames print theirs
/// ([`push_file_name`]), or none when V8 left out a part of it.
fn location(frame: &JsStackFrame) -> Option<String> {
    let (Some(file_name), Some(line), Some(column)) =
        (&frame.file_name, frame.line_number, frame.column_number)
    else {
        return None;
    };
    let mut text = String::from("    at ");
    push_file_name(&mut text, file_name);
    write!(text, ":{line}:{column}").unwrap_or_default();
    Some(text)
}

/// What starts each frame of a stack V8 formatted, after the line before.
const FRAME_BREAK: &str = "\n    at ";

/// Appends the frames of `stack`, an error's, whose header V8 would format
/// as `header`, each after `indent`, returning whether it appended any.
///
/// A stack V8 formatted (`stack.rs`) is its header, then each frame after
/// [`FRAME_BREAK`]. The header repeats the message, which the report has
/// shown, a frame it names (a strip's position) included, so it's skipped;
/// and each frame runs to the next, so a line break in its text stays in
/// its line. A stack that doesn't start with the header (a program's own
/// `.stack` or `Error.prepareStackTrace` text can start otherwise) gives
/// its lines starting with `at`, and none of the rest.
fn push_stack(report: &mut Report, stack: &str, header: &str, indent: &str) -> bool {
    let mut pushed = false;
    match stack
        .strip_prefix(header)
        .filter(|rest| rest.is_empty() || rest.starts_with('\n'))
    {
        Some(frames) => {
            for frame in frames.split(FRAME_BREAK).skip(1) {
                report.push(format!("{indent}    at {frame}"));
                pushed = true;
            }
        }
        None => {
            for frame in stack
                .lines()
                .filter(|line| line.trim_start().starts_with("at "))
            {
                report.push(format!("{indent}{frame}"));
                pushed = true;
            }
        }
    }
    pushed
}

/// The header V8 formats of an error's stack, by its `name` and `message`,
/// as `stack.rs` makes it: `name: message`, `name` or `message` alone when
/// the other is empty, and `Error` for a missing `name`.
fn header(name: Option<&str>, message: Option<&str>) -> String {
    let name = name.unwrap_or("Error");
    let message = message.unwrap_or_default();
    if name.is_empty() {
        message.to_owned()
    } else if message.is_empty() {
        name.to_owned()
    } else {
        format!("{name}: {message}")
    }
}

#[cfg(test)]
mod tests;
