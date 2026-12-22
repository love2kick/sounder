//! MIDI events inside Sounder: notes and controller data.
//!
//! Clips, the engine, the instruments and the MIDI effects use these types.
//! The values keep the MIDI resolution: 7 bits for controllers and pressure,
//! 14 bits for the pitch bend. Thus a MIDI file or a recording keeps its exact values.

use serde::{Deserialize, Serialize};

/// The pitch bend value of the center position (no bend).
pub const BEND_CENTER: u16 = 8192;

/// The highest pitch bend value.
pub const BEND_MAX: u16 = 16_383;

/// The controller number of the modulation wheel.
pub const CC_MODULATION: u8 = 1;

/// The controller number of the sustain pedal.
pub const CC_SUSTAIN: u8 = 64;

/// A kind of controller data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ControlKind {
    /// The pitch bend: 0 to [`BEND_MAX`], center [`BEND_CENTER`].
    PitchBend,
    /// A control change with its controller number (0 to 127): value 0 to 127.
    Cc(u8),
    /// The channel pressure (channel aftertouch): value 0 to 127.
    ChannelPressure,
    /// The pressure of one key (polyphonic aftertouch) with its note number: value 0 to 127.
    /// An MPE input gives the channel pressure of a note as this kind.
    PolyPressure(u8),
    /// The pitch bend of one note (MPE) with its note number: 0 to
    /// [`BEND_MAX`], center [`BEND_CENTER`], [`MPE_BEND_RANGE`] semitones to each side.
    NoteBend(u8),
    /// The slide of one note (MPE, CC 74 on the note channel) with its note number: value 0 to 127.
    NoteSlide(u8),
}

/// The pitch bend range of one MPE note in semitones (the MPE default).
pub const MPE_BEND_RANGE: f32 = 48.0;

/// The controller number of the MPE slide (timbre).
pub const CC_SLIDE: u8 = 74;

impl ControlKind {
    /// The highest value of the kind.
    pub fn max(self) -> u16 {
        match self {
            Self::PitchBend | Self::NoteBend(_) => BEND_MAX,
            _ => 127,
        }
    }

    /// The value of the rest position: the bend center, else 0.
    pub fn rest(self) -> u16 {
        match self {
            Self::PitchBend | Self::NoteBend(_) => BEND_CENTER,
            _ => 0,
        }
    }

    /// The name for people.
    pub fn name(self) -> String {
        match self {
            Self::PitchBend => "Pitch bend".into(),
            Self::Cc(CC_MODULATION) => "Mod wheel (CC 1)".into(),
            Self::Cc(CC_SUSTAIN) => "Sustain (CC 64)".into(),
            Self::Cc(number) => format!("CC {number}"),
            Self::ChannelPressure => "Channel pressure".into(),
            Self::PolyPressure(pitch) => format!("Key pressure {pitch}"),
            Self::NoteBend(pitch) => format!("Note bend {pitch}"),
            Self::NoteSlide(pitch) => format!("Note slide {pitch}"),
        }
    }

    /// The note number of a kind that belongs to one note, or `None`.
    pub fn note(self) -> Option<u8> {
        match self {
            Self::PolyPressure(pitch) | Self::NoteBend(pitch) | Self::NoteSlide(pitch) => {
                Some(pitch)
            }
            Self::PitchBend | Self::Cc(_) | Self::ChannelPressure => None,
        }
    }

    /// Give the value as a part of the range: 0 to 1.
    pub fn normalized(self, value: u16) -> f32 {
        f32::from(value.min(self.max())) / f32::from(self.max())
    }

    /// Give the value for a part of the range from 0 to 1.
    pub fn from_normalized(self, part: f32) -> u16 {
        (part.clamp(0.0, 1.0) * f32::from(self.max())).round() as u16
    }
}

/// A MIDI event of one track, without the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiEvent {
    /// A note starts. The velocity is from 1 to 127.
    NoteOn {
        /// The note number.
        pitch: u8,
        /// The velocity.
        velocity: u8,
    },
    /// A note ends.
    NoteOff {
        /// The note number.
        pitch: u8,
        /// The release velocity from 0 to 127 (see [`DEFAULT_RELEASE_VELOCITY`]).
        velocity: u8,
    },
    /// A controller value changes.
    Control {
        /// The kind of controller.
        kind: ControlKind,
        /// The value (see [`ControlKind`]).
        value: u16,
    },
}

/// The release velocity of a note end that has none (a clip note, a note
/// start with velocity 0): the middle value of MIDI 1.0.
pub const DEFAULT_RELEASE_VELOCITY: u8 = 64;

