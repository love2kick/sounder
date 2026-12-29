//! The steps of the frame tables and their short texts, for example `TPr`, `+7` or `-24*40`.

use std::fmt;
use std::str::FromStr;

use crate::Waves;

/// The most semitones of a pitch step, up or down.
pub const MAX_OFFSET: i8 = 48;

/// The most moves of a pulse or cutoff step.
pub const MAX_MOVES: u8 = u8::MAX;

/// The number of the keys that a pitch step can name.
const HELD_KEYS: u8 = 8;

/// The letters of the waves in the order of the chip bits.
const WAVE_LETTERS: [char; 4] = ['T', 'S', 'P', 'N'];

/// The letters of the switches: ring modulation, sync and test.
const SWITCH_LETTERS: [char; 3] = ['r', 'y', 't'];

/// A step of a frame table with its text form ([`Display`](fmt::Display) and [`FromStr`]).
pub trait TableStep:
    Copy + Default + fmt::Debug + PartialEq + fmt::Display + FromStr<Err = String>
{
    /// Tells if a table of these steps acts on oscillators. The cutoff table does not.
    const HAS_OSCILLATORS: bool = true;

    /// Give the step with its values in their ranges.
    #[must_use]
    fn clamped(self) -> Self {
        self
    }

    /// Give the moves of the table until the next step, at least 1.
    fn moves(self) -> u8 {
        1
    }
}

/// A step of the wave table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WaveStep {
    /// The waves, or `None` for the wave, the ring modulation and the sync of the knobs.
    pub waves: Option<Waves>,
    /// The ring modulation is on.
    pub ring: bool,
    /// The hard sync is on.
    pub sync: bool,
    /// The test bit is on: the phase rests at 0 and the noise starts again.
    pub test: bool,
}

impl TableStep for WaveStep {}

impl fmt::Display for WaveStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.waves {
            None => f.write_str(".")?,
            Some(Waves::OFF) => f.write_str("-")?,
            Some(waves) => {
                for (bit, letter) in WAVE_LETTERS.into_iter().enumerate() {
                    if waves.has(Waves::from_bits(1 << bit)) {
                        write!(f, "{letter}")?;
                    }
                }
            }
        }
        for (on, letter) in [self.ring, self.sync, self.test]
            .into_iter()
            .zip(SWITCH_LETTERS)
        {
            if on {
                write!(f, "{letter}")?;
            }
        }
        Ok(())
    }
}

/// Give the bits of `text` by the places of its letters in `letters`, or `None` for another letter
/// or a letter that comes two times.
fn letter_bits(text: &str, letters: &[char]) -> Option<u8> {
    text.chars().try_fold(0, |bits, letter| {
        let bit = 1 << letters.iter().position(|l| *l == letter)?;
        (bits & bit == 0).then_some(bits | bit)
    })
}

impl FromStr for WaveStep {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let end = text.find(SWITCH_LETTERS).unwrap_or(text.len());
        let (waves, switches) = text.split_at(end);
        let waves = match waves {
            "" => None,
            "." => Some(None),
            "-" => Some(Some(Waves::OFF)),
            letters => letter_bits(letters, &WAVE_LETTERS).map(|bits| Some(Waves::from_bits(bits))),
        };
        let step = waves
            .zip(letter_bits(switches, &SWITCH_LETTERS))
            .map(|(waves, bits)| Self {
                waves,
                ring: bits & 1 != 0,
                sync: bits & 2 != 0,
                test: bits & 4 != 0,
            });
        step.ok_or_else(|| {
            format!(
                "`{text}` is not a wave step. Use the letters T, S, P, N (triangle, saw, pulse, \
                 noise), `-` (no wave) or `.` (the wave of the knob), then r, y, t (ring, sync, \
                 test), for example `TPr`."
            )
        })
    }
}

/// A step of the pitch table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PitchStep {
    /// Semitones from the note, -48 to 48.
    Offset(i8),
    /// A fixed key, 0 to 127.
    Key(u8),
    /// The held key with this place from the lowest one, 0 to 7. With fewer keys, the count starts
    /// again. Only the voice mode "Mono" has held keys: the others play the note.
    Held(u8),
}

impl Default for PitchStep {
    fn default() -> Self {
        Self::Offset(0)
    }
}

impl TableStep for PitchStep {
    fn clamped(self) -> Self {
        match self {
            Self::Offset(semitones) => Self::Offset(semitones.clamp(-MAX_OFFSET, MAX_OFFSET)),
            Self::Key(key) => Self::Key(key.min(127)),
            Self::Held(place) => Self::Held(place.min(HELD_KEYS - 1)),
        }
    }
}

