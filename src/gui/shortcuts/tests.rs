use super::command::{keys_on, table_keys};
use super::local::ViewKeys;
use super::*;
use crate::gui::ui_driver::parse_key;

#[test]
fn no_two_bindings_have_the_same_keys() {
    for (index, a) in GLOBAL.iter().enumerate() {
        for b in &GLOBAL[index + 1..] {
            assert!(
                a.key != b.key || a.modifiers != b.modifiers,
                "{} and {} have the same keys",
                a.keys,
                b.keys
            );
        }
    }
}

#[test]
fn the_interface_size_keys_have_one_binding_each() {
    let interface = [
        Shortcut::InterfaceLarger,
        Shortcut::InterfaceSmaller,
        Shortcut::InterfaceReset,
    ];
    for binding in GLOBAL.iter().filter(|b| interface.contains(&b.action)) {
        let same: Vec<_> = GLOBAL
            .iter()
            .filter(|b| b.key == binding.key && b.modifiers == binding.modifiers)
            .map(|b| b.action)
            .collect();
        assert_eq!(same, [binding.action], "{}", binding.keys);
    }
}

#[test]
fn plain_keys_do_not_conflict_with_the_piano() {
    // The piano uses letters without modifiers.
    for binding in GLOBAL.iter().filter(|b| b.modifiers == NONE) {
        let name = binding.key.name();
        assert!(
            !(name.len() == 1 && name.chars().all(|c| c.is_ascii_alphabetic())),
            "{} is a piano key",
            binding.keys
        );
    }
}

#[test]
fn longer_shortcuts_come_before_shorter_ones() {
    // `consume_shortcut` matches Ctrl+Z also for Ctrl+Shift+Z: the longer one must come first.
    for (index, a) in GLOBAL.iter().enumerate() {
        for b in &GLOBAL[index + 1..] {
            let shorter_first =
                a.key == b.key && b.modifiers.contains(a.modifiers) && b.modifiers != a.modifiers;
            assert!(!shorter_first, "{} must come after {}", a.keys, b.keys);
        }
    }
}

/// Phase 195: the desktops Cinnamon and GNOME take these keys, and the window never
/// gets them.
#[test]
fn no_shortcut_has_keys_of_the_desktop() {
    const FUNCTIONS: [&str; 12] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    ];
    const KEYS: [&str; 11] = [
        "Left", "Right", "Up", "Down", "L", "T", "D", "Delete", "End", "Esc", "Tab",
    ];
    let mut taken: Vec<String> = ["Escape", "F1", "F2", "F4"]
        .iter()
        .map(|key| format!("Alt+{key}"))
        .collect();
    for key in KEYS.iter().chain(&FUNCTIONS) {
        taken.push(format!("Ctrl+Alt+{key}"));
        taken.push(format!("Ctrl+Alt+Shift+{key}"));
    }
    for binding in GLOBAL {
        let mut name = String::new();
        for (held, part) in [
            (binding.modifiers.command, "Ctrl+"),
            (binding.modifiers.alt, "Alt+"),
            (binding.modifiers.shift, "Shift+"),
        ] {
            name.push_str(if held { part } else { "" });
        }
        let key = binding.key.name();
        name.push_str(if key == "Escape" { "Esc" } else { key });
        assert!(!taken.contains(&name), "{} belongs to the desktop", name);
    }
    // The texts of the keys in the views name none of them.
    for ViewKeys {
        place, keys, text, ..
    } in local()
    {
        for word in format!("{keys} {text}").split([' ', ',', '(', ')', ':', '.']) {
            assert!(!taken.iter().any(|t| t == word), "{place}: {word}");
        }
    }
}

