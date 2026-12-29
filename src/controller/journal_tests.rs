//! The journal of the edits: what each public edit method of [`Controller`] does to a small
//! project and to the engine.
//!
//! `journal.txt` keeps for each edit its answer, its undo steps, a hash of the project after the
//! edit, after undo and after redo, and what the engine got: the commands and the number of new
//! render graphs. An edit that makes a new graph can give a CPU spike, so a new "graph" in the
//! journal needs a reason. After a planned change, write the journal again with
//! `SOUNDER_UPDATE_SNAPSHOT=1 cargo test edits_do_what_the_journal_tells`.

use std::fmt::{Debug, Write as _};
use std::path::Path;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine as _};

use super::Controller;

mod automation;
mod clips;
mod coverage;
mod devices;
mod grid;
mod imports;
mod midi_clips;
mod racks;
mod song;
mod synths;
mod test_song;
mod tracks;

use test_song::TestSong;

/// The longest answer or message that the journal shows in full, in characters.
const SHOWN_TEXT: usize = 100;

/// Runs edits on the test song and writes what they do.
struct Journal<'a> {
    c: Controller,
    /// The folder of the project. The journal never shows it.
    folder: &'a Path,
    text: String,
}

/// The state of the project between two edits.
#[derive(Clone, PartialEq)]
struct State {
    hash: String,
    text: String,
}

