//! The A/B compare of an instrument in the project.
//!
//! An instrument with an A/B compare has two states: the state that plays and
//! the other one. The state that plays is the instrument itself. A [`Compare`]
//! keeps the other state and the letter that plays. It is a part of the
//! instrument, so it follows each copy, move, removal, undo and redo.
//!
//! The state is a preset state: text for the instruments and the synths of
//! Sounder. The project file keeps it as text, or as Base64 for other bytes.
//! A part of a file that is not correct loads as a compare without the other
//! state, and the program removes it with a message.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::midi::InstrumentModel;
use crate::project::{Project, TrackModel};
use crate::rack::RackModel;

/// The A/B compare of an instrument: the state that does not play now.
#[derive(Clone, PartialEq, Eq)]
pub struct Compare {
    /// Tells if B plays now, so `other` is A.
    pub b: bool,
    /// The state that does not play now. `None` only after the load of a file
    /// with a broken A/B part. The undo steps share the bytes.
    pub other: Option<Arc<[u8]>>,
}

/// The debug text has the size and a hash of the state, as for the state of a
/// [`crate::PluginRef`]: the agent marks take the debug text of the project.
impl std::fmt::Debug for Compare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use std::hash::{Hash, Hasher};
        let other = self.other.as_ref().map(|state| {
            let mut hasher = std::hash::DefaultHasher::new();
            state.hash(&mut hasher);
            format!("{} bytes, hash {:016x}", state.len(), hasher.finish())
        });
        f.debug_struct("Compare")
            .field("b", &self.b)
            .field("other", &other)
            .finish()
    }
}

impl Compare {
    /// Make a compare with the letter that plays (`b`) and the state `other` that does not play.
    pub fn new(b: bool, other: Vec<u8>) -> Self {
        Self {
            b,
            other: Some(other.into()),
        }
    }

    /// Give the compare with the sample file paths of its state changed by
    /// `change` (see [`sounder_core::zones::map_state_paths`]).
    pub(crate) fn with_paths(mut self, change: impl Fn(&Path) -> PathBuf) -> Self {
        let changed = (self.other.as_deref())
            .and_then(|state| sounder_core::zones::map_state_paths(state, change));
        if let Some(state) = changed {
            self.other = Some(state.into());
        }
        self
    }
}

impl InstrumentModel {
    /// Remove the A/B compare of the instrument and of its rack chains. A preset has none.
    pub fn forget_compares(&mut self) {
        self.compare = None;
        if let Some(rack) = &mut self.rack {
            rack.forget_compares();
        }
    }
}

impl RackModel {
    /// Remove the A/B compares of the chain instruments. A preset has none.
    pub fn forget_compares(&mut self) {
        for instrument in self.chains.iter_mut().filter_map(|c| c.instrument.as_mut()) {
            instrument.compare = None;
        }
    }
}

impl Project {
    /// Keep only the A/B compares for which `keep` gives `true`. `keep` gets
    /// the name of the track, the instrument without its compare, and the
    /// compare. The originals of the frozen tracks are in it too.
    pub fn retain_compares(
        &mut self,
        mut keep: impl FnMut(&str, &InstrumentModel, &Compare) -> bool,
    ) {
        let mut removed = false;
        for track in self.tracks.iter_mut().chain(&mut self.frozen) {
            removed |= retain_of_track(track, &mut keep);
        }
        if removed {
            self.touch();
        }
    }
}

/// Do [`Project::retain_compares`] for one track. Tell if a compare is gone.
fn retain_of_track(
    track: &mut TrackModel,
    keep: &mut impl FnMut(&str, &InstrumentModel, &Compare) -> bool,
) -> bool {
    let Some(instrument) = &mut track.instrument else {
        return false;
    };
    let mut removed = false;
    if let Some(compare) = instrument.compare.take() {
        if keep(&track.name, instrument, &compare) {
            instrument.compare = Some(compare);
        } else {
            removed = true;
        }
    }
    let chains = instrument.rack.iter_mut().flat_map(|r| &mut r.chains);
    for chain in chains.filter_map(|c| c.instrument.as_mut()) {
        if let Some(compare) = &chain.compare
            && !keep(&track.name, &chain.model(), compare)
        {
            chain.compare = None;
            removed = true;
        }
    }
    removed
}

/// The form of a compare in the project file.
pub(crate) mod in_file {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use ron::Value;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Compare;

    /// The fields in the file. A state is text or Base64 data.
    #[derive(Serialize)]
    struct Fields<'a> {
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        b: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        data: Option<String>,
    }

    /// Write a compare. The caller leaves out `None`.
    pub fn serialize<S: Serializer>(
        compare: &Option<Compare>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let state = compare.as_ref().and_then(|c| c.other.as_deref());
        let text = state.and_then(|state| std::str::from_utf8(state).ok());
        Fields {
            b: compare.as_ref().is_some_and(|c| c.b),
            text,
            data: state
                .filter(|_| text.is_none())
                .map(|state| STANDARD.encode(state)),
        }
        .serialize(serializer)
    }

    /// Read a compare. A wrong or a missing field gives a compare without the
    /// other state and no error: the rest of the project must open.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Compare>, D::Error> {
        let fields = Value::deserialize(deserializer)?;
        let field = |name: &str| {
            let Value::Map(map) = &fields else {
                return None;
            };
            let value = map
                .iter()
                .find(|(key, _)| matches!(key, Value::String(key) if key == name))?
                .1;
            Some(match value {
                Value::Option(Some(inner)) => inner.as_ref(),
                other => other,
            })
        };
        let state = match (field("text"), field("data")) {
            (Some(Value::String(text)), None) => Some(text.clone().into_bytes()),
            (None, Some(Value::String(data))) => STANDARD.decode(data).ok(),
            _ => None,
        };
        let b = match field("b") {
            None => Some(false),
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => None,
        };
        Ok(Some(Compare {
            b: b.unwrap_or_default(),
            other: state.filter(|_| b.is_some()).map(Into::into),
        }))
    }
}

#[cfg(test)]
mod tests;
