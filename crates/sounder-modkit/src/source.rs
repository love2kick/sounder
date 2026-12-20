//! The modulation sources.
//!
//! Each source has one value for each voice and control block. The values of
//! one voice are a [`SourceValues`] array, indexed by [`Source::index`].
//!
//! Ranges: LFOs, key, note bend, pitch bend, random and the performer lanes
//! go from -1 to 1 (bipolar). All other sources go from 0 to 1.

use serde::{Deserialize, Serialize};

/// The highest number of LFOs of a synth.
pub const MAX_LFOS: usize = 8;

/// The highest number of envelopes of a synth.
pub const MAX_ENVELOPES: usize = 6;

/// The number of macros.
pub const MACROS: usize = 8;

/// The highest number of performer lanes.
pub const MAX_LANES: usize = 4;

/// The number of sources, with [`Source::Off`].
pub const SOURCE_COUNT: usize = 41;

/// The values of all sources for one voice, indexed by [`Source::index`].
pub type SourceValues = [f32; SOURCE_COUNT];

/// A modulation source.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    /// No source: the value is 0.
    #[default]
    Off,
    /// LFO `n` (from 0).
    Lfo(u8),
    /// Envelope `n` (from 0). The synth tells which envelopes it has.
    Env(u8),
    /// Macro `n` (from 0).
    Macro(u8),
    /// The note-on velocity.
    Velocity,
    /// The note-off velocity.
    ReleaseVelocity,
    /// The key: -1 at C-1, 0 at E4, 1 at G9.
    Key,
    /// The channel aftertouch.
    Aftertouch,
    /// The pressure of the note (polyphonic aftertouch, MPE pressure).
    NotePressure,
    /// The slide of the note (MPE, CC 74 on the note channel).
    NoteSlide,
    /// The pitch bend of the note (MPE) over the MPE range.
    NoteBend,
    /// The pitch bend wheel.
    PitchBend,
    /// The mod wheel.
    ModWheel,
    /// A random value for each note.
    Random,
    /// The voice number as a part of the voice count: 0 for the first voice.
    Voice,
    /// 1 in the first control block of a note, else 0.
    NoteOn,
    /// 1 in the first control block after the note end, else 0.
    NoteOff,
    /// The level of the audio follower.
    Follower,
    /// Performer lane `n` (from 0).
    Lane(u8),
}

/// The first index of each group of numbered sources.
const LFO_FIRST: usize = 1;
const ENV_FIRST: usize = LFO_FIRST + MAX_LFOS;
const MACRO_FIRST: usize = ENV_FIRST + MAX_ENVELOPES;
const SINGLE_FIRST: usize = MACRO_FIRST + MACROS;
const LANE_FIRST: usize = SINGLE_FIRST + SINGLES.len();

/// The sources without a number, in index order.
const SINGLES: [Source; 14] = [
    Source::Velocity,
    Source::ReleaseVelocity,
    Source::Key,
    Source::Aftertouch,
    Source::NotePressure,
    Source::NoteSlide,
    Source::NoteBend,
    Source::PitchBend,
    Source::ModWheel,
    Source::Random,
    Source::Voice,
    Source::NoteOn,
    Source::NoteOff,
    Source::Follower,
];

const _: () = assert!(LANE_FIRST + MAX_LANES == SOURCE_COUNT);
// The used sources are the bits of a `u64`.
const _: () = assert!(SOURCE_COUNT <= 64);

/// The names of the sources, in index order.
const NAMES: [&str; SOURCE_COUNT] = [
    "Off",
    "LFO 1",
    "LFO 2",
    "LFO 3",
    "LFO 4",
    "LFO 5",
    "LFO 6",
    "LFO 7",
    "LFO 8",
    "Env 1",
    "Env 2",
    "Env 3",
    "Env 4",
    "Env 5",
    "Env 6",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
    "Macro 5",
    "Macro 6",
    "Macro 7",
    "Macro 8",
    "Velocity",
    "Release velocity",
    "Key",
    "Aftertouch",
    "Note pressure",
    "Note slide",
    "Note bend",
    "Pitch bend",
    "Mod wheel",
    "Random",
    "Voice",
    "Note on",
    "Note off",
    "Follower",
    "Lane 1",
    "Lane 2",
    "Lane 3",
    "Lane 4",
];

