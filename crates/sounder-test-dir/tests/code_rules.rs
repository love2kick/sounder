//! The rules for the structure of the code: the size of a file, the size of a function and
//! the direction of the dependencies ("Structure of the code" in `AGENTS.md`).
//!
//! The tests read the source files of all crates. They need no build of the program:
//! `cargo test -p sounder-test-dir --test code_rules`.
//!
//! A line of code is a line with a part of the program: empty lines, comments and doc
//! comments do not count.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};

/// The most lines of code in a file, without its tests.
const FILE_LIMIT: usize = 800;

/// The most lines of code of the tests in a file.
const TEST_LIMIT: usize = 1000;

/// The lines that a file of a list can lose before its number must follow.
const SLACK: usize = 50;

/// The most lines of code in a function that is not a test.
const FUNCTION_LIMIT: usize = 150;

/// The number of functions over [`FUNCTION_LIMIT`]. It only gets smaller.
const LONG_FUNCTIONS: usize = 53;

/// The reason of a file that waits for its split.
const TO_SPLIT: &str = "not split yet";

/// The reason of a file with data only.
const TABLE: &str = "one table of presets, no logic";

/// The files over [`FILE_LIMIT`]: path, lines of code, reason. A number only gets smaller.
const LARGE_FILES: &[(&str, usize, &str)] = &[
    ("crates/sounder-dsp/src/drums.rs", 825, TO_SPLIT),
    (
        "crates/sounder-dsp/src/effects/distortion.rs",
        1101,
        TO_SPLIT,
    ),
    ("crates/sounder-dsp/src/synth2.rs", 2966, TO_SPLIT),
    ("crates/sounder-engine/src/devices.rs", 869, TO_SPLIT),
    ("crates/sounder-engine/src/engine.rs", 1401, TO_SPLIT),
    ("crates/sounder-engine/src/graph.rs", 3003, TO_SPLIT),
    ("crates/sounder-engine/src/session.rs", 1137, TO_SPLIT),
    ("crates/sounder-fm6/src/lib.rs", 1004, TO_SPLIT),
    ("crates/sounder-model/src/project.rs", 1931, TO_SPLIT),
    ("crates/sounder-model/src/project_file.rs", 1037, TO_SPLIT),
    ("crates/sounder-mono/src/lib.rs", 1103, TO_SPLIT),
    ("crates/sounder-patch/src/runtime/modules.rs", 931, TO_SPLIT),
    ("crates/sounder-plugin/src/host.rs", 1612, TO_SPLIT),
    ("crates/sounder-plugin/src/isolation.rs", 1031, TO_SPLIT),
    ("crates/sounder-supernova/src/lib.rs", 1813, TO_SPLIT),
    ("crates/sounder-workstation/src/lib.rs", 1022, TO_SPLIT),
    ("src/console.rs", 3397, TO_SPLIT),
    ("src/console_app.rs", 2370, TO_SPLIT),
    ("src/controller/mixing.rs", 1464, TO_SPLIT),
    ("src/controller/mod.rs", 1782, TO_SPLIT),
    ("src/controller/project.rs", 1066, TO_SPLIT),
    ("src/controller/timeline.rs", 1408, TO_SPLIT),
    ("src/gui/actions.rs", 1405, TO_SPLIT),
    ("src/gui/arrangement.rs", 4138, TO_SPLIT),
    ("src/gui/browser.rs", 1425, TO_SPLIT),
    ("src/gui/clip_editor.rs", 3251, TO_SPLIT),
    ("src/gui/delay_panel.rs", 914, TO_SPLIT),
    ("src/gui/devices.rs", 1221, TO_SPLIT),
    ("src/gui/distortion_panel.rs", 981, TO_SPLIT),
    ("src/gui/drums.rs", 1962, TO_SPLIT),
    ("src/gui/menus.rs", 1078, TO_SPLIT),
    ("src/gui/mixer.rs", 801, TO_SPLIT),
    ("src/gui/mod.rs", 5192, TO_SPLIT),
    ("src/gui/mod_kit.rs", 874, TO_SPLIT),
    ("src/gui/params.rs", 1418, TO_SPLIT),
    ("src/gui/patch_editor.rs", 1687, TO_SPLIT),
    ("src/gui/reverb_panel.rs", 851, TO_SPLIT),
    ("src/gui/session.rs", 2395, TO_SPLIT),
    ("src/gui/settings.rs", 1077, TO_SPLIT),
    ("src/gui/shortcuts.rs", 1178, TO_SPLIT),
    ("src/gui/sound_chooser.rs", 851, TO_SPLIT),
    ("src/gui/synth_panel.rs", 994, TO_SPLIT),
    ("src/gui/synth_ui.rs", 1218, TO_SPLIT),
    ("src/mcp/agent.rs", 2734, TO_SPLIT),
    ("src/mcp/checks.rs", 1281, TO_SPLIT),
    ("src/mcp/ears.rs", 942, TO_SPLIT),
    ("src/mcp/hearing.rs", 1305, TO_SPLIT),
    ("src/mcp/profile.rs", 1172, TO_SPLIT),
    ("src/mcp/synth.rs", 1788, TO_SPLIT),
    ("src/mcp/tools.rs", 1404, TO_SPLIT),
    ("src/project_io.rs", 1474, TO_SPLIT),
    ("src/views.rs", 864, TO_SPLIT),
];