impl Journal<'_> {
    /// Change the song for the next edits without a line in the journal.
    fn prepare<T>(&mut self, change: impl FnOnce(&mut Controller) -> T) -> T {
        let value = change(&mut self.c);
        assert!(self.c.wait_for_imports(Duration::from_secs(60)));
        self.c.end_edit();
        self.c.take_notices();
        value
    }

    /// Run `edit`, undo it, do it again and undo it again. Write one entry with the name `name`:
    /// the method, then more words if there are two edits with one method.
    fn edit<T: Debug>(&mut self, name: &str, edit: impl FnOnce(&mut Controller) -> T) {
        // The plugins of the song run, as with an audio output.
        drop(self.c.compile_graph(48_000));
        self.c.collect_plugins();
        let before = self.state();
        let depth = self.c.history_depth();
        self.forget_engine();
        let answer = edit(&mut self.c);
        let waits = self.c.pending_imports();
        assert!(
            self.c.wait_for_imports(Duration::from_secs(60)),
            "{name}: the import ends"
        );
        let answer = self.short(&format!("{answer:?}"));
        let engine = self.engine();
        let steps = self.c.history_depth() - depth;
        let after = self.state();
        writeln!(self.text, "\n{name} = {answer}").unwrap();
        self.write_notices();
        if waits > 0 {
            writeln!(self.text, "  imports {waits}").unwrap();
        }
        let labels = self.c.history_labels().0;
        let labels = labels[labels.len() - steps..].join("\", \"");
        let change = if after == before { "same" } else { &after.hash };
        match steps {
            0 => writeln!(self.text, "  no step, project {change}"),
            _ => writeln!(self.text, "  step \"{labels}\", project {change}"),
        }
        .unwrap();
        writeln!(self.text, "  engine: {engine}").unwrap();
        if steps == 0 {
            self.c.end_edit();
            return;
        }
        let undone = self.walk(steps, Controller::undo);
        self.write_walk("undo", &undone, &before);
        let redone = self.walk(steps, Controller::redo);
        self.write_walk("redo", &redone, &after);
        let again = self.walk(steps, Controller::undo);
        assert!(again.0 == undone.0, "{name}: the two undos differ");
        self.c.take_notices();
    }

    /// Undo or redo `steps` steps. Give the project after it and what the engine got.
    fn walk(
        &mut self,
        steps: usize,
        step: fn(&mut Controller) -> Result<String, String>,
    ) -> (State, String) {
        self.forget_engine();
        for _ in 0..steps {
            step(&mut self.c).unwrap();
        }
        (self.state(), self.engine())
    }

    /// Write the line of an undo or a redo that must give the project `aim`.
    fn write_walk(&mut self, name: &str, (state, engine): &(State, String), aim: &State) {
        let result = if state == aim {
            "ok".to_owned()
        } else {
            format!("NOT THE SAME {}", state.hash)
        };
        writeln!(self.text, "  {name} {result}: {engine}").unwrap();
        self.write_notices();
    }

    /// Write the messages for the user.
    fn write_notices(&mut self) {
        for notice in self.c.take_notices() {
            // The time that a batch of renders took is not in the journal.
            let text = notice.text.split(" frozen (").next().unwrap();
            // The number of renders at a time depends on the processor.
            let text = (2..=4).fold(text.to_owned(), |text, n| {
                text.replace(&format!("up to {n} at a time"), "up to N at a time")
            });
            let text = self.short(&text);
            writeln!(self.text, "  message: {text}").unwrap();
        }
    }

    /// Give the text of the project file, with the numbers of [`steady`], and its hash.
    fn state(&self) -> State {
        let mut file = self.c.document(Some(self.folder)).0;
        // Each run has another ID.
        file.id = None;
        let text = without_version(&file.to_text().unwrap());
        let text = self.without_folder(&readable(&text));
        // Rounded by `steady`, a time would change the hash only each 28 hours.
        let time = crate::controller::renders::chrono_stamp().to_string();
        assert!(!text.contains(&format!("-{}", &time[..5])), "a time");
        let text = steady(&text);
        assert!(
            !text.contains(env!("CARGO_MANIFEST_DIR")),
            "a path of this computer"
        );
        State {
            hash: hash(&text),
            text,
        }
    }

    /// Forget what the engine got.
    fn forget_engine(&mut self) {
        self.c.sent.clear();
        self.c.rebuilds.clear();
    }

    /// Give what the engine got in the order: the kinds of the commands with their number,
    /// "graph" for a new render graph, and a hash of the values.
    fn engine(&self) -> String {
        let mut events: Vec<(&str, usize)> = Vec::new();
        let mut add = |name| match events.last_mut() {
            Some((last, count)) if *last == name => *count += 1,
            _ => events.push((name, 1)),
        };
        for place in 0..=self.c.sent.len() {
            for _ in self.c.rebuilds.iter().filter(|(at, _)| *at == place) {
                add("graph");
            }
            if let Some(command) = self.c.sent.get(place) {
                add(command.split(['(', ' ', '{']).next().unwrap());
            }
        }
        if events.is_empty() {
            return "nothing".to_owned();
        }
        let count = |(name, count): (&str, usize)| match count {
            1 => name.to_owned(),
            _ => format!("{name} x{count}"),
        };
        let names: Vec<_> = events.into_iter().map(count).collect();
        let edited: Vec<_> = self.c.rebuilds.iter().map(|(_, slots)| slots).collect();
        // The long texts have the samples of a wavetable, and their last bits differ.
        let short = self.c.sent.iter().filter(|text| text.len() < 4_000);
        let values: Vec<&str> = short.map(String::as_str).collect();
        let values = values.join("\n");
        let mut text = names.join(", ");
        if !values.is_empty() || edited.iter().any(|slots| !slots.is_empty()) {
            let values = steady(&format!("{values}{edited:?}"));
            write!(text, " [{}]", hash(&self.without_folder(&values))).unwrap();
        }
        text
    }

    /// Give a text in one line without the folder of the test. A long text gets a hash.
    fn short(&self, text: &str) -> String {
        let text = steady(&self.without_folder(text)).replace('\n', " ");
        if text.chars().count() <= SHOWN_TEXT {
            return text;
        }
        let start: String = text.chars().take(SHOWN_TEXT).collect();
        format!("{start}… [{}]", hash(&text))
    }

    /// Put "<folder>" in place of the project folder, `/` in place of `\`, and take out the
    /// text of a system error: each system has its own.
    fn without_folder(&self, text: &str) -> String {
        let folder = self.folder.to_string_lossy().replace('\\', "/");
        let text = text.replace("\\\\", "/").replace('\\', "/");
        let mut text = text.replace(&folder, "<folder>");
        while let Some(end) = text.find(" (os error ") {
            let start = text[..end].rfind(": ").map_or(0, |at| at + 2);
            let close = text[end..].find(')').map_or(text.len(), |at| end + at + 1);
            text.replace_range(start..close, "<system error>");
        }
        without_stamps(&text)
    }
}

/// Give the text of a project file with the version that wrote the first journal, so a new version of
/// the program changes no hash.
fn without_version(text: &str) -> String {
    let now = concat!(
        "saved_by: Some(\"Sounder ",
        env!("CARGO_PKG_VERSION"),
        "\")"
    );
    assert!(text.contains(now), "the project file names the program");
    text.replacen(now, "saved_by: Some(\"Sounder 0.6.2\")", 1)
}

/// Give a short hash (FNV-1a) that is the same on each system.
fn hash(text: &str) -> String {
    let hash = text.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{hash:08x}")
}

