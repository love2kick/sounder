//! Each command with a file states it for agents: the answer of `access` follows from the
//! fields of the command.

/// The types of the fields with a file or a folder.
const PATH_TYPES: [&str; 3] = ["PathBuf", "ExportRequest", "PatchSource"];

/// The commands with a text that is no path. The names of presets and templates are here too:
/// the controller makes the file name, and it refuses or replaces `/` and `\`.
const TEXTS: &[&str] = &[
    "Automation::AutoPoint",
    "Browser::AddCandidate",
    "Browser::Browse",
    "Device::FxParam",
    "Instrument::Param",
    "Learn::MapKey",
    "Learn::PressKey",
    "Learn::UnmapKey",
    "Mixer::AddReturn",
    "Mod::Add",
    "Mod::Modulator",
    "Patch::Add",
    "Patch::Code",
    "Patch::Connect",
    "Patch::Disconnect",
    "Patch::Knob",
    "Patch::Name",
    "Patch::Set",
    "Plugin::AddPlugin",
    "Plugin::PluginTrack",
    "Plugin::SavePreset",
    "Project::KeepVersion",
    "Project::OpenVersion",
    "Project::SaveTemplate",
    "Project::SaveTrackPreset",
    "Rack::ChainPlugin",
    "Scene::AddScene",
    "Scene::RenameScene",
    "Song::AddLocator",
    "Song::RenameLocator",
    "TextNote::AddTextNote",
    "Track::Rename",
    "Wavetable::Factory",
];

/// A command from the source: its enum, its name and its fields.
struct Variant {
    name: String,
    fields: String,
}

/// Give the variants of an enum from the text between its braces.
fn variants(body: &str) -> Vec<Variant> {
    let code: String = body
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect();
    let (mut depth, mut start, mut list) = (0, 0, Vec::new());
    for (at, c) in code.char_indices() {
        match c {
            '(' | '{' | '<' | '[' => depth += 1,
            ')' | '}' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                let text = code[start..at].trim();
                let end = text.find(['(', ' ', '{']).unwrap_or(text.len());
                list.push(Variant {
                    name: text[..end].to_owned(),
                    fields: text[end..].to_owned(),
                });
                start = at + 1;
            }
            _ => {}
        }
    }
    list
}

/// Give the result of the arm of `name` in the text of `access`.
fn arm<'a>(access: &'a str, name: &str) -> &'a str {
    let pattern = format!("Self::{name}");
    let at = access
        .match_indices(&pattern)
        .map(|(at, _)| at + pattern.len())
        .find(|end| !access[*end..].starts_with(|c: char| c.is_alphanumeric()))
        .unwrap_or_else(|| panic!("`access` does not name {name}"));
    let rest = &access[at..];
    let result = &rest[rest.find("=>").expect("an arm")..];
    &result[..result.find("Self::").unwrap_or(result.len())]
}

/// Give the text from `start` to `end` in `source`.
fn part<'a>(source: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &source[source.find(start)? + start.len()..];
    Some(&rest[..rest.find(end)?])
}

#[test]
fn each_command_with_a_file_states_its_paths() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/console");
    let (mut paths, mut texts) = (0, Vec::new());
    for entry in std::fs::read_dir(folder).unwrap() {
        let file = entry.unwrap().path();
        if file.is_dir() {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        for (at, _) in source.match_indices("Command {\n") {
            let head = &source[source[..at].rfind('\n').unwrap_or(0)..at];
            let Some(name) = head.trim().strip_prefix("pub enum ") else {
                continue;
            };
            let body = part(&source[at..], "{\n", "\n}\n").expect("the end of the enum");
            // Without `access`, the parent gives `Access::Free` for all commands of the enum.
            let access = part(&source, "fn access(&mut self)", "\n    }\n");
            for variant in variants(body) {
                let has = |word: &str| {
                    variant
                        .fields
                        .split(|c: char| !c.is_alphanumeric())
                        .any(|w| w == word)
                };
                let id = format!("{name}::{}", variant.name);
                let result = access.map_or("", |access| arm(access, &variant.name));
                if PATH_TYPES.iter().any(|word| has(word)) {
                    paths += 1;
                    assert!(result.contains("Access::Paths"), "{id}: state the path");
                }
                if has("BrowserFolders") {
                    assert!(
                        result.contains("Access::Browser"),
                        "{id}: state the browser"
                    );
                }
                if has("String") {
                    texts.push(id);
                }
            }
        }
    }
    assert!(
        paths >= 20,
        "the test found only {paths} commands with a path"
    );
    texts.sort();
    // A new text: put it into the list, or give it the type `PathBuf` if it names a file.
    assert_eq!(texts, TEXTS);
}
