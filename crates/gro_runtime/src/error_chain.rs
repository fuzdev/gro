//! An error's message with its causes, for a message that carries an error
//! whose causes no print site will walk: one kept as text, or written into
//! another error's message.

use std::error::Error;

/// `error`'s message, then each of its causes', joined by `: `.
pub fn with_causes(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text.push_str(": ");
        text.push_str(&next.to_string());
        cause = next.source();
    }
    text
}