/// Put the text of a plugin state in place of its Base64 form, and the length in place of
/// other binary data.
fn readable(text: &str) -> String {
    let part = |part: &str| match BASE64_STANDARD.decode(part) {
        Ok(bytes) if part.len() >= 24 => match String::from_utf8(bytes) {
            Ok(state) => state,
            Err(error) => format!("{} bytes", error.as_bytes().len()),
        },
        _ => part.to_owned(),
    };
    let parts: Vec<_> = text.split('"').map(part).collect();
    parts.join("\"")
}

/// Take out the time and the number of a render, `-<seconds since 1970>-<number>`, of the file
/// names in `text`. The file of a slice has only the time.
fn without_stamps(text: &str) -> String {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let mut parts = text.split('-');
    let mut result = parts.next().unwrap_or_default().to_owned();
    while let Some(part) = parts.next() {
        if part.len() == 10 && digits(part) == 10 {
            let next = parts.next().unwrap_or_default();
            result.push_str(&next[digits(next)..]);
        } else if digits(part) == 10 {
            result.push_str(&part[10..]);
        } else {
            result.push('-');
            result.push_str(part);
        }
    }
    result
}

/// Round the numbers with a point in `text` to 5 digits, and a very small number to 0: the
/// last bits of a sine or a power differ between two systems.
fn steady(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let (head, tail) = rest.split_at(start);
        result.push_str(head);
        let mut before = ' ';
        let end = tail.find(|c: char| {
            let exponent = matches!(before, 'e' | 'E') && matches!(c, '-' | '+');
            let digit = c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E');
            before = c;
            !digit && !exponent
        });
        let (number, tail) = tail.split_at(end.unwrap_or(tail.len()));
        match number.parse::<f64>() {
            Ok(value) if number.contains('.') || number.contains("e-") => {
                let value: f64 = format!("{value:.4e}").parse().unwrap();
                let value = if value < 1e-6 { 0.0 } else { value };
                write!(result, "{value}").unwrap();
            }
            _ => result.push_str(number),
        }
        rest = tail;
    }
    result + rest
}

#[test]
fn file_names_lose_the_time_of_the_render() {
    let text = "a-1 b-S1-1789000000-12-3.wav c-1789000000-2.wav d-01-1789000000.wav";
    assert_eq!(without_stamps(text), "a-1 b-S1-3.wav c.wav d-01.wav");
}

#[test]
fn numbers_lose_their_last_digits_only() {
    let text = "a1: 0.123456789, b: 48000, c: -1.5e-3, e: 1e-9, d: 127.9999999)";
    let steady = steady(text);
    assert_eq!(steady, "a1: 0.12346, b: 48000, c: -0.0015, e: 0, d: 128)");
}

/// The edits do to the project, to the undo history and to the engine what they did before.
#[test]
fn edits_do_what_the_journal_tells() {
    let TestSong { c, folder, parts } = TestSong::new();
    let mut journal = Journal {
        c,
        folder: &folder,
        text: "What the edits of journal_tests do to the test song. See journal_tests.rs.\n"
            .to_owned(),
    };
    type Edits = fn(&mut Journal, &test_song::Parts);
    let subjects: [(&str, Edits); 13] = [
        ("Transport and song", song::transport),
        ("Locators, tempo changes and sections", song::map),
        ("Tracks", tracks::tracks),
        ("Mixer and routing", tracks::mixer),
        ("Clips of the timeline", clips::clips),
        ("Audio clips", clips::audio),
        ("MIDI clips", midi_clips::edits),
        ("Clip slots and scenes", grid::edits),
        ("Automation", automation::edits),
        ("Devices", devices::edits),
        ("Racks", racks::edits),
        ("Synths", synths::edits),
        ("Imports, presets and renders", imports::edits),
    ];
    for (name, edits) in subjects {
        writeln!(journal.text, "\n== {name} ==").unwrap();
        edits(&mut journal, &parts);
    }

    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/controller/journal_tests/journal.txt");
    if std::env::var_os("SOUNDER_UPDATE_SNAPSHOT").is_some() {
        std::fs::write(&path, &journal.text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    let mut entry = "";
    for (kept, now) in kept.lines().zip(journal.text.lines()) {
        if !now.starts_with(' ') {
            entry = now;
        }
        assert_eq!(kept, now, "in the entry \"{entry}\" of {}", path.display());
    }
    assert_eq!(kept.lines().count(), journal.text.lines().count());
}
