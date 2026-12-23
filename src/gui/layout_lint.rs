//! A lint over the window sources for the grid rules (phase 125): no egui
//! value box that grows with its text and no free value label in a row.
//!
//! The rules are in `AGENTS.md` (GUI rules, "Strict grids"). The cells are
//! in `sounder_ui::cell`.

use std::path::{Path, PathBuf};

/// The value labels that may change their width: (file, start of the line).
/// A menu text that changes only with a user action does not move a row.
const ALLOWED_LABELS: [(&str, &str); 1] = [(
    "src/gui/mod.rs",
    "ui.weak(format!(\"Interface size {:.0} %\"",
)];

/// Give the Rust files under `dir`, sorted.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("the source folder reads") {
            let path = entry.expect("the folder entry reads").path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Give the window sources as (path relative to the package, text), without
/// this file and the window tests.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = rust_files(&root.join("src/gui"));
    files.extend(rust_files(&root.join("crates/sounder-ui/src")));
    files
        .into_iter()
        .filter(|path| !path.ends_with("layout_lint.rs") && !path.ends_with("window_tests.rs"))
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("the source file reads");
            let name = path.strip_prefix(root).unwrap_or(&path);
            let name = name.display().to_string();
            (name.replace(std::path::MAIN_SEPARATOR, "/"), text)
        })
        .collect()
}

/// Tell if a format string has a number with a precision, for example
/// `{:.1}`, `{:+.0}` or `{value:.2}`.
fn has_number_format(text: &str) -> bool {
    text.match_indices('{').any(|(start, _)| {
        let rest = &text[start + 1..];
        let Some(end) = rest.find('}') else {
            return false;
        };
        let spec = &rest[..end];
        spec.split_once(':').is_some_and(|(_, format)| {
            format.trim_start_matches('+').starts_with('.')
                || format.contains(|c: char| c.is_ascii_digit()) && format.contains('.')
        })
    })
}

/// Give the sliders of `text` that show the egui value box with a width
/// that follows the text: each `Slider::new(` that is not an argument of
/// `slider_cell(` or `slider_box(` and whose statement and the next
/// statement have none of these and no `.show_value(false)`.
fn free_sliders(name: &str, text: &str) -> Vec<String> {
    let cells = ["show_value(false)", "slider_cell(", "slider_box("];
    text.match_indices("Slider::new(")
        .filter(|(start, _)| {
            // The start of the statement: after the last `;`, `{` or `}`.
            let before = &text[..*start];
            let from = before.rfind([';', '{', '}']).map_or(0, |i| i + 1);
            let rest = &text[*start..];
            // The end of the next statement: the second `;` after the slider.
            let end = rest
                .match_indices(';')
                .nth(1)
                .map_or(rest.len(), |(i, _)| i);
            let statement = &text[from..*start + end];
            !cells.iter().any(|cell| statement.contains(cell))
        })
        .map(|(start, _)| format!("{name}:{}", text[..start].lines().count()))
        .collect()
}

/// Give the labels of `text` that show a formatted number: their width
/// follows the value.
fn free_value_labels(name: &str, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let calls = [
        "label(format!(",
        "weak(format!(",
        "small(format!(",
        "strong(format!(",
        "label(RichText::new(format!(",
    ];
    lines
        .iter()
        .enumerate()
        .filter(|(index, line)| {
            let line = line.trim();
            if !calls.iter().any(|call| line.contains(call)) {
                return false;
            }
            let allowed = ALLOWED_LABELS
                .iter()
                .any(|(file, start)| *file == name && line.starts_with(start));
            // The format string can be on the next line.
            let next = lines.get(index + 1).copied().unwrap_or_default();
            !allowed && (has_number_format(line) || has_number_format(next))
        })
        .map(|(index, _)| format!("{name}:{}", index + 1))
        .collect()
}

#[test]
fn number_formats_are_found() {
    assert!(has_number_format("\"{:+.0} %\""));
    assert!(has_number_format("\"{reduction:.1} dB\""));
    assert!(!has_number_format("\"{} voices\""));
    assert!(!has_number_format("\"{name:<12}\""));
}

#[test]
fn the_lint_finds_a_free_slider_and_a_free_value_label() {
    let text = "ui.add(Slider::new(&mut a, 0.0..=1.0));\nui.label(format!(\"{:.1} dB\", a));\n";
    assert_eq!(free_sliders("x.rs", text), ["x.rs:1"]);
    assert_eq!(free_value_labels("x.rs", text), ["x.rs:2"]);
    let fixed = "let s = Slider::new(&mut a, 0.0..=1.0);\ncell::slider_box(ui, s, 4);\n";
    assert!(free_sliders("x.rs", fixed).is_empty());
}

/// L-7: the window sources keep the grid rules.
#[test]
fn window_sources_keep_the_grid_rules() {
    let mut found = Vec::new();
    for (name, text) in sources() {
        found.extend(free_sliders(&name, &text));
        found.extend(free_value_labels(&name, &text));
    }
    assert!(
        found.is_empty(),
        "use sounder_ui::cell (value_text, slider_cell, slider_box) at: {found:#?}"
    );
}
