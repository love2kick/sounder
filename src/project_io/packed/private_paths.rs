//! Takes the paths of this computer out of the text of a project file.
//!
//! The paths of the audio files are relative already. But a person can write a path into a note
//! or a name, and a step of the last edits can have one. A path tells the name of the user and
//! the folders of the computer.

use std::path::{Component, Path, PathBuf};

/// The folders with the folders of the users, on each system. A project can have the paths of
/// an older computer. The separator of Windows is there one time.
const USER_FOLDERS: [&str; 6] = [
    "/run/media/",
    "/media/",
    "/home/",
    "/Users/",
    r"\Users\",
    r"\Documents and Settings\",
];

/// The most characters of the name of a user.
const LONGEST_NAME: usize = 40;

/// The length from which letters, digits, `/`, `+` and `=` without a break are data (Base64)
/// and no path.
const DATA_LENGTH: usize = 256;

/// The folders whose paths go out of a text.
pub(super) struct PrivatePaths {
    /// The folder as the text of a project file has it, and what comes in its place. The longest
    /// first: a folder comes before the folder around it.
    folders: Vec<(String, String)>,
}

impl PrivatePaths {
    /// Take the home folder and `folders`. A path in `folders` keeps the name of its folder, the
    /// home folder becomes `~`.
    pub(super) fn new(home: Option<&Path>, folders: Vec<PathBuf>) -> Self {
        let named = folders.iter().filter(|f| Some(f.as_path()) != home);
        let named = named.filter_map(|folder| {
            let name = folder.file_name()?.to_string_lossy();
            Some((folder.as_path(), escaped(&name)))
        });
        let home = home.map(|home| (home, "~".to_owned()));
        let mut found = Vec::new();
        for (folder, new) in named.chain(home) {
            let parts = folder.components();
            let depth = parts.filter(|c| matches!(c, Component::Normal(_))).count();
            // A short path such as `/mnt` tells nothing about a person.
            if depth < 2 {
                continue;
            }
            let text = folder.to_string_lossy();
            found.push((escaped(&text), new.clone()));
            if text.contains('\\') {
                found.push((escaped(&text.replace('\\', "/")), new));
            }
        }
        found.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.cmp(b)));
        found.dedup();
        Self { folders: found }
    }

    /// Give `text`, the text of a project file, without the paths.
    pub(super) fn remove_from(&self, mut text: String) -> String {
        for (folder, new) in &self.folders {
            text = replace(text, folder, |rest| {
                let next = rest.chars().next();
                let ends = next.is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '-');
                ends.then_some((0, new.as_str()))
            });
        }
        for folder in USER_FOLDERS {
            text = replace(text, &escaped(folder), |rest| Some((user_name(rest)?, "~")));
        }
        text
    }
}

/// Tell if the saved state of a plugin has the path of a home folder, as UTF-8 or as UTF-16.
pub(super) fn has_private_path(state: &[u8], home: Option<&Path>) -> bool {
    let home = home.map(|home| home.to_string_lossy().into_owned());
    let home = home.filter(|home| home.len() > 5);
    let folders = USER_FOLDERS.iter().map(|folder| (*folder).to_owned());
    folders.chain(home).any(|folder| {
        let wide: Vec<u8> = folder.encode_utf16().flat_map(u16::to_le_bytes).collect();
        [folder.as_bytes(), &wide]
            .iter()
            .any(|bytes| state.windows(bytes.len()).any(|part| part == *bytes))
    })
}

/// Give `text` as a project file writes it between quotes.
fn escaped(text: &str) -> String {
    text.chars().flat_map(char::escape_debug).collect()
}

/// Put a new text in each place of `old`. `change` gets the text after the place, and gives the
/// length that goes away after `old` and the new text, or `None` to keep the place.
fn replace<'a>(
    text: String,
    old: &str,
    change: impl Fn(&str) -> Option<(usize, &'a str)>,
) -> String {
    let mut result = String::new();
    let mut kept = 0;
    for (at, _) in text.match_indices(old) {
        let end = at + old.len();
        if at < kept || is_data(text.as_bytes(), at) {
            continue;
        }
        if let Some((more, new)) = change(&text[end..]) {
            result.push_str(&text[kept..at]);
            result.push_str(new);
            kept = end + more;
        }
    }
    if kept == 0 {
        return text;
    }
    result.push_str(&text[kept..]);
    result
}

