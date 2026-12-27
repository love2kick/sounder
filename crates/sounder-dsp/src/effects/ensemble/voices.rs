//! The voices of the chorus and ensemble effect: their places in the cycle of the LFO,
//! and the read positions in the delay lines.

use std::f32::consts::TAU;

use super::{ENSEMBLE_FAST, FractionalDelay, VIBRATO};

/// The most voices of each side.
pub const MAX_VOICES: usize = 8;

/// The frames from one calculated delay of a voice to the next one.
const STEP_FRAMES: u32 = 16;

/// The voices of each side and the LFO that moves them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Voices {
    count: usize,
    /// The part of the cycle from one voice to the next.
    spacing: f32,
    mode: usize,
    is_triangle: bool,
    /// Tells if the mode gives the number of the voices, as before project version 45.
    is_auto: bool,
}

impl Voices {
    /// Give the voices for the values of the mode, of the number of voices (0 is
    /// Auto) and of the shape.
    pub fn new(mode: f32, count: f32, shape: f32) -> Self {
        let mode = mode as usize;
        let wanted = count as usize;
        let is_auto = wanted == 0 || mode == VIBRATO as usize;
        let (count, spacing) = match mode {
            _ if !is_auto => {
                let count = wanted.min(MAX_VOICES);
                (count, 1.0 / count as f32)
            }
            0 => (2, 0.25),
            1 => (3, 1.0 / 3.0),
            _ => (1, 0.0),
        };
        Self {
            count,
            spacing,
            mode,
            is_triangle: shape >= 0.5,
            is_auto,
        }
    }

    /// The number of voices of each side.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Tell if the voices make the vibrato, which has no dry sound.
    pub fn is_vibrato(&self) -> bool {
        self.mode == VIBRATO as usize
    }

    /// The gain of the mean of the voices.
    ///
    /// Voices with their own delays do not add up in phase, so the mean of many voices is
    /// quiet. The gain brings half of the loss back: the bass, which adds up in phase, gets
    /// not more than 3 dB louder.
    pub fn gain(&self) -> f32 {
        if self.is_auto || self.count <= 2 {
            1.0
        } else {
            (self.count as f32 / 2.0).powf(0.25)
        }
    }

    /// Give how far the right side runs ahead in cycles.
    #[inline]
    pub fn ahead(&self, spread: f32) -> f32 {
        // At 100 % it starts half a voice spacing later, for a wide image.
        0.5 * self.spacing.max(0.25) * spread
    }

    /// Give the place of a voice in the cycle. The right side has the place `side_offset`.
    #[inline]
    pub fn place(&self, side_offset: f32, voice: usize) -> f32 {
        side_offset + voice as f32 * self.spacing
    }

    /// Give the LFO of a voice from -1 to 1 at the `phase` of the slow and of the fast LFO.
    #[inline]
    pub fn lfo(&self, phase: (f32, f32), place: f32) -> f32 {
        let slow = self.wave(phase.0 + place);
        if self.mode == 1 {
            0.8 * slow + 0.2 * self.wave(phase.1 + place)
        } else {
            slow
        }
    }

    #[inline]
    fn wave(&self, phase: f32) -> f32 {
        if self.is_triangle {
            1.0 - 4.0 * ((phase + 0.25).fract() - 0.5).abs()
        } else {
            (phase * TAU).sin()
        }
    }
}

/// The values that move the voices in one frame.
#[derive(Debug, Clone, Copy)]
pub(super) struct Clock {
    /// The phases of the slow and of the fast LFO.
    pub(super) phase: (f32, f32),
    /// The step of the slow phase for each frame.
    pub(super) step: f32,
    /// The value of Spread.
    pub(super) spread: f32,
    /// The delay without the LFO in frames.
    pub(super) center: f32,
    /// The largest movement in frames.
    pub(super) swing: f32,
}

impl Clock {
    /// Give the delay in frames of a voice after `frames` more frames.
    #[inline]
    fn delay(&self, voices: &Voices, place: f32, frames: f32) -> f32 {
        let step = self.step * frames;
        let phase = (self.phase.0 + step, self.phase.1 + step * ENSEMBLE_FAST);
        self.center + self.swing * voices.lfo(phase, place)
    }
}