/// The files whose tests are over [`TEST_LIMIT`]: path, lines of code of the tests, reason.
/// A number only gets smaller.
const LARGE_TESTS: &[(&str, usize, &str)] = &[
    ("crates/sounder-dsp/src/synth2/tests.rs", 1298, TO_SPLIT),
    ("crates/sounder-engine/src/engine.rs", 1995, TO_SPLIT),
    ("crates/sounder-engine/src/graph.rs", 1133, TO_SPLIT),
    (
        "crates/sounder-engine/tests/realtime_safety.rs",
        1744,
        TO_SPLIT,
    ),
    ("crates/sounder-model/src/project_file.rs", 2346, TO_SPLIT),
    ("src/console.rs", 1594, TO_SPLIT),
    ("src/factory_presets.rs", 3012, TO_SPLIT),
    ("src/factory_presets/synth2.rs", 1343, TABLE),
    ("src/gui/window_tests.rs", 6807, TO_SPLIT),
    ("src/mcp/agent.rs", 2370, TO_SPLIT),
    ("tests/mcp.rs", 1617, TO_SPLIT),
];

/// The layers of the program (`src/`), from the lowest. A module uses its own layer and the
/// layers below it. A module that is not here is in the lowest layer.
const LAYERS: [&[&str]; 4] = [
    &["controller"],
    &["console", "console_app", "mcp", "views"],
    &["gui"],
    &["main"],
];

/// The uses of a higher layer that wait for a repair: (module, used module). The list only
/// gets shorter.
const WRONG_WAY: &[(&str, &str)] = &[
    ("browser", "controller"),
    ("importer", "controller"),
    ("settings", "controller"),
];

/// What a source file holds.
#[derive(Default)]
struct Source {
    /// The lines of code of the program.
    code: BTreeSet<usize>,
    /// The lines of code of the tests.
    tests: BTreeSet<usize>,
    /// The functions that are not tests: name, first and last line.
    functions: Vec<(String, usize, usize)>,
    /// The modules after `crate::` outside the tests.
    uses: BTreeSet<String>,
    /// The modules in their own files that only the tests have: `#[cfg(test)] mod name;`.
    test_modules: Vec<String>,
}

impl Source {
    /// Read the text of a Rust file. `test` tells that the full file is a test.
    fn read(text: &str, test: bool) -> Self {
        let mut source = Self::default();
        let stream: TokenStream = text.parse().expect("the file is Rust code");
        source.walk(stream, test);
        source
    }

