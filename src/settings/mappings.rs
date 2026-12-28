//! Reads the mappings of the program buttons in a settings file.

use ron::value::RawValue;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

/// Read a list of mappings without the entries that this version does not know, for example a
/// button or a MIDI message of a newer version. The other settings stay.
///
/// # Errors
///
/// Gives an error if the value is not a list or is not correct RON.
pub(super) fn known<'de, D, T>(file: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let entries = Vec::<Box<RawValue>>::deserialize(file)?;
    let read = |entry: Box<RawValue>| match entry.into_rust() {
        Ok(mapping) => Some(mapping),
        Err(error) => {
            let text = entry.trim();
            tracing::warn!("the settings have an unknown mapping, skipped: {text} ({error})");
            None
        }
    };
    Ok(entries.into_iter().filter_map(read).collect())
}
