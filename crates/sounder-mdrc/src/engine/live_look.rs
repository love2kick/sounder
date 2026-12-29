//! The look of the window at the engine: which chip it shows, and its live values.

use super::{CHIPS, MdrcEngine};
use crate::Chip;
use crate::live::LiveWriter;
use crate::probe::{Probe, SCOPES};

/// The state of the look. It takes its memory with the engine.
pub(super) struct LiveLook {
    /// A window looks.
    is_on: bool,
    /// The chip that the window shows.
    chip: usize,
    probe: Box<Probe>,
}

impl LiveLook {
    pub(super) fn new() -> Self {
        Self {
            is_on: false,
            chip: 0,
            probe: Box::new(Probe::new()),
        }
    }

    /// Give the chip that the window shows and the probe, or `None` while no window looks.
    pub(super) fn watched(&mut self) -> Option<(usize, &mut Probe)> {
        self.is_on.then_some((self.chip, &mut *self.probe))
    }
}

impl MdrcEngine {
    /// Start or end the work for the window.
    pub(super) fn set_watched(&mut self, on: bool) {
        self.look.is_on = on;
        self.look.probe.clear();
    }

    /// Select the chip that the window shows: the one with the newest note, or the first one that
    /// still sounds.
    pub(super) fn select_shown_chip(&mut self) {
        if !self.look.is_on {
            return;
        }
        let chips = self.bank.chips();
        let sounds = |chip: &usize| !chips[*chip].is_silent();
        // Without a sound the window keeps the last chip.
        let shown = std::iter::once(self.newest).chain(0..CHIPS).find(sounds);
        if let Some(shown) = shown.filter(|chip| *chip != self.look.chip) {
            self.look.chip = shown;
            self.look.probe.restart();
        }
    }

    /// Write the live values (see [`crate::LiveSound`]).
    pub(super) fn write_live_values(&mut self, out: &mut [f32]) {
        let Some(mut writer) = LiveWriter::new(out) else {
            return;
        };
        let chips = self.bank.chips();
        for (index, chip) in chips.iter().enumerate() {
            let level = chip.envelope_levels().into_iter().fold(0.0, f32::max);
            writer.chip(index, level);
        }
        let shown = self.look.chip;
        let chip = &chips[shown];
        writer.levels(chip.envelope_levels(), chip.filter_values());
        writer.steps(self.runs[shown].steps());
        let sounds = scopes_that_sound(chip);
        self.look
            .probe
            .take(|index, points| writer.scope(index, points.filter(|_| sounds[index])));
    }
}

/// Tell which voices sound, and if the output does.
fn scopes_that_sound(chip: &Chip) -> [bool; SCOPES] {
    std::array::from_fn(|index| {
        if index + 1 == SCOPES {
            !chip.is_silent()
        } else {
            !chip.is_voice_silent(index)
        }
    })
}

#[cfg(test)]
mod tests;
