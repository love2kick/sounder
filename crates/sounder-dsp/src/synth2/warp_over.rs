//! Two times oversampling of the warps with corners (PWM, Flip, Mirror,
//! Remap and Phase dist).
//!
//! A corner makes harmonics without an end. The BLEP and the BLAMP of
//! [`super::warp`] take away only a part of the harmonics above half the
//! sample rate, and the rest comes back as aliasing. With the switch on, the
//! oscillator reads the warped wave two times for each frame, with half of
//! the phase increment, and a half-band filter takes away the upper octave.
//!
//! - The filter runs on the sums of the unison copies (mono, left, right),
//!   not on each copy: 16 copies need the same filter as one copy.
//! - A symmetric filter needs frames of the future. The oscillators of such a
//!   voice run [`AHEAD`] frames ahead and all their outputs come from a
//!   history, so the voice has no latency and all oscillators keep their
//!   phases against each other. A note start reads the first frames at once.
//! - An oscillator without a warp with corners keeps its samples: the
//!   history only delays them. An oscillator that modulates an oversampled one
//!   (FM, AM, RM, a phase link) gives a sample for both half frames.
//! - A note keeps the mode of its start ([`super::voice::SynthVoice::over`]): a move of
//!   the switch does not change a note that sounds. A note that starts in a voice
//!   that still sounds (mono) moves the phases, so the wave goes on.

use super::frame::Frame;
use super::osc::OscControl;
use super::osc_run::{CopyMod, FM_DEPTH, NOISE_INCREMENT, next_sub};
use super::route::VoiceState;
use super::voice::SynthVoice;
use super::warp::{NOISE_SOURCE, TableRef, Warper, WaveRead};
use super::{MAX_UNISON, OSCILLATORS};
use sounder_core::route::Node;

/// The number of tap pairs of the half-band filter: the filter has
/// `4 * REACH - 1` taps at the double rate.
const REACH: usize = 14;

/// The frames that the oscillators of an oversampled voice run ahead of the output.
pub(super) const AHEAD: usize = REACH - 1;

/// The frames of a history.
const LENGTH: usize = 2 * REACH;

/// The shape of the Kaiser window: the filter stops at -74 dB from 28 kHz at
/// a rate of 48 kHz, the part that folds under 20 kHz.
const KAISER_BETA: f32 = 7.1;

/// The tap pairs of the half-band filter, from the center outwards.
pub(super) type Taps = [f32; REACH];

/// The sums of the unison copies: mono, left, right and an unused lane.
type Lanes = [f32; 4];

/// Make the taps of the half-band filter. The center tap is 0.5, and the
/// sum of all taps is 1.
pub(super) fn taps() -> Taps {
    // The modified Bessel function of order 0.
    let bessel = |x: f32| {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..32 {
            term *= (0.5 * x / k as f32).powi(2);
            sum += term;
        }
        sum
    };
    let mut taps: Taps = std::array::from_fn(|j| {
        let x = (2 * j + 1) as f32;
        let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
        let place = x / LENGTH as f32;
        let window = bessel(KAISER_BETA * (1.0 - place * place).sqrt()) / bessel(KAISER_BETA);
        sign / (std::f32::consts::PI * x) * window
    });
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|tap| *tap *= 0.25 / sum);
    taps
}

/// The last frames of one oscillator.
#[derive(Debug, Clone, Copy)]
struct History {
    /// The samples at the start of each frame.
    whole: [Lanes; LENGTH],
    /// The samples half a frame later. Each one is there two times, `LENGTH`
    /// apart, so the last `LENGTH` samples are always one slice.
    half: [[Lanes; LENGTH]; 2],
    /// The place of the newest frame.
    place: usize,
    /// Tells if the newest half sample is only a copy of the whole one.
    guess: bool,
    /// The number of silent frames in a row, up to `LENGTH`.
    silent: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            whole: [[0.0; 4]; LENGTH],
            half: [[[0.0; 4]; LENGTH]; 2],
            place: 0,
            guess: false,
            silent: LENGTH,
        }
    }
}

impl History {
    /// Write the half sample of the frame at `place`.
    fn set_half(&mut self, place: usize, sample: Lanes) {
        self.half[0][place] = sample;
        self.half[1][place] = sample;
    }

    /// Add a frame: the whole sample and the half sample. Without a half
    /// sample the history takes the middle of the frames around it: it
    /// matters only when a warp with corners starts.
    fn push(&mut self, whole: Lanes, half: Option<Lanes>) {
        if self.guess {
            let last = self.whole[self.place];
            let middle = std::array::from_fn(|i| 0.5 * (last[i] + whole[i]));
            self.set_half(self.place, middle);
        }
        self.place = (self.place + 1) % LENGTH;
        self.whole[self.place] = whole;
        self.guess = half.is_none();
        self.set_half(self.place, half.unwrap_or(whole));
        self.silent = 0;
    }