    /// Add the tokens of `stream`. In a test, all lines are lines of tests.
    fn walk(&mut self, stream: TokenStream, test: bool) {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        // The token after the test item that the loop is in.
        let mut test_end = 0;
        let mut index = 0;
        while index < tokens.len() {
            if let Some((attribute, next)) = attribute_at(&tokens, index) {
                if is_doc(&attribute) {
                    index = next;
                    continue;
                }
                if is_test(&attribute) {
                    test_end = test_end.max(item_end(&tokens, next));
                    self.note_test_module(&tokens[next..test_end]);
                }
            }
            let test = test || index < test_end;
            if !test {
                self.note_function(&tokens[index..]);
                self.note_use(&tokens[index..]);
            }
            let lines = if test {
                &mut self.tests
            } else {
                &mut self.code
            };
            match &tokens[index] {
                TokenTree::Group(group) => {
                    lines.insert(group.span_open().start().line);
                    lines.insert(group.span_close().end().line);
                    self.walk(group.stream(), test);
                }
                // A text can have more than one line.
                token => lines.extend(token.span().start().line..=token.span().end().line),
            }
            index += 1;
        }
    }

    /// Keep the name of a test module without a body.
    fn note_test_module(&mut self, item: &[TokenTree]) {
        if let [.., TokenTree::Ident(word), TokenTree::Ident(name), end] = item
            && word == "mod"
            && is_punct(end, ';')
        {
            self.test_modules.push(name.to_string());
        }
    }

    /// Keep the function that starts at the first token. A type `fn(…)` has no name.
    fn note_function(&mut self, tokens: &[TokenTree]) {
        let [TokenTree::Ident(word), TokenTree::Ident(name), rest @ ..] = tokens else {
            return;
        };
        if word != "fn" {
            return;
        }
        let body = rest
            .iter()
            .find(|token| is_brace(token) || is_punct(token, ';'));
        if let Some(TokenTree::Group(body)) = body {
            let (from, to) = (word.span().start().line, body.span_close().end().line);
            self.functions.push((name.to_string(), from, to));
        }
    }

    /// Keep the modules of a path `crate::name` or `crate::{name, name::…}`.
    fn note_use(&mut self, tokens: &[TokenTree]) {
        let [TokenTree::Ident(word), first, second, after, ..] = tokens else {
            return;
        };
        if word != "crate" || !is_punct(first, ':') || !is_punct(second, ':') {
            return;
        }
        match after {
            TokenTree::Ident(name) => {
                self.uses.insert(name.to_string());
            }
            TokenTree::Group(group) => {
                let mut starts = true;
                for token in group.stream() {
                    if let (true, TokenTree::Ident(name)) = (starts, &token) {
                        self.uses.insert(name.to_string());
                    }
                    starts = is_punct(&token, ',');
                }
            }
            _ => {}
        }
    }

    /// Give each function with its first line and its lines of code.
    fn function_sizes(&self) -> impl Iterator<Item = (&str, usize, usize)> {
        self.functions
            .iter()
            .map(|(name, from, to)| (name.as_str(), *from, self.code.range(from..=to).count()))
    }
}

/// Tell if `token` is the sign `sign`.
fn is_punct(token: &TokenTree, sign: char) -> bool {
    matches!(token, TokenTree::Punct(punct) if punct.as_char() == sign)
}

/// Tell if `token` is a part in braces.
fn is_brace(token: &TokenTree) -> bool {
    matches!(token, TokenTree::Group(group) if group.delimiter() == Delimiter::Brace)
}

/// Give the content of the attribute at `index` and the index of the token after it.
fn attribute_at(tokens: &[TokenTree], index: usize) -> Option<(Vec<TokenTree>, usize)> {
    if !is_punct(tokens.get(index)?, '#') {
        return None;
    }
    let inner = is_punct(tokens.get(index + 1)?, '!');
    let place = index + 1 + usize::from(inner);
    match tokens.get(place)? {
        TokenTree::Group(group) if group.delimiter() == Delimiter::Bracket => {
            Some((group.stream().into_iter().collect(), place + 1))
        }
        _ => None,
    }
}