/// The largest pitch change of a note in semitones to each side.
pub const MAX_PITCH_OFFSET: i8 = 24;

/// The largest pan or decay change of a note in percent to each side.
pub const MAX_PERCENT_OFFSET: i8 = 100;

/// The changes of one note against the settings of its drum pad.
///
/// Only the drum machine reads them, at the note start. Other instruments
/// ignore them. MIDI has no message for them, so a MIDI file does not keep them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteOffsets {
    /// The pitch change in semitones, from -24 to 24.
    #[serde(skip_serializing_if = "is_zero")]
    pub pitch: i8,
    /// The pan change in percent: -100 moves a centered pad to the left, 100 to the right.
    #[serde(skip_serializing_if = "is_zero")]
    pub pan: i8,
    /// The decay change in percent, from -100 to 100: a part of two octaves of
    /// time (see [`NoteOffsets::decay_factor`]).
    #[serde(skip_serializing_if = "is_zero")]
    pub decay: i8,
}

fn is_zero(value: &i8) -> bool {
    *value == 0
}

/// One of the changes of [`NoteOffsets`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffsetKind {
    /// The pitch in semitones.
    Pitch,
    /// The pan in percent.
    Pan,
    /// The decay in percent.
    Decay,
}

impl OffsetKind {
    /// All kinds, in the order of the menus.
    pub const ALL: [Self; 3] = [Self::Pitch, Self::Pan, Self::Decay];

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pitch => "Pitch",
            Self::Pan => "Pan",
            Self::Decay => "Decay",
        }
    }

    /// The largest value to each side.
    pub fn max(self) -> i8 {
        match self {
            Self::Pitch => MAX_PITCH_OFFSET,
            Self::Pan | Self::Decay => MAX_PERCENT_OFFSET,
        }
    }

    /// Give the text of a value: `+7 st`, `L 30`, `× 0.50`.
    pub fn text(self, value: i8) -> String {
        match self {
            Self::Pitch => format!("{value:+} st"),
            Self::Pan if value == 0 => "C".into(),
            Self::Pan => format!(
                "{} {}",
                if value < 0 { 'L' } else { 'R' },
                value.unsigned_abs()
            ),
            Self::Decay => {
                let factor = NoteOffsets {
                    decay: value,
                    ..NoteOffsets::default()
                }
                .decay_factor();
                format!("× {factor:.2}")
            }
        }
    }
}

impl NoteOffsets {
    /// Give one value.
    pub fn get(&self, kind: OffsetKind) -> i8 {
        match kind {
            OffsetKind::Pitch => self.pitch,
            OffsetKind::Pan => self.pan,
            OffsetKind::Decay => self.decay,
        }
    }

    /// Give a copy with another value of `kind`, limited to its range.
    pub fn with(mut self, kind: OffsetKind, value: i8) -> Self {
        match kind {
            OffsetKind::Pitch => self.pitch = value,
            OffsetKind::Pan => self.pan = value,
            OffsetKind::Decay => self.decay = value,
        }
        self.clamped()
    }

    /// Tell if the note changes nothing.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Give the offsets in their ranges.
    pub fn clamped(self) -> Self {
        Self {
            pitch: self.pitch.clamp(-MAX_PITCH_OFFSET, MAX_PITCH_OFFSET),
            pan: self.pan.clamp(-MAX_PERCENT_OFFSET, MAX_PERCENT_OFFSET),
            decay: self.decay.clamp(-MAX_PERCENT_OFFSET, MAX_PERCENT_OFFSET),
        }
    }

    /// The factor for the decay time: from 0.25 (-100) to 4 (100), 1 at 0.
    pub fn decay_factor(self) -> f32 {
        (f32::from(self.decay) / 50.0).exp2()
    }
}

impl Default for MidiEvent {
    fn default() -> Self {
        Self::note_off(0)
    }
}

impl MidiEvent {
    /// Make the end of note `pitch` with [`DEFAULT_RELEASE_VELOCITY`].
    pub const fn note_off(pitch: u8) -> Self {
        Self::NoteOff {
            pitch,
            velocity: DEFAULT_RELEASE_VELOCITY,
        }
    }
}

/// A controller value at a position of a MIDI clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ControlPoint {
    /// The position in ticks from the clip start.
    pub tick: f64,
    /// The kind of controller.
    pub kind: ControlKind,
    /// The value (see [`ControlKind`]).
    pub value: u16,
}

