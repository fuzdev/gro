//! Lists joined for prose, the one form the runtime's messages and the
//! binary's share.

use std::borrow::Borrow;

/// The word before a prose list's last item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conjunction {
    /// `a, b, and c`.
    And,
    /// `a, b, or c`.
    Or,
}

/// `items` joined for prose, `conjunction` before the last, with a comma
/// before it too from three on: `a`, `a and b`, `a, b, and c`.
pub fn prose_list<S: Borrow<str>>(items: &[S], conjunction: Conjunction) -> String {
    let word = match conjunction {
        Conjunction::And => "and",
        Conjunction::Or => "or",
    };
    match items {
        [] => String::new(),
        [one] => one.borrow().to_owned(),
        [first, second] => format!("{} {word} {}", first.borrow(), second.borrow()),
        [rest @ .., last] => format!("{}, {word} {}", rest.join(", "), last.borrow()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Conjunction, prose_list};

    /// A prose list names one item as it is, two joined by the
    /// conjunction, and three or more with a comma before it too.
    #[test]
    fn a_prose_list_joins_its_items_with_the_conjunction() {
        for (listed, and, or) in [
            (&[][..], "", ""),
            (&["a"], "a", "a"),
            (&["a", "b"], "a and b", "a or b"),
            (&["a", "b", "c"], "a, b, and c", "a, b, or c"),
            (&["a", "b", "c", "d"], "a, b, c, and d", "a, b, c, or d"),
        ] {
            assert_eq!(prose_list(listed, Conjunction::And), and);
            assert_eq!(prose_list(listed, Conjunction::Or), or);
        }
    }
}
