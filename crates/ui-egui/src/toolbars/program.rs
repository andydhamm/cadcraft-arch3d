//! The program's own bars, and what a command looks like.
//!
//! Nothing here is stored and nothing here draws: this is what the program has, so a bar that
//! differs from it can be diffed against it.

/// The letters a button without an icon goes by: the first letters of its first two words, or the
/// first two letters when the label is one word.
pub(crate) fn initials(label: &str) -> String {
    let mut words = label.split_whitespace();
    let mut out = String::new();
    match (words.next(), words.next()) {
        (Some(a), Some(b)) => {
            for w in [a, b] {
                if let Some(c) = w.chars().next() {
                    out.push(c.to_ascii_uppercase());
                }
            }
        }
        (Some(a), None) => {
            out.extend(a.chars().take(2).map(|c| c.to_ascii_uppercase()));
        }
        (None, _) => {}
    }
    out
}
