//! The filter of the devices Filter and Auto filter.
//!
//! [`FilterCore`] runs one of the types of [`TYPES`] on a stereo sound, with a
//! soft drive before it ([`SoftDrive`]). The device gives the cutoff and the
//! resonance:
//!
//! - The four old types with 12 dB/octave take coefficients that the device
//!   calculates ([`FilterCore::process_exact`]). They keep the samples of older projects.
//! - All others take a target every [`STEP_FRAMES`] frames ([`FilterCore::aim`])
//!   and go there in a line, so a fast movement has no steps.
//!
//! A new type or slope plays together with the old one for a short cross-fade.

use super::flush_tiny;
use crate::filter::kind::formant_coefficients;
use crate::filter::{
    CombCoefficients, Formant, FormantCoefficients, Gliding, Svf, SvfCoefficients, SvfTap, damping,
};
use crate::param::{ParamInfo, Unit};
use comb::CombSide;
use drive::SoftDrive;

mod comb;
mod drive;
mod response;

pub(crate) use crate::filter::FilterKind;
pub use response::Shape;

/// The names of the filter types: first the old ones, then the ones of project version 44.
pub(super) const TYPES: &[&str] = &[
    "Low-pass",
    "High-pass",
    "Band-pass",
    "Notch",
    "Comb +",
    "Comb -",
    "Vowel",
];

/// The number of the types before project version 44.
const OLD_TYPES: usize = 4;

/// The number of frames between two targets of the coefficients.
pub(super) const STEP_FRAMES: u32 = 8;

/// The length of the cross-fade after a change of the type or the slope in seconds.
const FADE_SECONDS: f32 = 0.01;

/// The cutoff in Hz and the resonance of the left and of the right side.
pub(super) type Sides = [(f32, f32); 2];

/// Give the parameter of the type. `has_all` is `false` for a device of an older project whose
/// type a modulator, a MIDI controller or a key moves: it keeps the range of the old types.
pub(super) const fn type_param(has_all: bool) -> ParamInfo {
    let names = if has_all {
        TYPES
    } else {
        TYPES.split_at(OLD_TYPES).0
    };
    ParamInfo::stepped("Type", names, 0)
}

/// The parameter of the slope.
pub(super) const SLOPE_PARAM: ParamInfo = ParamInfo::stepped("Slope", &["12 dB", "24 dB"], 0);

/// The parameter of the drive in dB. 0 dB is off.
pub(super) const DRIVE_PARAM: ParamInfo =
    ParamInfo::linear("Drive", 0.0, 24.0, 0.0, Unit::Decibels);

/// Give the filter for the steps of the type and of the slope.
pub(super) fn kind(type_step: f32, slope_step: f32) -> FilterKind {
    let is_steep = slope_step >= 0.5;
    match type_step as usize {
        1 => FilterKind::Svf(SvfTap::High, is_steep),
        2 => FilterKind::Svf(SvfTap::Band, is_steep),
        3 => FilterKind::Svf(SvfTap::Notch, is_steep),
        4 => FilterKind::Comb(false),
        5 => FilterKind::Comb(true),
        6 => FilterKind::Formant,
        _ => FilterKind::Svf(SvfTap::Low, is_steep),
    }
}

/// Give the output of one of the four old filters, or `None` for a new one.
fn old_tap(kind: FilterKind) -> Option<SvfTap> {
    match kind {
        FilterKind::Svf(tap, false) => Some(tap),
        _ => None,
    }
}

/// One filter for both sides.
#[derive(Debug, Clone)]
struct Voice {
    kind: FilterKind,
    sides: [Side; 2],
}

/// The states and the coefficients of one side of a [`Voice`].
#[derive(Debug, Clone)]
struct Side {
    /// The stage with the resonance and the one without it (24 dB/octave).
    stages: [Svf; 2],
    slopes: Gliding<[SvfCoefficients; 2]>,
    formant: Formant,
    vowel: Gliding<FormantCoefficients>,
    comb: CombSide,
}

impl Side {
    fn new(rate: f32) -> Self {
        Self {
            stages: [Svf::new(); 2],
            slopes: Gliding::new([SvfCoefficients::default(); 2]),
            formant: Formant::default(),
            vowel: Gliding::new(FormantCoefficients::default()),
            comb: CombSide::new(rate),
        }
    }
}

impl Voice {
    fn new(kind: FilterKind, rate: f32) -> Self {
        Self {
            kind,
            sides: [Side::new(rate), Side::new(rate)],
        }
    }

    /// Go to new values in a line. `is_start` sets them at once.
    fn aim(&mut self, values: &Sides, is_start: bool, rate: f32) {
        for (side, (cutoff, resonance)) in self.sides.iter_mut().zip(values) {
            match self.kind {
                FilterKind::Comb(negative) => {
                    let to = CombCoefficients::new(*cutoff, *resonance, negative, 0.0, rate);
                    side.comb.aim(to, is_start);
                }
                FilterKind::Formant => {
                    let to = formant_coefficients(*cutoff, *resonance, rate);
                    if is_start {
                        side.vowel = Gliding::new(to);
                    } else {
                        side.vowel.aim(to, STEP_FRAMES);
                    }
                }
                _ => {
                    let to = SvfCoefficients::pair(*cutoff, damping(*resonance), rate);
                    if is_start {
                        side.slopes = Gliding::new(to);
                    } else {
                        side.slopes.aim(to, STEP_FRAMES);
                    }
                }
            }
        }
    }

