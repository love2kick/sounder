//! The check that the journal has each public edit method of [`Controller`].
//!
//! [`Controller`]: crate::controller::Controller

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The methods without an entry in the journal, with the reason.
const NOT_IN_THE_JOURNAL: &[(&str, &str)] = &[
    ("answer_open_elsewhere", "another project, no edit"),
    ("autosave_now", "writes files, no edit"),
    ("collect_and_save", "writes files, no edit"),
    ("export_task", "writes files, no edit"),
    ("import_sysex", "writes presets into the folder of the user"),
    ("import_vstpreset", "needs a VST3 plugin"),
    ("name_version", "writes a version, no edit"),
    ("new_default_project", "another project, no edit"),
    ("new_from_template", "another project, no edit"),
    ("new_project", "another project, no edit"),
    ("open_project", "another project, no edit"),
    ("open_template", "another project, no edit"),
    ("open_version", "another project, no edit"),
    ("pack_source", "gives a copy of the project, no edit"),
    ("pack_task", "writes files, no edit"),
    ("recover", "another project, no edit"),
    ("relink", "corrects paths, no undo step"),
    ("save_preset", "writes a preset into the folder of the user"),
    ("save_project", "writes files, no edit"),
    ("save_template", "writes files, no edit"),
    (
        "save_track_preset",
        "writes a preset into the folder of the user",
    ),
    ("scan_plugins_now", "changes the plugin catalog, no edit"),
    ("set_block_size", "starts the audio output again"),
    ("set_output_request", "starts the audio output again"),
    ("set_realtime", "starts the audio output again"),
    ("set_threads", "starts the audio output again"),
    ("shutdown", "stops the program, no edit"),
    ("start_export", "writes files, no edit"),
    ("start_pack", "writes files, no edit"),
    ("stop_all_sound", "starts the audio output again"),
    ("tick", "each part has its own tests"),
    ("wait_for_imports", "runs after each edit of the journal"),
];

/// A method of the controller.
#[derive(Default)]
struct Method {
    public: bool,
    /// The names after `self.` and before `(`.
    calls: BTreeSet<String>,
}

/// Give the text of the Rust files in `folder` for that `wanted` is true.
fn texts(folder: &Path, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let mut texts = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path: PathBuf = entry.unwrap().path();
            let name = path.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                folders.push(path);
            } else if name.ends_with(".rs") && wanted(&name) {
                texts.push(fs::read_to_string(path).unwrap());
            }
        }
    }
    texts
}

/// Give the names that stand between `before` and `(` in `text`.
fn names<'a>(text: &'a str, before: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(before).skip(1).filter_map(|rest| {
        let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_')?;
        rest[end..].starts_with('(').then_some(&rest[..end])
    })
}

/// Give the methods of the controller by their names. A method starts with its `fn` line and
/// ends before the next one.
fn methods() -> BTreeMap<String, Method> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/controller");
    let mut methods: BTreeMap<String, Method> = BTreeMap::new();
    for text in texts(&folder, |name| !name.contains("tests")) {
        let text = text.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
        for part in text.split("\nimpl Controller {").skip(1) {
            let block = part.split("\n}\n").next().unwrap();
            let mut starts: Vec<usize> = block.match_indices("fn ").map(|(at, _)| at).collect();
            starts.retain(|&at| {
                let line = block[..at].rsplit('\n').next().unwrap();
                let line = line.trim_end_matches("pub(in crate::controller) ");
                ["    ", "    pub ", "    pub(super) ", "    pub(crate) "].contains(&line)
            });
            starts.push(block.len());
            for pair in starts.windows(2) {
                let body = &block[pair[0]..pair[1]];
                let name = body[3..].split(['(', '<']).next().unwrap();
                let method = methods.entry(name.to_owned()).or_default();
                method.public |= block[..pair[0]].ends_with("    pub ");
                let calls = names(body, "self.").chain(names(body, "|c| c."));
                method.calls.extend(calls.map(str::to_owned));
            }
        }
    }
    methods
}

/// Give the public methods that make an undo step, themselves or in a method that they call.
fn edit_methods() -> BTreeSet<String> {
    let methods = methods();
    let mut found = BTreeSet::from(["checkpoint".to_owned()]);
    loop {
        let calls_one = |method: &Method| method.calls.iter().any(|call| found.contains(call));
        let new = methods.iter().filter(|(_, method)| calls_one(method));
        let new: Vec<_> = new.map(|(name, _)| name.clone()).collect();
        let size = found.len();
        found.extend(new);
        if found.len() == size {
            break;
        }
    }
    found.retain(|name| methods.get(name).is_some_and(|method| method.public));
    found
}

#[test]
fn the_journal_has_each_edit_method() {
    let edits = edit_methods();
    assert!(edits.len() > 250, "the search finds the methods: {edits:?}");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/controller/journal_tests");
    let journal = texts(&folder, |name| !name.ends_with("coverage.rs")).concat();
    let used: BTreeSet<&str> = names(&journal, ".").collect();
    let known = |name: &str| NOT_IN_THE_JOURNAL.iter().any(|(known, _)| *known == name);
    let missing: Vec<_> = edits
        .iter()
        .filter(|name| !used.contains(name.as_str()) && !known(name))
        .collect();
    assert!(
        missing.is_empty(),
        "add an entry for these edit methods to src/controller/journal_tests: {missing:#?}"
    );
    for (name, _) in NOT_IN_THE_JOURNAL {
        assert!(
            edits.contains(*name),
            "remove {name} from NOT_IN_THE_JOURNAL"
        );
    }
}