/// Give the length of the name of a user at the start of `rest`, or `None` if there is no name.
fn user_name(rest: &str) -> Option<usize> {
    let part = |end: &[char]| rest.find(end).unwrap_or(rest.len());
    let quote = part(&['"']);
    // A name can have a space if a folder comes after it.
    let folder = part(&['/', '\\']);
    let end = if folder < quote && rest[..folder].chars().count() <= LONGEST_NAME {
        folder
    } else {
        quote.min(part(&[' ', '/', '\\', ',', ';', ')']))
    };
    (end > 0).then_some(end)
}

/// Tell if the place `at` is in a long run of Base64 text, for example the state of a plugin.
fn is_data(text: &[u8], at: usize) -> bool {
    let is_part = |b: &&u8| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'+' | b'=');
    let before = text[..at].iter().rev().take(DATA_LENGTH);
    let after = text[at..].iter().take(DATA_LENGTH);
    before.take_while(is_part).count() + after.take_while(is_part).count() >= DATA_LENGTH
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Give a text of a project file after the removal, without its escapes.
    fn cleaned(text: &str, home: &str, folders: &[&str]) -> String {
        let folders = folders.iter().map(PathBuf::from).collect();
        let private = PrivatePaths::new(Some(Path::new(home)), folders);
        let quoted = ron::to_string(text).unwrap();
        ron::from_str(&private.remove_from(quoted)).unwrap()
    }

    #[test]
    fn the_folders_of_the_project_and_the_home_folder_go_away() {
        let clean = |text| {
            cleaned(
                text,
                "/data/ann",
                &["/data/ann/Songs/My song", "/mnt/disk 1"],
            )
        };
        for (text, expected) in [
            (
                "see /data/ann/Songs/My song/take 1.wav",
                "see My song/take 1.wav",
            ),
            ("from /mnt/disk 1/kick.wav!", "from disk 1/kick.wav!"),
            ("/data/ann", "~"),
            ("/data/anna/x and /data/ann/x", "/data/anna/x and ~/x"),
            ("a \"quote\" in /data/ann/\"x\"", "a \"quote\" in ~/\"x\""),
            ("no path, 3/4 and 7/8", "no path, 3/4 and 7/8"),
        ] {
            assert_eq!(clean(text), expected);
        }
        // A folder such as `/mnt` can be a part of other words.
        assert_eq!(cleaned("/mnt/x", "/data/ann", &["/mnt"]), "/mnt/x");
    }

    #[test]
    fn the_users_of_other_computers_go_away() {
        for (text, expected) in [
            ("/home/bob/a.wav", "~/a.wav"),
            ("/home/bob", "~"),
            ("in /Users/Ann Lee/Music, bar 5", "in ~/Music, bar 5"),
            ("/media/bob/disk/a.wav", "~/disk/a.wav"),
            ("/run/media/bob/disk", "~/disk"),
            (r"D:\Users\Bob Ray\x.wav", r"D:~\x.wav"),
            (r"C:\Users\bob", "C:~"),
            ("/home/", "/home/"),
        ] {
            assert_eq!(cleaned(text, "/data/ann", &[]), expected);
        }
    }

    #[test]
    fn data_that_looks_like_a_path_stays() {
        let data = format!("{}/home/bob/{}", "Ab3+".repeat(40), "xY9/".repeat(40));
        assert_eq!(cleaned(&data, "/data/ann", &[]), data);
    }

    #[test]
    fn a_plugin_state_tells_if_it_has_a_path() {
        let home = Path::new("/data/ann");
        let wide = |text: &str| -> Vec<u8> {
            let units = text.encode_utf16();
            units.flat_map(u16::to_le_bytes).collect()
        };
        for state in [
            b"\x00\x01/data/ann/x.wav".to_vec(),
            b"/Users/bob".to_vec(),
            wide(r"C:\Users\bob\x.wav"),
        ] {
            assert!(has_private_path(&state, Some(home)), "{state:?}");
        }
        for state in [&b""[..], b"cutoff 0.5", b"/usr/share"] {
            assert!(!has_private_path(state, Some(home)));
        }
    }
}