    /// Start as a filter of `kind`. It takes the sound of `from` if both
    /// have the same first stage, else it starts empty.
    fn begin(&mut self, kind: FilterKind, from: &Self) {
        self.kind = kind;
        self.clear();
        if matches!(kind, FilterKind::Svf(..)) && matches!(from.kind, FilterKind::Svf(..)) {
            for (side, from) in self.sides.iter_mut().zip(&from.sides) {
                side.stages[0] = from.stages[0];
            }
        }
    }

    /// Filter a frame.
    #[inline]
    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let mut out = input;
        match self.kind {
            FilterKind::Comb(_) => {
                for (x, side) in out.iter_mut().zip(&mut self.sides) {
                    *x = side.comb.process(*x);
                }
            }
            FilterKind::Formant => {
                for (x, side) in out.iter_mut().zip(&mut self.sides) {
                    *x = side.formant.process_with(*x, side.vowel.next());
                }
            }
            FilterKind::Svf(tap, is_steep) => {
                for (x, side) in out.iter_mut().zip(&mut self.sides) {
                    let c = side.slopes.next();
                    *x = tap.pick(side.stages[0].process_with(*x, &c[0]));
                    if is_steep {
                        *x = tap.pick(side.stages[1].process_with(*x, &c[1]));
                    }
                }
            }
            // The devices do not have the other types of the synths.
            _ => {}
        }
        out
    }

    /// Tell if no sound is in the filter.
    fn is_clear(&self) -> bool {
        self.sides.iter().all(|side| match self.kind {
            FilterKind::Comb(_) => side.comb.is_clear(),
            FilterKind::Formant => side.formant.is_clear(),
            _ => side.stages.iter().all(Svf::is_clear),
        })
    }

    /// Tell if a sound that a person can hear waits in the filter.
    fn has_echo(&self) -> bool {
        matches!(self.kind, FilterKind::Comb(_)) && self.sides.iter().any(|s| s.comb.has_sound())
    }

    fn clear(&mut self) {
        for side in &mut self.sides {
            side.stages = [Svf::new(); 2];
            side.formant.reset();
            side.comb.clear();
        }
    }
}

/// The filter of a device: see the notes of the module.
#[derive(Debug, Clone)]
pub(crate) struct FilterCore {
    rate: f32,
    /// The filter that plays, and the one that comes in during a cross-fade.
    now: Voice,
    next: Voice,
    /// The part of `next` in the output while a cross-fade runs.
    part: Option<f32>,
    /// The type that the device asks for.
    wanted: FilterKind,
    /// The old type before the last change between two old ones, and the part
    /// of the new one: they share one state.
    old: (SvfTap, f32),
    /// The change of a part for each frame.
    step: f32,
    drive: SoftDrive,
}

impl FilterCore {
    /// Make a filter with a drive in dB for a sample rate in Hz. Not in the audio
    /// thread: it allocates the lines of the combs.
    pub(super) fn new(kind: FilterKind, drive: f32, rate: f32) -> Self {
        Self {
            rate,
            now: Voice::new(kind, rate),
            next: Voice::new(kind, rate),
            part: None,
            wanted: kind,
            old: (SvfTap::Low, 1.0),
            step: 1.0 / (FADE_SECONDS * rate).max(1.0),
            drive: SoftDrive::new(drive),
        }
    }

    /// Set the drive in dB.
    pub(super) fn set_drive(&mut self, db: f32) {
        self.drive.set(db);
    }

    /// Tell if the drive works.
    pub(super) fn is_driven(&self) -> bool {
        self.drive.is_on()
    }

    /// Ask for a filter. A change between two of the old filters comes at once: it
    /// fades, or jumps with `jumps`. For another change the device calls [`Self::change`]
    /// when [`Self::must_change`] tells it.
    pub(super) fn want(&mut self, kind: FilterKind, jumps: bool) {
        if kind == self.wanted {
            return;
        }
        self.wanted = kind;
        if self.is_exact()
            && old_tap(kind).is_some()
            && let Some(last) = old_tap(self.now.kind)
        {
            self.old = (last, if jumps { 1.0 } else { 0.0 });
            self.now.kind = kind;
        }
    }

    /// Tell if one of the old filters plays alone: the device calls [`Self::process_exact`].
    #[inline]
    pub(super) fn is_exact(&self) -> bool {
        self.part.is_none() && old_tap(self.now.kind).is_some()
    }

    /// Tell if another filter must come in now.
    #[inline]
    pub(super) fn must_change(&self) -> bool {
        self.wanted != self.now.kind && self.part.is_none() && self.old.1 >= 1.0
    }