/// The voices with their read positions.
///
/// The voices of older projects calculate each frame, for the same samples. The others
/// calculate each [`STEP_FRAMES`] frames and go in a line between, so 8 voices cost little.
#[derive(Debug, Clone, Copy)]
pub(super) struct Player {
    pub(super) voices: Voices,
    /// The delay of each voice of each side in frames, and its step for each frame.
    delays: [[(f32, f32); MAX_VOICES]; 2],
    /// The frames until the next calculation.
    countdown: u32,
    is_new: bool,
}

impl Player {
    pub(super) fn new(voices: Voices) -> Self {
        Self {
            voices,
            delays: [[(0.0, 0.0); MAX_VOICES]; 2],
            countdown: 0,
            is_new: true,
        }
    }

    /// Give the delays of the voices of a side in frames.
    #[cfg(test)]
    pub(super) fn delays_of(&self, side: usize) -> [f32; MAX_VOICES] {
        self.delays[side].map(|(delay, _)| delay)
    }

    /// Give the mean of the voices of each side.
    #[inline]
    pub(super) fn read(&mut self, lines: &[FractionalDelay; 2], clock: &Clock) -> (f32, f32) {
        if self.voices.is_auto && !self.voices.is_triangle {
            return self.read_exact(lines, clock);
        }
        if self.countdown == 0 {
            self.countdown = STEP_FRAMES;
            self.aim(clock);
        }
        self.countdown -= 1;
        let count = self.voices.count;
        let mut sides = [0.0; 2];
        for ((sum, line), delays) in sides.iter_mut().zip(lines).zip(&mut self.delays) {
            for (delay, step) in &mut delays[..count] {
                *sum += line.read(*delay).0;
                *delay += *step;
            }
        }
        let part = 1.0 / count as f32;
        (sides[0] * part, sides[1] * part)
    }

    /// Give the mean of the voices of each side with the formula of older projects.
    #[inline]
    fn read_exact(&self, lines: &[FractionalDelay; 2], clock: &Clock) -> (f32, f32) {
        match self.voices.mode {
            0 => self.read_voices::<2, false>(lines, clock),
            1 => self.read_voices::<3, true>(lines, clock),
            _ => self.read_voices::<1, false>(lines, clock),
        }
    }

    /// As [`Player::read_exact`] for `N` voices with or without the fast LFO: the compiler
    /// knows both, so the inner loop has no branch.
    #[inline]
    fn read_voices<const N: usize, const HAS_FAST: bool>(
        &self,
        lines: &[FractionalDelay; 2],
        clock: &Clock,
    ) -> (f32, f32) {
        let ahead = self.voices.ahead(clock.spread);
        let read = |line: &FractionalDelay, offset: f32| {
            let mut sum = 0.0;
            for voice in 0..N {
                let place = self.voices.place(offset, voice);
                let mut lfo = ((clock.phase.0 + place) * TAU).sin();
                if HAS_FAST {
                    lfo = 0.8 * lfo + 0.2 * ((clock.phase.1 + place) * TAU).sin();
                }
                sum += line.read(clock.center + clock.swing * lfo).0;
            }
            sum / N as f32
        };
        (read(&lines[0], 0.0), read(&lines[1], ahead))
    }

    /// Calculate where each voice goes in the next frames.
    fn aim(&mut self, clock: &Clock) {
        let voices = self.voices;
        for (side, delays) in self.delays.iter_mut().enumerate() {
            let offset = side as f32 * voices.ahead(clock.spread);
            for (voice, (delay, step)) in delays[..voices.count].iter_mut().enumerate() {
                let place = voices.place(offset, voice);
                if self.is_new {
                    *delay = clock.delay(&voices, place, 0.0);
                }
                let to = clock.delay(&voices, place, STEP_FRAMES as f32);
                *step = (to - *delay) / STEP_FRAMES as f32;
            }
        }
        self.is_new = false;
    }
}
