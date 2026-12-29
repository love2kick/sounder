//! The ID of a project: it stays the same when a person renames, moves or copies the file.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The part of a file at its start in which [`ProjectId::in_text`] and [`file_version`] look.
const START: usize = 1_000;

/// The ID of a project: 16 hexadecimal digits in a file and in a folder name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProjectId(u64);

impl ProjectId {
    /// Give the ID with the number `value`, for example a random number.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Give the ID of a project file from before the IDs: the same path always gives the same ID.
    pub fn of_path(path: &Path) -> Self {
        // FNV-1a: the hash of the standard library can change with a new Rust version.
        let bytes = path.to_string_lossy();
        let hash = bytes.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(hash)
    }

    /// Read the text of an ID, or give `None` for another text.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit());
        digits
            .then(|| u64::from_str_radix(text, 16).ok())
            .flatten()
            .map(Self)
    }

    /// Give the ID at the start of the text of a project file, also if the rest is damaged.
    pub fn in_text(text: &str) -> Option<Self> {
        let (_, rest) = start_of(text).split_once("id: Some(\"")?;
        Self::parse(rest.get(..16)?)
    }

    /// Read the ID of a project file. A text that is no ID gives `None`: the project opens.
    pub(super) fn read<'de, D: Deserializer<'de>>(reader: D) -> Result<Option<Self>, D::Error> {
        let text = Option::<String>::deserialize(reader)?;
        Ok(text.as_deref().and_then(Self::parse))
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

impl Serialize for ProjectId {
    fn serialize<S: Serializer>(&self, writer: S) -> Result<S::Ok, S::Error> {
        writer.collect_str(self)
    }
}

/// Give the format version at the start of the text of a project file, without a read of the
/// full file. `None`: the text does not start as a project file.
pub fn file_version(text: &str) -> Option<u32> {
    let (_, rest) = start_of(text).split_once("version:")?;
    let digits: String = (rest.trim_start().chars())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Give the first characters of `text`.
fn start_of(text: &str) -> &str {
    let end = (0..=START.min(text.len())).rev();
    let end = end.into_iter().find(|end| text.is_char_boundary(*end));
    &text[..end.unwrap_or(0)]
}