impl fmt::Display for PitchStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offset(semitones) => write!(f, "{semitones:+}"),
            Self::Key(key) => write!(f, "={key}"),
            Self::Held(place) => write!(f, "k{}", place + 1),
        }
    }
}

/// Read a number of digits only, up to `highest`.
fn number(text: &str, highest: u16) -> Option<u16> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let value = digits.then(|| text.parse().ok())??;
    (value <= highest).then_some(value)
}

/// Read a number with its sign, from `-highest` to `highest`.
fn signed(text: &str, highest: u16) -> Option<i16> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => (-1, digits),
        None => (1, text.strip_prefix('+')?),
    };
    let value = i16::try_from(number(digits, highest)?).ok()?;
    Some(sign * value)
}

impl FromStr for PitchStep {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let step = if let Some(key) = text.strip_prefix('=') {
            number(key, 127).map(|key| Self::Key(key as u8))
        } else if let Some(place) = text.strip_prefix('k') {
            number(place, u16::from(HELD_KEYS))
                .filter(|place| *place > 0)
                .map(|place| Self::Held(place as u8 - 1))
        } else {
            signed(text, MAX_OFFSET as u16).map(|semitones| Self::Offset(semitones as i8))
        };
        step.ok_or_else(|| {
            format!(
                "`{text}` is not a pitch step. Use `+7` or `-12` (semitones from the note, at most \
                 {MAX_OFFSET}), `=36` (a fixed key, 0 to 127) or `k1` to `k{HELD_KEYS}` (a held key)."
            )
        })
    }
}

/// What a pulse or cutoff step does at each of its moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RampChange {
    /// Set the value.
    Set(u16),
    /// Add to the value.
    Add(i16),
}

/// A step of a table whose value goes from 0 to `TOP`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RampStep<const TOP: u16> {
    /// The change at each move.
    pub change: RampChange,
    /// The moves of the step, 1 to [`MAX_MOVES`].
    pub moves: u8,
}

/// A step of the pulse table: 0 to 4095 are the 12 bits of the pulse width.
pub type PulseStep = RampStep<4_095>;

/// A step of the cutoff table: 0 to 2047 are the 11 bits of the cutoff.
pub type CutoffStep = RampStep<2_047>;

impl<const TOP: u16> RampStep<TOP> {
    /// The most that a move can add.
    pub const HIGHEST_ADD: u16 = TOP / 2;

    /// Give `value` after a move of this step. The value stops at the ends of its range.
    #[must_use]
    pub fn moved(self, value: u16) -> u16 {
        match self.change {
            RampChange::Set(value) => value.min(TOP),
            RampChange::Add(add) => value.saturating_add_signed(add).min(TOP),
        }
    }

    fn in_range(self) -> Self {
        let highest = Self::HIGHEST_ADD as i16;
        Self {
            change: match self.change {
                RampChange::Set(value) => RampChange::Set(value.min(TOP)),
                RampChange::Add(add) => RampChange::Add(add.clamp(-highest, highest)),
            },
            moves: self.moves.max(1),
        }
    }
}

impl<const TOP: u16> Default for RampStep<TOP> {
    fn default() -> Self {
        Self {
            change: RampChange::Add(0),
            moves: 1,
        }
    }
}

impl TableStep for PulseStep {
    fn clamped(self) -> Self {
        self.in_range()
    }

    fn moves(self) -> u8 {
        self.moves
    }
}

impl TableStep for CutoffStep {
    const HAS_OSCILLATORS: bool = false;

    fn clamped(self) -> Self {
        self.in_range()
    }

    fn moves(self) -> u8 {
        self.moves
    }
}

impl<const TOP: u16> fmt::Display for RampStep<TOP> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.change {
            RampChange::Set(value) => write!(f, "={value}")?,
            RampChange::Add(add) => write!(f, "{add:+}")?,
        }
        if self.moves > 1 {
            write!(f, "*{}", self.moves)?;
        }
        Ok(())
    }
}

impl<const TOP: u16> FromStr for RampStep<TOP> {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (change, moves) = text.split_once('*').unwrap_or((text, "1"));
        let change = match change.strip_prefix('=') {
            Some(value) => number(value, TOP).map(RampChange::Set),
            None => signed(change, Self::HIGHEST_ADD).map(RampChange::Add),
        };
        let moves = number(moves, u16::from(MAX_MOVES)).filter(|moves| *moves > 0);
        change
            .zip(moves)
            .map(|(change, moves)| Self {
                change,
                moves: moves as u8,
            })
            .ok_or_else(|| {
                format!(
                    "`{text}` is not a step. Use `={TOP}` (set 0 to {TOP}) or `+24*40` (add -{add} \
                     to {add} at each move, for 1 to {MAX_MOVES} moves).",
                    add = Self::HIGHEST_ADD
                )
            })
    }
}