    /// Add a silent frame. An empty history does nothing.
    fn push_silence(&mut self) {
        if self.silent < LENGTH {
            let silent = self.silent + 1;
            self.push([0.0; 4], Some([0.0; 4]));
            self.silent = silent;
        }
    }

    /// Give the whole sample [`AHEAD`] frames back.
    fn delayed(&self) -> Lanes {
        self.whole[(self.place + LENGTH - AHEAD) % LENGTH]
    }

    /// Give the filtered sample at the time of [`Self::delayed`].
    fn filtered(&self, taps: &Taps) -> Lanes {
        let window = &self.half.as_flattened()[self.place + 1..][..LENGTH];
        let (before, after) = window.split_at(REACH);
        let mut sum = self.delayed().map(|x| 0.5 * x);
        for ((tap, a), b) in taps.iter().zip(before.iter().rev()).zip(after) {
            for lane in 0..4 {
                sum[lane] += tap * (a[lane] + b[lane]);
            }
        }
        sum
    }
}

/// The oversampling state of one voice.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct WarpOver {
    oscs: [History; OSCILLATORS],
    /// The last samples of the sub oscillator and the place of the newest one.
    sub: [f32; REACH],
    sub_place: usize,
    /// The mono samples of the last frame that the oscillators ran: the
    /// sources of the warps, for both half frames.
    mono: [[f32; 2]; OSCILLATORS],
    /// The middle of both sides of that frame: the sources of the phase links.
    middle: [[f32; 2]; OSCILLATORS],
}

/// The oscillator outputs of one frame of an oversampled voice.
pub(super) struct OverFrame {
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) monos: [f32; OSCILLATORS],
    pub(super) sides: [[f32; 2]; OSCILLATORS],
    /// The sub oscillator with its level.
    pub(super) sub: f32,
}

/// The values that the oscillators of a voice read in one frame.
pub(super) struct OverInput<'a, 'b> {
    pub(super) frame: &'a Frame<'a>,
    /// The voice route, for its phase links.
    pub(super) links: Option<&'a VoiceState<'b>>,
    /// The FM amount from oscillator 1 to 2.
    pub(super) fm: f32,
}

/// The settings of the unison copies of one oscillator for one frame.
struct PairMod {
    /// The oscillator and the hard sync (the shift is in `shift`).
    base: CopyMod,
    /// The phase shift for both half frames.
    shift: [f32; 2],
    /// Tells if the half sample is necessary.
    both: bool,
}

/// Give `phase` in the range from 0 to 1.
fn wrap(phase: f32) -> f32 {
    let phase = phase.rem_euclid(1.0);
    // A very small negative phase rounds to 1.
    if phase < 1.0 { phase } else { 0.0 }
}

/// Run the unison copies of one oscillator for one frame like
/// `run_copies_with_mod` of [`super::osc_run`], with the wave function `sample(half, copy,
/// phase, increment)`. Give the sums at the start and in the middle of the frame.
#[inline(always)]
fn run_pairs(
    m: &PairMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    o: &OscControl,
    wrapped: &mut [Option<f32>; MAX_UNISON],
    sample: impl Fn(usize, usize, f32, f32) -> f32,
) -> [Lanes; 2] {
    let copies = &o.copies;
    let mut sums = [[0.0; 4]; 2];
    let mut add = |half: usize, copy: usize, t: f32, increment: f32| {
        let shift = m.shift[half];
        let t = if shift == 0.0 { t } else { wrap(t + shift) };
        let value = sample(half, copy, t, increment);
        sums[half][0] += value * copies.weight[copy];
        sums[half][1] += value * copies.left[copy];
        sums[half][2] += value * copies.right[copy];
    };
    for copy in 0..copies.count.min(MAX_UNISON) {
        let increment = increments[copy];
        let phase = &mut phases[copy];
        add(0, copy, *phase, increment);
        let mut middle = *phase + 0.5 * increment;
        *phase += increment;
        if *phase >= 1.0 {
            *phase -= 1.0;
            if m.base.osc == 0 {
                wrapped[copy] = Some(*phase / increment);
            }
        }
        if m.base.osc == 1
            && m.base.sync
            && let Some(fraction) = wrapped[copy]
        {
            *phase = (fraction * increment).fract();
            if fraction > 0.5 {
                // The restart is before the middle of the frame.
                middle = (fraction - 0.5) * increment;
            }
        }
        if m.both {
            add(1, copy, wrap(middle), increment);
        }
    }
    sums
}

