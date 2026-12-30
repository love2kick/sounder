//! A lint over the window sources for the grid rules (phase 125): no egui
//! value box that grows with its text and no free value label in a row.
//!
//! A second lint finds menu entries that write their keys by hand (phase 254).
//!
//! The rules are in `AGENTS.md` (GUI rules, "Strict grids"). The cells are
//! in `sounder_ui::cell`.

use std::path::{Path, PathBuf};

/// The value labels that may change their width: (file, start of the line).
/// A menu text that changes only with a user action does not move a row.
const ALLOWED_LABELS: [(&str, &str); 1] = [(
    "src/gui/app/main_menus.rs",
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
/// `slider_box(` and whose statement and the next
/// statement have none of these and no `.show_value(false)`.
fn free_sliders(name: &str, text: &str) -> Vec<String> {
    let cells = ["show_value(false)", "slider_box("];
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

/// Tell if `text` is a key or a mouse gesture, for example `Ctrl+D`, `Delete` or `Double-click`.
fn is_key_text(text: &str) -> bool {
    let keys = ["Delete", "Insert", "Enter", "Space", "Esc", "Double-click"];
    let starts = ["Ctrl+", "Cmd+", "Alt+", "Shift+"];
    let is_function_key = text
        .strip_prefix('F')
        .is_some_and(|n| n.parse::<u8>().is_ok());
    keys.contains(&text) || is_function_key || starts.iter().any(|start| text.starts_with(start))
}

/// Give the name of the call that has the place at the end of `before` as an argument.
fn open_call(before: &str) -> &str {
    let mut closed = 0;
    for (at, sign) in before.char_indices().rev() {
        match sign {
            ')' => closed += 1,
            '(' if closed > 0 => closed -= 1,
            '(' => {
                let name = &before[..at];
                let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
                return &name[name.trim_end_matches(is_name).len()..];
            }
            ';' if closed == 0 => return "",
            _ => {}
        }
    }
    ""
}

/// Give the places of `text` that write the keys of a menu entry by hand: a `shortcut_text`, or a
/// button text that ends with keys in parentheses. The keys come from the table of the shortcuts.
fn hand_written_keys(name: &str, text: &str) -> Vec<String> {
    const ENTRIES: [&str; 8] = [
        "button",
        "new",
        "item",
        "menu_button",
        "menu_item",
        "checkbox",
        "selectable_label",
        "radio",
    ];
    let calls = text.match_indices(".shortcut_text(").map(|(at, _)| at);
    let ends = text.match_indices(")\"").filter_map(|(end, _)| {
        let line = &text[text[..end].rfind('\n').map_or(0, |at| at + 1)..end];
        let (label, keys) = line.rsplit_once('(')?;
        let quote = end - line.len() + label.rfind('"')?;
        let is_entry = ENTRIES.contains(&open_call(&text[..quote]));
        (is_entry && is_key_text(keys)).then_some(end)
    });
    calls
        .chain(ends)
        .map(|at| format!("{name}:{}", text[..at].lines().count()))
        .collect()
}

#[test]
fn the_lint_finds_keys_that_are_written_by_hand() {
    for bad in [
        "ui.add(Button::new(\"Cut\").shortcut_text(\"Ctrl+X\"));",
        "if ui.button(\"Remove (Delete)\").clicked() {",
        "item(ui, \"Quantize settings… (Ctrl+Shift+U)\")",
        "item(ui, if muted { \"Unmute (Alt+click)\" } else { \"Mute\" })",
        "ui.checkbox(&mut state.on(), \"Keys (F4)\")",
    ] {
        assert_eq!(hand_written_keys("x.rs", bad), ["x.rs:1"], "{bad}");
    }
    for good in [
        "ui.add(menu_button(\"Cut\", KeyCommand::Cut));",
        "ui.button(\"On\").hint(\"Turn it on (Enter)\")",
        "ui.button(\"Insert silence here (1 bar)\")",
    ] {
        assert!(hand_written_keys("x.rs", good).is_empty(), "{good}");
    }
}

/// Phase 254: the keys in the menus come only from the table of the shortcuts.
#[test]
fn menus_take_their_keys_from_the_table() {
    let found: Vec<String> = sources()
        .iter()
        .filter(|(name, _)| {
            name != "src/gui/shortcuts/command.rs" && !name.contains("/window_tests/")
        })
        .flat_map(|(name, text)| hand_written_keys(name, text))
        .collect();
    assert!(
        found.is_empty(),
        "use shortcuts::menu_button at: {found:#?}"
    );
}
