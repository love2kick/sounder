//! The frame tables: short lists of steps that change a note on the frames of the frame clock.
//!
//! The music programs of the computer changed the registers of the chip 50 or 60 times in one
//! second. A table does the same: wave, pitch, pulse width and cutoff have one [`Table`] each. The
//! engine plays them (`engine/table_run.rs`), and `text.rs` keeps them in the state of the synth.

mod steps;
mod text;

pub use steps::{
    CutoffStep, MAX_MOVES, MAX_OFFSET, PitchStep, PulseStep, RampChange, RampStep, TableStep,
    WaveStep,
};
pub use text::{FRAME_TABLES_WORD, decode_frame_tables, encode_frame_tables, replace_frame_tables};

use crate::VOICES;

/// The most steps of a table.
pub const MAX_STEPS: usize = 64;

/// The highest speed setting: the frames of one move of a table.
pub const MAX_SPEED: u8 = 16;

/// The mask of all three oscillators.
pub const ALL_OSCILLATORS: u8 = (1 << VOICES) - 1;

/// The settings of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableSettings {
    /// The frames for each move of the table, 1 to [`MAX_SPEED`].
    pub speed: u8,
    /// The step (from 0) that comes after the last one. Without it, the last step holds.
    pub loop_step: Option<u8>,
    /// The step (from 0) that the note end jumps to. While the note holds, the steps from here on
    /// do not play. Without it, the note end changes nothing.
    pub release: Option<u8>,
    /// The oscillators that follow the table: bit 0 is oscillator 1. The cutoff table ignores it.
    pub oscillators: u8,
}

impl Default for TableSettings {
    fn default() -> Self {
        Self {
            speed: 1,
            loop_step: None,
            release: None,
            oscillators: ALL_OSCILLATORS,
        }
    }
}

/// A frame table with 0 to [`MAX_STEPS`] steps. It has a fixed size, so the audio thread can
/// exchange it without an allocation. A table without steps is off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Table<T> {
    /// The steps. The places after the last step have the default.
    steps: [T; MAX_STEPS],
    count: u8,
    settings: TableSettings,
}

impl<T: TableStep> Default for Table<T> {
    fn default() -> Self {
        Self {
            steps: [T::default(); MAX_STEPS],
            count: 0,
            settings: TableSettings::default(),
        }
    }
}

impl<T: TableStep> Table<T> {
    /// Make a table from its first [`MAX_STEPS`] steps.
    ///
    /// Values out of range stop at the end of their range. A loop or a release step after the last
    /// step goes away. Without steps, the settings are the defaults.
    pub fn new(steps: &[T], settings: TableSettings) -> Self {
        let mut table = Self::default();
        for (slot, step) in table.steps.iter_mut().zip(steps) {
            *slot = step.clamped();
            table.count += 1;
        }
        if table.count > 0 {
            let mask = settings.oscillators & ALL_OSCILLATORS;
            let inside = |step: &u8| *step < table.count;
            table.settings = TableSettings {
                speed: settings.speed.clamp(1, MAX_SPEED),
                loop_step: settings.loop_step.filter(inside),
                release: settings.release.filter(inside),
                oscillators: if mask == 0 || !T::HAS_OSCILLATORS {
                    ALL_OSCILLATORS
                } else {
                    mask
                },
            };
        }
        table
    }

    /// Give the steps.
    pub fn steps(&self) -> &[T] {
        &self.steps[..usize::from(self.count)]
    }

    /// Give the settings.
    pub fn settings(&self) -> TableSettings {
        self.settings
    }

    /// Tell if the table has no steps: it is off.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Tell if oscillator `osc` (from 0) follows the table.
    pub fn has_oscillator(&self, osc: usize) -> bool {
        self.settings.oscillators >> osc & 1 != 0
    }

    /// Give the step that comes after `step`, or `None` if `step` holds. `released` tells if the
    /// note ended.
    ///
    /// The release step cuts the table into the part of the held note and the part of its end. The
    /// loop plays only in the part that has its step.
    pub fn after(&self, step: u8, released: bool) -> Option<u8> {
        let part = match (self.settings.release, released) {
            (Some(release), true) => release..self.count,
            (Some(release), false) if release > 0 => 0..release,
            _ => 0..self.count,
        };
        if step + 1 < part.end {
            return Some(step + 1);
        }
        self.settings.loop_step.filter(|step| part.contains(step))
    }
}

/// The four frame tables of a sound.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameTables {
    /// The waves of the oscillators.
    pub wave: Table<WaveStep>,
    /// The pitches of the oscillators.
    pub pitch: Table<PitchStep>,
    /// The pulse widths of the oscillators.
    pub pulse: Table<PulseStep>,
    /// The cutoff of the filter.
    pub cutoff: Table<CutoffStep>,
}

impl FrameTables {
    /// Tell if all tables are off.
    pub fn is_empty(&self) -> bool {
        self.wave.is_empty()
            && self.pitch.is_empty()
            && self.pulse.is_empty()
            && self.cutoff.is_empty()
    }
}

#[cfg(test)]
mod tests;