/// Run the unison copies of an oscillator through its warps on `table`, for
/// the sources `source` of both half frames.
fn run_warped_pairs<T: WaveRead>(
    warpers: [Warper<'_, T>; 2],
    spread: f32,
    m: &PairMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    o: &OscControl,
    wrapped: &mut [Option<f32>; MAX_UNISON],
) -> [Lanes; 2] {
    // The oversampled wave has two reads in the time of one: half of the increment.
    let rate = 1.0 / warpers[0].reads;
    run_pairs(
        m,
        phases,
        increments,
        o,
        wrapped,
        |half, copy, t, increment| {
            let amounts = if spread == 0.0 {
                o.warp.amounts
            } else {
                let offset = 0.5 * spread * o.copies.offset[copy];
                o.warp.amounts.map(|a| (a + offset).clamp(0.0, 1.0))
            };
            warpers[half].sample(t, rate * increment, amounts)
        },
    )
}

impl SynthVoice {
    /// Give the oscillators of the next frame with the oversampling, or
    /// `None` if the note plays without it. `reset` tells if the voice was
    /// silent before the note.
    #[inline(never)]
    pub(super) fn next_over(
        &mut self,
        input: &OverInput<'_, '_>,
        state: &mut WarpOver,
        wrapped: &mut [Option<f32>; MAX_UNISON],
        reset: bool,
    ) -> Option<OverFrame> {
        if self.over != self.over_next || (self.over && reset) {
            self.change_over(input, state, wrapped, reset);
        }
        if !self.over {
            return None;
        }
        self.run_ahead(input, state, wrapped);
        let mut out = OverFrame {
            left: 0.0,
            right: 0.0,
            monos: [0.0; OSCILLATORS],
            sides: [[0.0; 2]; OSCILLATORS],
            sub: state.sub[(state.sub_place + 1) % REACH],
        };
        for (osc, history) in state.oscs.iter().enumerate() {
            if history.silent >= LENGTH {
                continue;
            }
            let o = &self.block.oscs[osc];
            let [mono, left, right, _] = if o.needed && o.warp.corners {
                history.filtered(&input.frame.tables.warp_taps)
            } else {
                history.delayed()
            };
            out.monos[osc] = mono;
            out.sides[osc] = [left, right];
            out.left += left;
            out.right += right;
        }
        Some(out)
    }

    /// Change the voice to the mode of the new note.
    fn change_over(
        &mut self,
        input: &OverInput<'_, '_>,
        state: &mut WarpOver,
        wrapped: &mut [Option<f32>; MAX_UNISON],
        reset: bool,
    ) {
        let was_over = self.over && !reset;
        self.over = self.over_next;
        if !self.over {
            if was_over {
                // The phases are ahead of the output: go back.
                self.move_phases(-(AHEAD as f32));
            }
            return;
        }
        *state = WarpOver::default();
        state.mono = self.last_mono.map(|x| [x; 2]);
        // A voice that sounds needs the frames before this one too.
        let frames = if reset {
            AHEAD
        } else {
            self.move_phases(-(REACH as f32));
            REACH + AHEAD
        };
        for _ in 0..frames {
            if self.block.sync {
                *wrapped = [None; MAX_UNISON];
            }
            self.run_ahead(input, state, wrapped);
        }
        if self.block.sync {
            *wrapped = [None; MAX_UNISON];
        }
    }

    /// Move the phases of the oscillators and the sub by `frames` frames.
    fn move_phases(&mut self, frames: f32) {
        for (osc, control) in self.block.oscs.iter().enumerate() {
            if control.needed {
                for (phase, increment) in self.phases[osc].iter_mut().zip(&self.increments[osc]) {
                    *phase = wrap(*phase + frames * increment);
                }
            }
        }
        if self.block.sub > 0.0 {
            let increment = self.block.osc1_increment * self.block.sub_ratio;
            self.sub_phase = wrap(self.sub_phase + frames * increment);
        }
    }

    /// Run the oscillators for one frame, [`AHEAD`] frames before its
    /// output, and write their samples into the histories.
    fn run_ahead(
        &mut self,
        input: &OverInput<'_, '_>,
        state: &mut WarpOver,
        wrapped: &mut [Option<f32>; MAX_UNISON],
    ) {
        let middle = state.middle;
        let mut noise = None;
        for (osc, feeds) in self.feeds(input).into_iter().enumerate() {
            if !self.block.oscs[osc].needed {
                state.oscs[osc].push_silence();
                state.mono[osc] = [0.0; 2];
                state.middle[osc] = [0.0; 2];
                continue;
            }
            let o = &self.block.oscs[osc];
            let both = o.warp.corners || feeds;
            let m = PairMod {
                base: CopyMod {
                    osc,
                    shift: 0.0,
                    sync: self.block.sync,
                },
                shift: phase_shifts(input, osc, state, &middle),
                both,
            };
            // `state.mono` has this frame for an oscillator before this one,
            // else the last frame, as without the oversampling.
            let source = if !o.warp.on {
                ([0.0; 2], 0.0)
            } else {
                // For each read of the wave, as the increment of the oscillator.
                let part = if o.warp.corners { 0.5 } else { 1.0 };
                if o.warp.source == NOISE_SOURCE {
                    let value = *noise.get_or_insert_with(|| self.warp_noise.white());
                    ([value; 2], part * NOISE_INCREMENT)
                } else {
                    let increment = self.increments[o.warp.source][0];
                    (state.mono[o.warp.source], part * increment)
                }
            };
            let [whole, half] = self.run_osc(input, &m, source, wrapped);
            state.oscs[osc].push(whole, both.then_some(half));
            state.mono[osc] = [whole[0], half[0]];
            state.middle[osc] = [whole, half].map(|sums| 0.5 * (sums[1] + sums[2]));
        }
        self.last_mono = state.mono.map(|pair| pair[0]);
        let sub = if self.block.sub > 0.0 {
            next_sub(&mut self.sub_phase, &self.block, input.frame)
        } else {
            0.0
        };
        state.sub_place = (state.sub_place + 1) % REACH;
        state.sub[state.sub_place] = sub;
    }

    /// Run one oscillator with its warps for one frame. `source` is the
    /// source of the warps for both half frames and its phase increment.
    fn run_osc(
        &mut self,
        input: &OverInput<'_, '_>,
        m: &PairMod,
        source: ([f32; 2], f32),
        wrapped: &mut [Option<f32>; MAX_UNISON],
    ) -> [Lanes; 2] {
        let osc = m.base.osc;
        let o = &self.block.oscs[osc];
        let (phases, increments) = (&mut self.phases[osc], &self.increments[osc]);
        let table = input.frame.tables.table(osc, o.table);
        if !o.warp.on {
            return run_pairs(m, phases, increments, o, wrapped, |_, _, t, increment| {
                o.wave.sample(t, increment, o.shape, table)
            });
        }
        let (table, position) = o.wave.warp_table(table, o.shape);
        let remap = &input.frame.tables.remaps[osc];
        let spread = self.block.warp_spread;
        // One loop for each kind of table: the reads need no switch.
        macro_rules! run {
            ($table:expr) => {{
                let warpers = source.0.map(|value| Warper {
                    table: $table,
                    position,
                    modes: o.warp.modes,
                    remap,
                    source: value,
                    source_increment: source.1,
                    reads: if o.warp.corners { 2.0 } else { 1.0 },
                });
                run_warped_pairs(warpers, spread, m, phases, increments, o, wrapped)
            }};
        }
        match table {
            TableRef::User(bank) => run!(bank),
            TableRef::Builtin(table) => run!(table),
            TableRef::Raw(table) => run!(table),
        }
    }

    /// Tell for each oscillator if an oversampled oscillator reads its
    /// signal: then it gives the half samples too.
    fn feeds(&self, input: &OverInput<'_, '_>) -> [bool; OSCILLATORS] {
        let mut feeds = [false; OSCILLATORS];
        for (osc, o) in self.block.oscs.iter().enumerate() {
            if !(o.needed && o.warp.corners) {
                continue;
            }
            feeds[0] |= osc == 1 && input.fm > 0.0;
            if o.warp.reads_source()
                && let Some(feed) = feeds.get_mut(o.warp.source)
            {
                *feed = true;
            }
            if let Some(links) = input.links {
                for (from, ..) in links.phase_links(&input.frame.route, osc) {
                    if let Some(feed) = feeds.get_mut(from) {
                        *feed = true;
                    }
                }
            }
        }
        feeds
    }
}

/// Give the phase shift of oscillator `osc` for both half frames: the FM from
/// oscillator 1 and the phase links with the samples `middle` of the last frame.
fn phase_shifts(
    input: &OverInput<'_, '_>,
    osc: usize,
    state: &WarpOver,
    middle: &[[f32; 2]; OSCILLATORS],
) -> [f32; 2] {
    let mut shift = if osc == 1 {
        state.mono[0].map(|mono| input.fm * FM_DEPTH * mono)
    } else {
        [0.0; 2]
    };
    let Some(links) = input.links else {
        return shift;
    };
    for (from, gain, out) in links.phase_links(&input.frame.route, osc) {
        // The outputs of the oscillators and the sub in the route are late:
        // the samples of the last frame are here.
        let pair = match middle.get(from) {
            Some(pair) => *pair,
            None if from == Node::Sub.index() => [state.sub[state.sub_place]; 2],
            None => [out; 2],
        };
        for (sum, x) in shift.iter_mut().zip(pair) {
            *sum += x * gain * FM_DEPTH;
        }
    }
    shift
}

#[cfg(test)]
mod tests;