/// Tell if an attribute is a doc comment.
fn is_doc(attribute: &[TokenTree]) -> bool {
    matches!(attribute, [TokenTree::Ident(name), sign, _] if name == "doc" && is_punct(sign, '='))
}

/// Tell if an attribute marks a test: `#[test]`, `#[cfg(test)]`, `#[cfg(all(test, unix))]`.
fn is_test(attribute: &[TokenTree]) -> bool {
    match attribute {
        [TokenTree::Ident(name)] => name == "test",
        [TokenTree::Ident(name), TokenTree::Group(group)] if name == "cfg" => {
            let text = group.stream().to_string();
            let words: Vec<_> = text.split(|c: char| !c.is_alphanumeric()).collect();
            // The program has the items of `any(windows, test)` and `not(test)` too.
            words.contains(&"test") && !words.contains(&"any") && !words.contains(&"not")
        }
        _ => false,
    }
}

/// Give the index of the token after the item at `index`: a function, a module, a field, an
/// arm or a statement.
fn item_end(tokens: &[TokenTree], mut index: usize) -> usize {
    const ITEMS: [&str; 13] = [
        "async", "const", "enum", "extern", "fn", "impl", "mod", "static", "struct", "trait",
        "type", "unsafe", "use",
    ];
    while let Some((_, next)) = attribute_at(tokens, index) {
        index = next;
    }
    let mut words = tokens[index..].iter().filter_map(|token| match token {
        TokenTree::Ident(word) => Some(word.to_string()),
        _ => None,
    });
    let is_item = words
        .find(|word| word != "pub")
        .is_some_and(|word| ITEMS.contains(&word.as_str()));
    // A comma ends a field and an arm. In an item it can be between two type parameters.
    let end = tokens[index..].iter().position(|token| {
        is_brace(token) || is_punct(token, ';') || !is_item && is_punct(token, ',')
    });
    end.map_or(tokens.len(), |end| index + end + 1)
}

/// Tell if the full file `name` is a test, a benchmark or an example.
fn is_test_file(name: &str) -> bool {
    name.starts_with("crates/sounder-test-")
        || name.ends_with("tests.rs")
        || name.split('/').any(|part| {
            ["tests", "benches", "examples"].contains(&part) || part.ends_with("_tests")
        })
}

/// Give the folder of the workspace.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Give the path of the module `name` of a file, without `.rs`.
fn module_path(file: &str, name: &str) -> String {
    let path = file.strip_suffix(".rs").unwrap_or(file);
    let folder = ["/main", "/lib", "/mod"]
        .iter()
        .find_map(|end| path.strip_suffix(end))
        .unwrap_or(path);
    format!("{folder}/{name}")
}

/// Read each Rust file of the workspace: the path from its root, and the content.
fn sources() -> BTreeMap<String, Source> {
    let texts = texts();
    let mut files = BTreeMap::new();
    let mut test_modules = Vec::new();
    for (name, text) in &texts {
        let source = Source::read(text, is_test_file(name));
        let modules = source.test_modules.iter();
        test_modules.extend(modules.map(|module| module_path(name, module)));
        files.insert(name.clone(), source);
    }
    for (name, source) in &mut files {
        let is_test = |module: &String| {
            let rest = name.strip_prefix(module.as_str());
            rest.is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
        };
        if test_modules.iter().any(is_test) {
            *source = Source::read(&texts[name], true);
        }
    }
    files
}

