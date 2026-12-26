//! File names that all systems accept.
//!
//! Windows has the strictest rules: some characters, names of old devices (`CON`,
//! `NUL.txt`) and a dot or a space at the end are not possible. A `:` is worse than an
//! error: `Bass: fat` writes into a hidden stream of the file `Bass`. Projects move
//! between systems, so [`safe`] makes the same names on each system.

/// The characters that Windows does not allow in a file name. `/` separates folders on
/// each system.
const FORBIDDEN: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// The device names of Windows without a number.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// Give the length of the device name of Windows at the start of a file name, or `None`.
///
/// The part before the first dot counts, in any case: `con`, `Com1.wav` and `nul .txt`.
fn device_length(name: &str) -> Option<usize> {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    let port = ["COM", "LPT"].iter().any(|port| {
        upper.strip_prefix(port).is_some_and(|number| {
            let mut number = number.chars();
            matches!(number.next(), Some('1'..='9' | '¹' | '²' | '³')) && number.next().is_none()
        })
    });
    (port || DEVICES.contains(&upper.as_str())).then_some(stem.len())
}

/// Make a file or folder name from a text of the user, without an extension.
///
/// Each forbidden character becomes `fill`, and each control character a space. Spaces and
/// dots at both ends go away: a dot at the start hides the file on Unix. A device name of
/// Windows gets a `_`: `CON` becomes `CON_`. The result is empty if nothing of the text
/// stays: the caller then gives its own name.
pub fn safe(text: &str, fill: char) -> String {
    let clean: String = text
        .chars()
        .map(|c| match c {
            c if FORBIDDEN.contains(&c) => fill,
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut name = clean
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    if let Some(length) = device_length(&name) {
        name.insert(length, '_');
    }
    name
}

/// Check a file name that the user gave, with its extension.
///
/// `windows` tells if the rules of Windows apply, normally `cfg!(windows)`: a file with
/// such a name can exist on the other systems, and it must stay usable there.
///
/// # Errors
///
/// Gives a text for the user if Windows does not allow the name.
pub fn check(name: &str, windows: bool) -> Result<(), String> {
    if !windows {
        return Ok(());
    }
    if device_length(name).is_some() {
        return Err(format!(
            "Windows keeps the name `{name}` for a device. Use another name."
        ));
    }
    if name.ends_with(['.', ' ']) {
        return Err(format!(
            "Windows does not allow a dot or a space at the end of the name `{name}`."
        ));
    }
    if name
        .chars()
        .any(|c| FORBIDDEN.contains(&c) || c.is_control())
    {
        return Err(format!(
            "Windows does not allow the characters / \\ : * ? \" < > | in the name `{name}`."
        ));
    }
    Ok(())
}

/// Check the file name at the end of a path that the user gave (see [`check`]).
///
/// # Errors
///
/// Gives a text for the user if this system does not allow the name.
pub fn check_path(path: &std::path::Path) -> Result<(), String> {
    path.file_name()
        .map_or(Ok(()), |name| check(&name.to_string_lossy(), cfg!(windows)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_characters_and_ends_change() {
        assert_eq!(safe("Bass: fat / \"A\"?", '-'), "Bass- fat - -A--");
        assert_eq!(safe(" .song. . ", '_'), "song");
        assert_eq!(safe("a\nb\u{7}", '_'), "a b");
        assert_eq!(safe("Größe 日本 v1.2", '_'), "Größe 日本 v1.2");
        for nothing in ["", " ", "..", "\t"] {
            assert_eq!(safe(nothing, '_'), "");
        }
    }

    #[test]
    fn device_names_of_windows_get_a_mark() {
        for (name, expected) in [
            ("CON", "CON_"),
            ("nul", "nul_"),
            ("Com1", "Com1_"),
            ("LPT9.old", "LPT9_.old"),
            ("aux .x", "aux_ .x"),
            ("COM¹", "COM¹_"),
            ("conout$", "conout$_"),
        ] {
            assert_eq!(safe(name, '-'), expected);
        }
        for name in ["CONGA", "COM", "COM0", "COM10", "my CON", "LPTX", "null"] {
            assert_eq!(safe(name, '-'), name);
        }
    }

    #[test]
    fn a_safe_name_passes_the_check_of_windows() {
        for text in [
            "CON", "a:b", "end. ", "nul.wav", "lpt3 .x", "ok", "x|y\u{1}",
        ] {
            let name = safe(text, '_');
            assert_eq!(check(&name, true), Ok(()), "{text} gives {name}");
            assert_eq!(safe(&name, '_'), name, "a second pass changes nothing");
        }
    }

    #[test]
    fn the_check_refuses_only_on_windows() {
        for name in [
            "CON.sounder",
            "nul",
            "a:b.wav",
            "what?.sounder",
            "dot.",
            "space ",
        ] {
            assert!(check(name, true).is_err(), "{name}");
            assert_eq!(check(name, false), Ok(()), "{name}");
        }
        assert_eq!(check("song.v2.sounder", true), Ok(()));
    }

    #[test]
    fn a_path_is_checked_by_its_file_name() {
        let path = std::path::Path::new("folder").join("CON.sounder");
        assert_eq!(check_path(&path).is_err(), cfg!(windows));
        assert_eq!(
            check_path(std::path::Path::new("folder/song.sounder")),
            Ok(())
        );
    }
}
