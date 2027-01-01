//! What a console message may send to a terminal: text, line breaks, tabs,
//! and color and style (SGR) sequences.
//!
//! Every other control character prints as its escape (`\u{1b}`, as
//! `src/lib/escape_controls.ts` and the binary's own messages write one), so
//! no message moves the cursor, erases what's shown, sets the title or the
//! clipboard, or disguises a link. [`print()`](super::print()) asks for it
//! where the run's [`ConsoleStream::escapes`](crate::ConsoleStream::escapes)
//! says to, and marks a run that sent a style ([`is_styled`]). It's a boundary
//! against a package that holds neither the stdout nor the stderr host module's
//! handle, whose writes stay raw: no code of the run's can change the decision
//! or reach past it, since both are native.
//!
//! What it leaves is text: a message can imitate any line gro prints, in any
//! color, and a format character (a bidirectional override, a zero-width
//! space) prints as it is, since right-to-left text and emoji need some of
//! them.

use std::io::Write as _;

use crate::host::copied::{Unallocated, with_room};

/// What starts every escape sequence.
const ESC: u8 = 0x1b;

/// The first byte of each C1 control's UTF-8, and of the 32 printable
/// characters after them.
const C1_LEAD: u8 = 0xc2;

/// `text`, UTF-8, with each control character a terminal may not be sent
/// written as its `\u{…}` escape, the code point in lowercase hex, or `None`
/// when it holds none.
///
/// What passes: a newline, a tab, and a whole SGR sequence, which is `ESC [`,
/// then digits, `;`, and `:` alone, then `m`. One cut short or holding
/// anything else has its `ESC` escaped, and what follows is read as text.
///
/// # Errors
///
/// [`Unallocated`] when memory for the escaped copy can't be had.
pub fn escaped(text: &[u8]) -> Result<Option<Vec<u8>>, Unallocated> {
    let mut size = 0;
    let mut rest = text;
    while let Some((before, control, after)) = split_control(rest) {
        // `\u{`, one or two digits, and `}`
        size += before.len() + if control < 0x10 { 5 } else { 6 };
        rest = after;
    }
    if size == 0 {
        return Ok(None);
    }
    let mut escaped = with_room(size + rest.len()).ok_or(Unallocated::Text)?;
    let mut rest = text;
    while let Some((before, control, after)) = split_control(rest) {
        escaped.extend_from_slice(before);
        // a write to a `Vec` can't fail
        drop(write!(escaped, "\\u{{{control:x}}}"));
        rest = after;
    }
    escaped.extend_from_slice(rest);
    Ok(Some(escaped))
}

/// Whether `text`, as [`escaped`] leaves it, holds a color or style sequence:
/// the only `ESC` it lets through starts one.
pub fn is_styled(text: &[u8]) -> bool {
    text.contains(&ESC)
}

/// `text` about its first control character that doesn't pass: what's before
/// it, its code point, and what's after.
fn split_control(text: &[u8]) -> Option<(&[u8], u8, &[u8])> {
    let mut at = 0;
    loop {
        at += text.get(at..)?.iter().position(|byte| may_escape(*byte))?;
        let (before, rest) = text.split_at_checked(at)?;
        match rest {
            [ESC, b'[', parameters @ ..] if let Some(size) = sgr_size(parameters) => {
                at += 2 + size;
            }
            [C1_LEAD, control @ 0x80..=0x9f, after @ ..] => return Some((before, *control, after)),
            [C1_LEAD, ..] => at += 1,
            [control, after @ ..] => return Some((before, *control, after)),
            [] => return None,
        }
    }
}

/// Whether a character starting with `byte` may be one to escape: a C0
/// control but newline and tab, DEL, or what [`C1_LEAD`] starts.
const fn may_escape(byte: u8) -> bool {
    matches!(byte, 0..=0x08 | 0x0b..=0x1f | 0x7f | C1_LEAD)
}

/// How long the rest of an SGR sequence is whose `ESC [` comes before
/// `parameters`, its `m` included, or `None` when it's no whole one.
fn sgr_size(parameters: &[u8]) -> Option<usize> {
    let end = parameters
        .iter()
        .position(|byte| !matches!(byte, b'0'..=b'9' | b';' | b':'))?;
    (parameters.get(end) == Some(&b'm')).then_some(end + 1)
}

#[cfg(test)]
mod tests;
