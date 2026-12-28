//! The text notes of the project.

/// Read the number of a text note.
pub(super) fn parse_text_note(text: &str) -> Result<u32, String> {
    let number = text.parse().ok().filter(|n| *n > 0);
    number.ok_or_else(|| format!("{text} is not a number from 1."))
}