/// Give the text of each Rust file of the workspace by its path.
fn texts() -> BTreeMap<String, String> {
    let root = root();
    let mut files = BTreeMap::new();
    let mut folders = ["src", "tests", "crates"].map(|f| root.join(f)).to_vec();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("the folder reads") {
            let path = entry.expect("the folder entry reads").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy();
                let name = name.replace('\\', "/");
                let text = fs::read_to_string(&path).expect("the source file reads");
                files.insert(name, text);
            }
        }
    }
    files
}

/// Compare the sizes of the files with `limit` and with the files of `list` (its content is
/// `known`). Give what a developer must do.
fn check_sizes(
    sizes: &BTreeMap<&str, usize>,
    limit: usize,
    list: &str,
    known: &[(&str, usize, &str)],
) -> Vec<String> {
    let mut found = Vec::new();
    for (&name, &size) in sizes {
        let old = known.iter().find(|(file, ..)| *file == name).map(|k| k.1);
        match old {
            None if size > limit => found.push(format!(
                "{name} has {size} lines of code, the limit is {limit}: move a part with one \
                 responsibility into its own module."
            )),
            None => {}
            Some(_) if size <= limit => found.push(format!(
                "{name} has {size} lines of code now: remove it from {list}."
            )),
            Some(old) if size > old => found.push(format!(
                "{name} grew from {old} to {size} lines of code. It is over the limit of {limit} \
                 and can only get shorter: put the new code into its own module."
            )),
            Some(old) if size + SLACK < old => found.push(format!(
                "{name} has only {size} lines of code now: write {size} for {old} in {list}."
            )),
            Some(_) => {}
        }
    }
    let gone = known.iter().filter(|(file, ..)| !sizes.contains_key(file));
    found.extend(gone.map(|(file, ..)| format!("{file} is gone: remove it from {list}.")));
    found
}

/// Give the layer of a module of the program: 0 is the lowest.
fn layer(module: &str) -> usize {
    let place = LAYERS.iter().position(|layer| layer.contains(&module));
    place.map_or(0, |place| place + 1)
}

#[test]
fn files_stay_under_the_limit() {
    let files = sources();
    let code = files.iter().map(|(name, s)| (name.as_str(), s.code.len()));
    let tests = files.iter().map(|(name, s)| (name.as_str(), s.tests.len()));
    let mut found = check_sizes(&code.collect(), FILE_LIMIT, "LARGE_FILES", LARGE_FILES);
    let tests = check_sizes(&tests.collect(), TEST_LIMIT, "LARGE_TESTS", LARGE_TESTS);
    found.extend(tests.into_iter().map(|text| format!("Tests: {text}")));
    assert!(
        found.is_empty(),
        "the size of the files (the lists are in {}):\n{}",
        file!(),
        found.join("\n")
    );
}

#[test]
fn no_new_long_functions() {
    let files = sources();
    let mut long = Vec::new();
    for (file, source) in &files {
        for (name, line, size) in source.function_sizes() {
            if size > FUNCTION_LIMIT {
                long.push((size, format!("{size} lines: {name} ({file}:{line})")));
            }
        }
    }
    long.sort();
    let list: Vec<_> = long.iter().map(|(_, text)| text.as_str()).collect();
    assert!(
        long.len() <= LONG_FUNCTIONS,
        "{} functions have more than {FUNCTION_LIMIT} lines of code, before there were \
         {LONG_FUNCTIONS}. Split the new one into steps with names:\n{}",
        long.len(),
        list.join("\n")
    );
    assert_eq!(
        long.len(),
        LONG_FUNCTIONS,
        "there are fewer long functions now: lower LONG_FUNCTIONS in {}",
        file!()
    );
}

