use super::groups::Entry;
use super::key_caps::Part;
use super::*;
use crate::gui::shortcuts;

/// The keys that only the Help window shows: the place, a part of the keys and the reason.
const ONLY_HELP: [(&str, &str, &str); 34] = [
    (
        "Device panel",
        "(pointer on ",
        "the keys of one picture: its tooltip tells them",
    ),
    (
        "Device panel",
        "(on the empty patch graph)",
        "the keys of one picture",
    ),
    ("Device panel", "Click on a ring", "a simple click"),
    (
        "Device panel",
        "Ctrl+D, Ctrl+C, Ctrl+V",
        "the group Edit has them",
    ),
    ("Device panel", "Delete", "the group Edit has it"),
    ("Browser list", "Esc", "an end of a mode"),
    (
        "Browser list, compare",
        "",
        "the keys of a mode: the browser shows them",
    ),
    (
        "Browser list, hot-swap of a sample",
        "",
        "the keys of a mode: the browser shows them",
    ),
    ("Session, Mixer", "Delete", "the group Edit has it"),
    ("Mixer", "Wheel, Shift+wheel", "the usual scroll"),
    ("Session", "Click Empty", "simple clicks"),
    (
        "Session",
        "Drag from an empty slot",
        "the mouse form of \"Select more slots\"",
    ),
    ("Session", "Drag a selected slot", "a simple drag"),
    (
        "Session",
        "Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D",
        "the group Edit has them",
    ),
    ("Session", "Delete", "the group Edit has it"),
    (
        "Session",
        "W (piano off)",
        "the same as in the group Arrangement",
    ),
    ("Arrangement", "Delete", "the group Edit has it"),
    ("Arrangement", "Ctrl+D", "the group Edit has it"),
    (
        "Arrangement",
        "Z (piano off)",
        "a second key of \"Zoom to the selection\"",
    ),
    (
        "Arrangement",
        "Ctrl+C, Ctrl+X, Ctrl+V",
        "the group Edit has them",
    ),
    (
        "Arrangement",
        "Ctrl+drag on an empty place",
        "a form of \"Add to the selection\"",
    ),
    (
        "Arrangement",
        "Shift+click",
        "a form of \"Add to the selection\"",
    ),
    ("Arrangement", "Drag ", "a simple drag"),
    (
        "Arrangement",
        "Ctrl+click on S",
        "the group Tracks and mixer has it",
    ),
    ("Arrangement", "Right-click a clip", "a menu"),
    ("Arrangement, Clip editor", "", "a menu"),
    (
        "All views",
        "Double-click the top border",
        "the key is in the group Views and windows",
    ),
    ("All views", "Drag an item", "a simple drag"),
    (
        "Clip editor",
        "C",
        "simple clicks, and the keys of the group Edit",
    ),
    ("Clip editor", "Delete", "the group Edit has it"),
    ("Clip editor", "Esc", "the group Edit has it"),
    ("Clip editor", "Drag on the steps", "a simple drag"),
    ("Clip editor", "Wheel, drag on the keys", "the usual scroll"),
    ("Piano", "A to L, Q to P", "the keys of \"Keys in scale\""),
];

/// The places with keys for one small window.
const SMALL_PLACES: [&str; 3] = [
    "Field for a note (Ctrl+Shift+N)",
    "Notes",
    "MIDI learn, key map",
];

fn entries() -> Vec<Entry> {
    let entries = GROUPS.iter().flat_map(|group| group.entries);
    entries.copied().collect()
}

/// Phase 255: each function of the tables is in the sheet one time, or it has a reason.
#[test]
fn each_function_is_in_the_sheet_one_time() {
    let entries = entries();
    for (index, entry) in entries.iter().enumerate() {
        assert!(entry.line().is_some(), "{entry:?} is not in the tables");
        assert!(
            !entries[..index].contains(entry),
            "{entry:?} is there twice"
        );
    }
    for binding in shortcuts::listed() {
        assert!(
            entries.contains(&Entry::Global(binding.action)),
            "{}",
            binding.keys
        );
    }
    for line in shortcuts::local() {
        let entry = match line.command {
            Some(command) => Entry::View(command),
            None => Entry::Label(line.label),
        };
        if line.label.is_empty() {
            let small = SMALL_PLACES.contains(&line.place);
            let reason = (ONLY_HELP.iter())
                .any(|(place, keys, _)| *place == line.place && line.keys.contains(keys));
            assert!(
                small || reason,
                "{}: {} has no label",
                line.place,
                line.keys
            );
        } else {
            assert!(
                entries.contains(&entry),
                "{} is not in the sheet",
                line.label
            );
        }
    }
    for (place, keys, reason) in ONLY_HELP {
        let used = shortcuts::local()
            .any(|line| line.label.is_empty() && line.place == place && line.keys.contains(keys));
        assert!(used, "{place}: {keys} ({reason}) has no line");
    }
}

