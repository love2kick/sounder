//! A check of the error texts of the controller against the message style.
//!
//! The style: a sentence that starts with a capital letter, ends with a full
//! stop or a question mark, names the fix, and has at most
//! [`MAX_MESSAGE`] characters when each `{...}` placeholder counts as
//! [`PLACEHOLDER`] characters. The toast and the log show these texts.

use std::path::Path;

/// The longest text in characters.
const MAX_MESSAGE: usize = 80;

/// The characters that one `{...}` placeholder counts for: a track name or a
/// number in the real text.
const PLACEHOLDER: usize = 8;

/// The calls whose next string literal is an error text.
const ERROR_CALLS: [&str; 3] = ["Err(", "ok_or(", "ok_or_else(||"];

/// Find the error texts of one source text, with their line numbers.
fn error_texts(source: &str) -> Vec<(usize, String)> {
    let mut texts = Vec::new();
    for call in ERROR_CALLS {
        for (start, _) in source.match_indices(call) {
            let rest = source[start + call.len()..].trim_start();
            let rest = rest.strip_prefix("format!(").map_or(rest, str::trim_start);
            let Some(literal) = rest.strip_prefix('"') else {
                continue;
            };
            let end = literal.find('"').unwrap_or(literal.len());
            let line = source[..start].matches('\n').count() + 1;
            texts.push((line, literal[..end].to_string()));
        }
    }
    texts
}

/// Give the problems of one error text, or an empty list.
fn problems(text: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    if !text.starts_with(|c: char| c.is_uppercase() || c == '{') {
        found.push("does not start with a capital letter");
    }
    if !text.trim_end().ends_with(['.', '?']) {
        found.push("does not end with a full stop");
    }
    let mut length = 0;
    let mut placeholder = false;
    for c in text.chars() {
        match c {
            '{' => {
                placeholder = true;
                length += PLACEHOLDER;
            }
            '}' => placeholder = false,
            _ if !placeholder => length += 1,
            _ => {}
        }
    }
    if length > MAX_MESSAGE {
        found.push("is longer than 80 characters");
    }
    found
}

#[test]
fn problems_find_the_wrong_style() {
    assert!(problems("Track {id} is gone. Select another track.").is_empty());
    assert_eq!(
        problems("no track"),
        [
            "does not start with a capital letter",
            "does not end with a full stop"
        ]
    );
    assert_eq!(
        problems(&format!("{}.", "A".repeat(80))),
        ["is longer than 80 characters"]
    );
    assert_eq!(
        error_texts("x.ok_or_else(|| format!(\"No {id}.\"))?;\nErr(\"Bad\".into())"),
        [(2, "Bad".to_string()), (1, "No {id}.".to_string())]
    );
}

#[test]
fn controller_errors_follow_the_message_style() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/controller");
    let mut wrong = Vec::new();
    let mut count = 0;
    for entry in std::fs::read_dir(&folder).expect("the controller folder exists") {
        let path = entry.expect("a folder entry").path();
        // This file names the calls in its own string literals.
        if path.extension().is_none_or(|extension| extension != "rs") || path.ends_with(file!()) {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("a source file");
        for (line, text) in error_texts(&source) {
            count += 1;
            for problem in problems(&text) {
                wrong.push(format!("{}:{line}: {text:?} {problem}", path.display()));
            }
        }
    }
    assert!(count > 200, "only {count} error texts found");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