/// A musical scale: the notes of an octave from a root note.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scale {
    /// The major scale (Ionian).
    #[default]
    Major,
    /// The natural minor scale (Aeolian).
    Minor,
    /// The Dorian mode.
    Dorian,
    /// The Phrygian mode.
    Phrygian,
    /// The Lydian mode.
    Lydian,
    /// The Mixolydian mode.
    Mixolydian,
    /// The Locrian mode.
    Locrian,
    /// The harmonic minor scale.
    HarmonicMinor,
    /// The melodic minor scale (ascending).
    MelodicMinor,
    /// The major pentatonic scale.
    MajorPentatonic,
    /// The minor pentatonic scale.
    MinorPentatonic,
    /// The blues scale.
    Blues,
    /// All twelve notes.
    Chromatic,
}

/// The names of the twelve notes from C, for people.
pub const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

impl Scale {
    /// All scales, in the order of the menus.
    pub const ALL: [Self; 13] = [
        Self::Major,
        Self::Minor,
        Self::Dorian,
        Self::Phrygian,
        Self::Lydian,
        Self::Mixolydian,
        Self::Locrian,
        Self::HarmonicMinor,
        Self::MelodicMinor,
        Self::MajorPentatonic,
        Self::MinorPentatonic,
        Self::Blues,
        Self::Chromatic,
    ];

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Major => "Major",
            Self::Minor => "Minor",
            Self::Dorian => "Dorian",
            Self::Phrygian => "Phrygian",
            Self::Lydian => "Lydian",
            Self::Mixolydian => "Mixolydian",
            Self::Locrian => "Locrian",
            Self::HarmonicMinor => "Harmonic minor",
            Self::MelodicMinor => "Melodic minor",
            Self::MajorPentatonic => "Major pentatonic",
            Self::MinorPentatonic => "Minor pentatonic",
            Self::Blues => "Blues",
            Self::Chromatic => "Chromatic",
        }
    }

    /// The notes of the scale as semitones from the root, in a 12-bit mask (bit 0 is the root).
    pub fn mask(self) -> u16 {
        let steps: &[u8] = match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Locrian => &[0, 1, 3, 5, 6, 8, 10],
            Self::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Self::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Self::MajorPentatonic => &[0, 2, 4, 7, 9],
            Self::MinorPentatonic => &[0, 3, 5, 7, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        };
        steps.iter().fold(0, |mask, step| mask | (1 << step))
    }

    /// Tell if the note `pitch` is in the scale with the root note `root` (0 is C).
    pub fn contains(self, root: u8, pitch: u8) -> bool {
        let degree = (i32::from(pitch) - i32::from(root)).rem_euclid(12);
        self.mask() & (1 << degree) != 0
    }

    /// Give the nearest note of the scale. At the same distance, the lower note wins.
    pub fn snap(self, root: u8, pitch: u8) -> u8 {
        (0..12i16)
            .flat_map(|distance| [-distance, distance])
            .map(|offset| i16::from(pitch) + offset)
            .filter(|p| (0..=127).contains(p))
            .find(|&p| self.contains(root, p as u8))
            .map_or(pitch, |p| p as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_values_round_trip() {
        for kind in [ControlKind::PitchBend, ControlKind::Cc(7)] {
            for value in [0, 1, kind.rest(), kind.max()] {
                assert_eq!(kind.from_normalized(kind.normalized(value)), value);
            }
        }
        assert_eq!(ControlKind::PitchBend.rest(), BEND_CENTER);
        assert_eq!(ControlKind::ChannelPressure.from_normalized(2.0), 127);
    }

    #[test]
    fn scales_contain_and_snap_notes() {
        // D minor: D E F G A A# C.
        let root = 2;
        assert!(Scale::Minor.contains(root, 62));
        assert!(Scale::Minor.contains(root, 70));
        assert!(!Scale::Minor.contains(root, 66));
        assert_eq!(Scale::Minor.snap(root, 66), 65, "F# goes down to F");
        assert_eq!(Scale::Major.snap(0, 61), 60, "the lower note wins");
        assert_eq!(Scale::Chromatic.snap(0, 61), 61);
        for scale in Scale::ALL {
            assert!(scale.contains(5, 5 + 12), "{} has its root", scale.name());
        }
    }

    #[test]
    fn kinds_have_names() {
        assert_eq!(ControlKind::Cc(1).name(), "Mod wheel (CC 1)");
        assert_eq!(ControlKind::Cc(74).name(), "CC 74");
    }
}