#[test]
fn the_labels_of_the_lines_without_a_name_differ() {
    let mut labels: Vec<_> = (shortcuts::local())
        .filter(|line| line.command.is_none() && !line.label.is_empty())
        .map(|line| line.label)
        .collect();
    let count = labels.len();
    labels.sort_unstable();
    labels.dedup();
    assert_eq!(labels.len(), count);
}

#[test]
fn the_group_of_the_view_comes_first() {
    for (place, name) in [
        ("Session", "Session"),
        ("Arrangement", "Arrangement"),
        ("Mixer", "Tracks and mixer"),
        ("Clip editor", "Notes in the clip editor"),
        ("Device panel", "Devices and knobs"),
        ("Global", "Views and windows"),
    ] {
        let groups = found(place, "");
        assert_eq!(groups[0].0.name, name);
        assert_eq!(groups.len(), GROUPS.len());
    }
    assert_eq!(found("Nowhere", "")[0].0.name, "Play and record");
}

#[test]
fn the_search_finds_the_label_the_keys_and_the_long_text() {
    let labels = |search: &str| -> Vec<&str> {
        let groups = found("Session", search);
        groups
            .iter()
            .flat_map(|(_, lines)| lines.iter().map(|l| l.label))
            .collect()
    };
    assert_eq!(labels("quantize set"), ["Quantize settings"]);
    let keys = if cfg!(target_os = "macos") {
        "cmd+m"
    } else {
        "ctrl+m"
    };
    assert_eq!(labels(keys), ["Metronome"]);
    // Only the long text has the word.
    assert_eq!(labels("stereo"), ["Mono"]);
    assert!(labels("xyzzy").is_empty());
}

#[test]
fn a_function_with_two_keys_has_one_line() {
    let line = Entry::Global(shortcuts::Shortcut::Redo).line().unwrap();
    assert_eq!(line.keys, "Ctrl+Shift+Z, Ctrl+Y");
}

#[test]
fn the_keys_become_caps_and_words() {
    let cap = |text: &str| Part::Cap(text.to_owned());
    let word = |text: &str| Part::Word(text.to_owned());
    for (keys, parts) in [
        ("Ctrl+Shift+S", vec![cap("Ctrl"), cap("Shift"), cap("S")]),
        ("Ctrl++", vec![cap("Ctrl"), cap("+")]),
        ("Ctrl+-", vec![cap("Ctrl"), cap("-")]),
        ("Shift+drag on the ruler", vec![cap("Shift"), word("drag")]),
        (
            "Alt+drag on a knob, a slider or a handle",
            vec![cap("Alt"), word("drag")],
        ),
        ("Double-click", vec![word("double-click")]),
        ("Z, X", vec![cap("Z"), Part::Gap, cap("X")]),
        (
            "1 to 9, 0",
            vec![cap("1"), word("–"), cap("9"), Part::Gap, cap("0")],
        ),
        (
            "Ctrl+E or S",
            vec![cap("Ctrl"), cap("E"), word("or"), cap("S")],
        ),
        ("W (piano off)", vec![cap("W"), word("piano off")]),
        (
            "Up, Down (Shift: octave)",
            vec![cap("↑"), Part::Gap, cap("↓")],
        ),
    ] {
        assert_eq!(Keys::parse(keys).0, parts, "{keys}");
    }
}

/// Each group stays in one column, and no group covers another one.
#[test]
fn the_columns_have_about_the_same_height() {
    let sizes = Sizes {
        font: FontId::proportional(13.0),
        keys: FontId::proportional(10.0),
        line: 20.0,
        heading: 26.0,
        column: 280.0,
    };
    for columns in 1..=5 {
        let (placed, height) = place_groups(found("Arrangement", ""), columns, &sizes);
        assert_eq!((placed[0].column, placed[0].top), (0, 0.0));
        let all: f32 = (placed.iter())
            .map(|p| sizes.heading + p.lines.len() as f32 * sizes.line + GROUP_GAP)
            .sum();
        assert!(height < all / columns as f32 + 400.0, "{columns}: {height}");
    }
}