    /// Start the cross-fade to the filter that the device asked for, with the values of now.
    pub(super) fn change(&mut self, values: &Sides) {
        if self.is_exact() {
            self.now.aim(values, true, self.rate);
        }
        self.next.begin(self.wanted, &self.now);
        self.next.aim(values, true, self.rate);
        self.part = Some(0.0);
    }

    /// Start with the values of now, without a movement.
    pub(super) fn start(&mut self, values: &Sides) {
        self.now.aim(values, true, self.rate);
    }

    /// Go to new values in [`STEP_FRAMES`] frames.
    pub(super) fn aim(&mut self, values: &Sides) {
        self.now.aim(values, false, self.rate);
        if self.part.is_some() {
            self.next.aim(values, false, self.rate);
        }
    }

    /// Filter a frame with an old filter and the coefficients of both sides.
    #[inline]
    pub(super) fn process_exact(
        &mut self,
        left: f32,
        right: f32,
        c: &[SvfCoefficients; 2],
    ) -> (f32, f32) {
        let mut out = self.driven(left, right);
        let tap = old_tap(self.now.kind).unwrap_or(SvfTap::Low);
        let (last, part) = self.old;
        for ((x, side), c) in out.iter_mut().zip(&mut self.now.sides).zip(c) {
            let all = side.stages[0].process_with(*x, c);
            *x = if part < 1.0 {
                last.pick(all) * (1.0 - part) + tap.pick(all) * part
            } else {
                tap.pick(all)
            };
        }
        self.old.1 = (part + self.step).min(1.0);
        (out[0], out[1])
    }

    /// Tell if [`Self::run_plain`] gives the samples of [`Self::process_exact`].
    pub(super) fn is_plain(&self) -> bool {
        self.is_exact() && self.old.1 >= 1.0 && self.wanted == self.now.kind && !self.drive.is_on()
    }

    /// Filter a block with an old filter whose coefficients do not change, and mix it.
    pub(super) fn run_plain(
        &mut self,
        frames: &mut [(f32, f32)],
        c: &[SvfCoefficients; 2],
        amount: f32,
    ) {
        // One loop for each output: the choice costs no time in a loop.
        match old_tap(self.now.kind).unwrap_or(SvfTap::Low) {
            SvfTap::Low => self.run_tap(frames, c, amount, |out| SvfTap::Low.pick(out)),
            SvfTap::High => self.run_tap(frames, c, amount, |out| SvfTap::High.pick(out)),
            SvfTap::Band => self.run_tap(frames, c, amount, |out| SvfTap::Band.pick(out)),
            SvfTap::Notch => self.run_tap(frames, c, amount, |out| SvfTap::Notch.pick(out)),
        }
    }

    #[inline]
    fn run_tap(
        &mut self,
        frames: &mut [(f32, f32)],
        c: &[SvfCoefficients; 2],
        amount: f32,
        pick: impl Fn(crate::filter::SvfOutput) -> f32,
    ) {
        let [mut left, mut right] = [0, 1].map(|n: usize| self.now.sides[n].stages[0]);
        for frame in frames {
            let wet = (
                pick(left.process_with(frame.0, &c[0])),
                pick(right.process_with(frame.1, &c[1])),
            );
            *frame = super::mix(*frame, wet, amount);
        }
        self.now.sides[0].stages[0] = left;
        self.now.sides[1].stages[0] = right;
    }

    /// Filter a frame while [`Self::is_exact`] is `false`.
    #[inline]
    pub(super) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let input = self.driven(left, right);
        let mut out = self.now.process(input);
        if let Some(part) = self.part {
            let part = (part + self.step).min(1.0);
            // The line of a new comb is empty: a full sound would come out of it with a step.
            let level = match self.next.kind {
                FilterKind::Comb(_) => part,
                _ => 1.0,
            };
            let next = self.next.process(input.map(|x| x * level));
            out = [0, 1].map(|n: usize| out[n] + (next[n] - out[n]) * part);
            self.part = Some(part);
            if part >= 1.0 {
                std::mem::swap(&mut self.now, &mut self.next);
                self.part = None;
            }
        }
        (flush_tiny(out[0]), flush_tiny(out[1]))
    }

    /// Give a frame after the drive.
    #[inline]
    fn driven(&mut self, left: f32, right: f32) -> [f32; 2] {
        if self.drive.is_on() {
            [self.drive.process(0, left), self.drive.process(1, right)]
        } else {
            [left, right]
        }
    }

    /// Tell if no sound is in the filter, no change waits and no fade runs.
    pub(super) fn is_clear(&self) -> bool {
        self.part.is_none()
            && self.old.1 >= 1.0
            && self.wanted == self.now.kind
            && self.now.is_clear()
            && self.drive.is_clear()
    }

    /// Tell if a sound that a person can hear waits in a comb.
    pub(super) fn has_echo(&self) -> bool {
        self.now.has_echo() || self.part.is_some() && self.next.has_echo()
    }

    /// Forget the sound.
    pub(super) fn reset(&mut self) {
        self.now.clear();
        self.next.clear();
        self.drive.reset();
    }
}

#[cfg(test)]
mod tests;