#[test]
fn modules_of_the_program_use_only_lower_layers() {
    let mut wrong = BTreeMap::new();
    for (file, source) in &sources() {
        let Some(path) = file.strip_prefix("src/") else {
            continue;
        };
        let module = path.split(['/', '.']).next().unwrap();
        for used in &source.uses {
            if layer(used) > layer(module) {
                wrong.insert((module.to_owned(), used.clone()), file.clone());
            }
        }
    }
    let new: Vec<_> = wrong
        .iter()
        .filter(|((from, to), _)| !WRONG_WAY.contains(&(from.as_str(), to.as_str())))
        .collect();
    assert!(
        new.is_empty(),
        "a module uses a higher layer (all other modules are below {LAYERS:?}). Move the shared \
         type down, or give the value as an argument: {new:#?}"
    );
    assert_eq!(
        wrong.len(),
        WRONG_WAY.len(),
        "remove the repaired pairs from WRONG_WAY in {}",
        file!()
    );
}

/// Only the program and the shared widgets draw.
#[test]
fn only_the_program_uses_the_window_crates() {
    let mut found = Vec::new();
    for entry in fs::read_dir(root().join("crates")).unwrap() {
        let folder = entry.unwrap().path();
        let manifest = fs::read_to_string(folder.join("Cargo.toml")).unwrap();
        for line in manifest.lines() {
            let name = line.split(['.', '=', ' ']).next().unwrap();
            if ["sounder-ui", "egui", "eframe"].contains(&name) && !folder.ends_with("sounder-ui") {
                found.push(format!("{}: {name}", folder.display()));
            }
        }
    }
    assert!(found.is_empty(), "a library crate draws: {found:#?}");
}

#[test]
fn the_reader_separates_code_tests_and_comments() {
    let text = r#"//! A file.

use crate::{gui::View, mcp};

/// A type.
struct Size {
    /// A field.
    width: u32, // a comment
    #[cfg(test)]
    seen: Vec<u32>,
    height: u32,
}

/* A long
comment { */
fn area(f: fn(u32) -> u32) -> &'static str {
    // Not code.
    "a text {
    with two lines"
}

#[cfg(not(test))]
fn real() {}

#[cfg(all(test, unix))]
mod tests {
    use crate::controller;

    fn helper<A, B>() {}
}

#[cfg(test)]
pub(crate) mod more;

#[cfg(any(windows, test))]
mod windows;
"#;
    let source = Source::read(text, false);
    let code = [3, 6, 8, 11, 12, 16, 18, 19, 20, 22, 23, 35, 36];
    assert_eq!(Vec::from_iter(source.code), code);
    let tests = [9, 10, 25, 26, 27, 29, 30, 32, 33];
    assert_eq!(Vec::from_iter(source.tests), tests);
    let functions = [("area".to_owned(), 16, 20), ("real".to_owned(), 23, 23)];
    assert_eq!(source.functions, functions);
    assert_eq!(Vec::from_iter(source.uses), ["gui", "mcp"]);
    assert_eq!(source.test_modules, ["more"]);
    assert_eq!(module_path("src/main.rs", "more"), "src/more");
    assert_eq!(module_path("src/gui/a.rs", "more"), "src/gui/a/more");
    assert!(Source::read(text, true).code.is_empty());
}

#[test]
fn the_check_tells_what_to_do() {
    let known = [("a.rs", 900, TO_SPLIT), ("b.rs", 900, TO_SPLIT)];
    let check = |sizes: &[(&'static str, usize)]| {
        check_sizes(&sizes.iter().copied().collect(), 800, "LIST", &known).join("\n")
    };
    assert_eq!(check(&[("a.rs", 900), ("b.rs", 850), ("c.rs", 800)]), "");
    assert!(check(&[("a.rs", 901), ("b.rs", 900)]).contains("a.rs grew from 900 to 901"));
    assert!(check(&[("a.rs", 849), ("b.rs", 900)]).contains("write 849 for 900 in LIST"));
    assert!(check(&[("a.rs", 800), ("b.rs", 900)]).contains("remove it from LIST"));
    assert!(check(&[("a.rs", 900)]).contains("b.rs is gone"));
    let new = check(&[("a.rs", 900), ("b.rs", 900), ("c.rs", 801)]);
    assert!(new.contains("c.rs has 801 lines of code, the limit is 800"));
}