#[test]
fn every_action_has_a_shortcut() {
    let all = [
        Shortcut::PlayStop,
        Shortcut::JumpBack,
        Shortcut::ToStart,
        Shortcut::Record,
        Shortcut::AutomationWrite,
        Shortcut::Metronome,
        Shortcut::Loop,
        Shortcut::LoopThis,
        Shortcut::NextView,
        Shortcut::NextTab,
        Shortcut::PreviousTab,
        Shortcut::Tab(1),
        Shortcut::Tab(5),
        Shortcut::Tab(9),
        Shortcut::CloseTab,
        Shortcut::ClipEditor,
        Shortcut::DevicesTab,
        Shortcut::NextDetailTab,
        Shortcut::DetailArea,
        Shortcut::KeyboardPiano,
        Shortcut::KeysInScale,
        Shortcut::Undo,
        Shortcut::Redo,
        Shortcut::New,
        Shortcut::Open,
        Shortcut::Save,
        Shortcut::SaveAs,
        Shortcut::LoadFiles,
        Shortcut::Export,
        Shortcut::AddAudioTrack,
        Shortcut::AddSynthTrack,
        Shortcut::AddReturn,
        Shortcut::AddScene,
        Shortcut::StopAllClips,
        Shortcut::BackToArrangement,
        Shortcut::ZoomIn,
        Shortcut::ZoomOut,
        Shortcut::NextClip,
        Shortcut::PreviousClip,
        Shortcut::Again,
        Shortcut::AgainNext,
        Shortcut::Browser,
        Shortcut::Search,
        Shortcut::Settings,
        Shortcut::Help,
        Shortcut::InfoView,
        Shortcut::Mappings,
        Shortcut::History,
        Shortcut::ParkNote,
        Shortcut::Notes,
        Shortcut::Dim,
        Shortcut::Mono,
        Shortcut::Reference,
        Shortcut::Palette,
        Shortcut::AgentPanel,
        Shortcut::FullScreen,
        Shortcut::InterfaceLarger,
        Shortcut::InterfaceSmaller,
        Shortcut::InterfaceReset,
    ];
    for action in all {
        assert!(GLOBAL.iter().any(|b| b.action == action), "{action:?}");
    }
}

/// Phase 254: the key text of a shortcut names its real key. The menus show this text.
#[test]
fn the_texts_of_the_global_keys_name_their_keys() {
    for binding in listed() {
        // `Ctrl+4 to Ctrl+8` has the first key of a line for more than one shortcut.
        let keys = binding.keys.split(" to ").next().unwrap();
        let keys = keys.replace("++", "+Plus");
        let parsed = parse_key(&keys).unwrap_or_else(|e| panic!("{keys}: {e}"));
        assert_eq!(parsed, (binding.key, binding.modifiers), "{keys}");
        assert!(!binding.label.is_empty(), "{keys} has no label");
    }
}

/// The mouse gestures that a menu can show in place of keys.
const GESTURES: [&str; 3] = ["Double-click", "Alt+click", "Ctrl+drag"];

/// Phase 254: a function of the views has one line with a real key or a gesture, and each
/// name of a function has a line.
#[test]
fn the_functions_of_the_views_have_real_keys() {
    let lines: Vec<_> = local().filter(|line| line.command.is_some()).collect();
    for line in &lines {
        let same = lines.iter().filter(|other| other.command == line.command);
        assert_eq!(same.count(), 1, "{:?}", line.command);
        assert!(!line.label.is_empty(), "{:?} has no label", line.command);
        let keys = line.keys.trim_end_matches(" (piano off)");
        assert!(
            GESTURES.contains(&keys) || parse_key(keys).is_ok(),
            "{keys} is not a key"
        );
    }
    let source = include_str!("command.rs");
    let start = source.find("pub enum KeyCommand {").unwrap();
    let names = source[start..].lines().skip(1).take_while(|l| *l != "}");
    for name in names.map(str::trim).filter(|l| !l.starts_with("//")) {
        let name = name.trim_end_matches(',');
        let has_line = lines
            .iter()
            .any(|line| line.command.is_some_and(|c| format!("{c:?}") == name));
        assert!(
            has_line || name.starts_with("Global("),
            "{name} has no keys"
        );
    }
}

#[test]
fn a_command_gives_the_keys_of_the_table() {
    assert_eq!(table_keys(Shortcut::Save.into()), "Ctrl+S");
    assert_eq!(table_keys(Shortcut::InterfaceLarger.into()), "Ctrl+Alt+=");
    assert_eq!(table_keys(Shortcut::LineLight.into()), "");
    assert_eq!(table_keys(KeyCommand::DeleteTime), "Ctrl+Delete");
}

#[test]
fn the_texts_have_cmd_on_macos() {
    assert_eq!(keys_on("Ctrl+Shift+S", true), "Cmd+Shift+S");
    assert_eq!(keys_on("Ctrl+C, Ctrl+X", true), "Cmd+C, Cmd+X");
    assert_eq!(keys_on("Alt+4", true), "Alt+4");
    assert_eq!(keys_on("Ctrl+Shift+S", false), "Ctrl+Shift+S");
}