impl Source {
    /// Give the index of the source in a [`SourceValues`] array. A number out
    /// of range gives the last source of its group.
    #[inline]
    pub fn index(self) -> usize {
        let numbered = |first: usize, n: u8, count: usize| first + usize::from(n).min(count - 1);
        match self {
            Self::Off => 0,
            Self::Lfo(n) => numbered(LFO_FIRST, n, MAX_LFOS),
            Self::Env(n) => numbered(ENV_FIRST, n, MAX_ENVELOPES),
            Self::Macro(n) => numbered(MACRO_FIRST, n, MACROS),
            Self::Lane(n) => numbered(LANE_FIRST, n, MAX_LANES),
            // The order of `SINGLES`.
            Self::Velocity => SINGLE_FIRST,
            Self::ReleaseVelocity => SINGLE_FIRST + 1,
            Self::Key => SINGLE_FIRST + 2,
            Self::Aftertouch => SINGLE_FIRST + 3,
            Self::NotePressure => SINGLE_FIRST + 4,
            Self::NoteSlide => SINGLE_FIRST + 5,
            Self::NoteBend => SINGLE_FIRST + 6,
            Self::PitchBend => SINGLE_FIRST + 7,
            Self::ModWheel => SINGLE_FIRST + 8,
            Self::Random => SINGLE_FIRST + 9,
            Self::Voice => SINGLE_FIRST + 10,
            Self::NoteOn => SINGLE_FIRST + 11,
            Self::NoteOff => SINGLE_FIRST + 12,
            Self::Follower => SINGLE_FIRST + 13,
        }
    }

    /// Give the source at `index` (see [`Source::index`]), or [`Source::Off`] out of range.
    pub fn from_index(index: usize) -> Self {
        let n = |first: usize| (index - first) as u8;
        match index {
            i if i >= SOURCE_COUNT || i == 0 => Self::Off,
            i if i < ENV_FIRST => Self::Lfo(n(LFO_FIRST)),
            i if i < MACRO_FIRST => Self::Env(n(ENV_FIRST)),
            i if i < SINGLE_FIRST => Self::Macro(n(MACRO_FIRST)),
            i if i < LANE_FIRST => SINGLES[i - SINGLE_FIRST],
            _ => Self::Lane(n(LANE_FIRST)),
        }
    }

    /// Give all sources in index order, with [`Source::Off`] first.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..SOURCE_COUNT).map(Self::from_index)
    }

    /// The name for people, for example `LFO 3`.
    pub fn name(self) -> &'static str {
        NAMES[self.index()]
    }

    /// Give the source with the name `name` (case does not matter), or `None`.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .map(Self::from_index)
    }

    /// Tell if the source goes from -1 to 1. The other sources go from 0 to 1.
    pub fn is_bipolar(self) -> bool {
        matches!(
            self,
            Self::Lfo(_)
                | Self::Key
                | Self::NoteBend
                | Self::PitchBend
                | Self::Random
                | Self::Lane(_)
        )
    }

    /// Give the bit of the source in a set of sources (a `u64`).
    pub fn bit(self) -> u64 {
        1 << self.index()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_and_from_index_agree() {
        for index in 0..SOURCE_COUNT {
            assert_eq!(Source::from_index(index).index(), index);
        }
        assert_eq!(Source::from_index(SOURCE_COUNT), Source::Off);
        assert_eq!(Source::Lfo(99).index(), Source::Lfo(7).index());
    }

    #[test]
    fn names_read_back() {
        for source in Source::all() {
            assert_eq!(Source::parse(source.name()), Some(source));
        }
        assert_eq!(Source::parse("lfo 3"), Some(Source::Lfo(2)));
        assert_eq!(Source::parse("Lane 4"), Some(Source::Lane(3)));
        assert_eq!(Source::parse("nothing"), None);
    }

    #[test]
    fn ranges() {
        assert!(Source::Lfo(0).is_bipolar());
        assert!(!Source::Env(0).is_bipolar());
        assert!(!Source::Velocity.is_bipolar());
        assert!(Source::Lane(1).is_bipolar());
    }
}
