//! The documents for developers name only files and folders that exist.
//!
//! The test reads the texts in backticks. A text is a path if it ends with a file extension
//! of [`EXTENSIONS`], or if it has a slash at its end (a folder). `{a,b}.rs` means `a.rs` and
//! `b.rs`. A text with other signs (`<name>`, `*.rs`, `~/`) is no path.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The documents that the test reads.
const DOCUMENTS: [&str; 4] = [
    "AGENTS.md",
    "docs/architecture.md",
    "docs/mcp.md",
    "docs/development.md",
];

/// The extensions of the files that have to exist.
const EXTENSIONS: [&str; 6] = [".rs", ".toml", ".md", ".sh", ".py", ".yml"];

/// The folders that are not in the repository: local files, builds and other programs.
const LOCAL: [&str; 4] = [".git", ".idea", "Agent", "target"];

/// Local files that the documents name.
const LOCAL_FILES: [&str; 1] = ["dev_plan.md"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Add each file and folder under `folder`, whose path from the root is `name`, with all
/// its short forms: `a/b.rs` is also `b.rs`.
fn add_paths(folder: &Path, name: &str, all: &mut BTreeSet<String>) {
    for entry in fs::read_dir(folder).expect("the folder opens") {
        let entry = entry.expect("the entry opens");
        let file = entry.file_name().to_string_lossy().into_owned();
        if LOCAL.contains(&file.as_str()) {
            continue;
        }
        let path = format!("{name}/{file}");
        for (at, _) in path.match_indices('/') {
            all.insert(path[at + 1..].to_owned());
        }
        if entry.file_type().expect("the entry has a type").is_dir() {
            add_paths(&entry.path(), &path, all);
        }
    }
}

/// Give the paths that `text` means: one for each name in its braces.
fn expanded(text: &str) -> Vec<String> {
    let Some((before, rest)) = text.split_once('{') else {
        return vec![text.to_owned()];
    };
    let Some((names, after)) = rest.split_once('}') else {
        return Vec::new();
    };
    names
        .split(',')
        .flat_map(|name| expanded(&format!("{before}{name}{after}")))
        .collect()
}

/// Tell if the text in backticks is a path that has to exist.
fn is_path(text: &str) -> bool {
    let signs = |c: char| c.is_ascii_alphanumeric() || "_-./{},".contains(c);
    let local = |part: &str| LOCAL.contains(&part) || LOCAL_FILES.contains(&part);
    text.chars().all(signs)
        && !text.split('/').any(local)
        && (text.ends_with('/') || EXTENSIONS.iter().any(|end| text.ends_with(end)))
}

/// Give the paths of `line` that do not exist. `all` has the paths with their short forms.
///
/// In prose a short form can mean a file of any folder. The first cell of a table row is
/// strict after a path from the root: the next path starts at the root or in its folder.
fn wrong_paths(line: &str, all: &BTreeSet<String>, at_root: &dyn Fn(&str) -> bool) -> Vec<String> {
    let first_cell = match line.strip_prefix("| `") {
        Some(rest) => 3 + rest.find('|').unwrap_or(rest.len()),
        None => 0,
    };
    let mut folder: Option<String> = None;
    let mut wrong = Vec::new();
    let mut place = 0;
    for (index, text) in line.split('`').enumerate() {
        let strict = place < first_cell;
        place += text.len() + 1;
        if index % 2 == 0 || !is_path(text) {
            continue;
        }
        for path in expanded(text) {
            let path = path.trim_end_matches('/');
            let near = folder.as_ref().map(|folder| format!("{folder}/{path}"));
            let exists = match near {
                Some(near) if strict => at_root(path) || at_root(&near),
                _ => all.contains(path),
            };
            if !exists {
                wrong.push(text.to_owned());
            }
            if strict && at_root(path) {
                folder = path.rsplit_once('/').map(|(folder, _)| folder.to_owned());
            }
        }
    }
    wrong.dedup();
    wrong
}

#[test]
fn the_documents_name_paths_that_exist() {
    let root = root();
    let mut all = BTreeSet::new();
    add_paths(&root, "", &mut all);
    let at_root = |path: &str| root.join(path).exists();
    let mut wrong = Vec::new();
    for document in DOCUMENTS {
        let text = fs::read_to_string(root.join(document)).expect("the document opens");
        for (number, line) in text.lines().enumerate() {
            for path in wrong_paths(line, &all, &at_root) {
                wrong.push(format!("{document}:{}: `{path}`", number + 1));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "These paths do not exist. Correct the documents:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_check_knows_the_short_forms() {
    let files = ["src/a.rs", "src/a", "src/a/b.rs", "src/a/c.rs", "src/d.rs"];
    let mut all: BTreeSet<String> = files.iter().map(|&f| f.to_owned()).collect();
    all.extend(["a.rs", "b.rs", "a/b.rs", "c.rs", "a/c.rs", "d.rs", "a"].map(str::to_owned));
    let wrong = |line: &str| wrong_paths(line, &all, &|path| files.contains(&path));
    let none: [&str; 0] = [];
    assert_eq!(
        wrong("See `b.rs`, `src/a/{b,c}.rs`, `a/` and `Vec<f32>`."),
        none
    );
    assert_eq!(
        wrong("`version_<number>.rs`, `target/x/`, `a::b`, `1/16`"),
        none
    );
    assert_eq!(
        wrong("See `src/a/{b,e}.rs` and `x/`."),
        ["src/a/{b,e}.rs", "x/"]
    );
    assert_eq!(
        wrong("| `src/a.rs`, `a/{b,c}.rs`, `d.rs` | Text, `b.rs` |"),
        none
    );
    assert_eq!(
        wrong("| `src/a.rs`, `b.rs` | Text, `e.rs` |"),
        ["b.rs", "e.rs"]
    );
}
