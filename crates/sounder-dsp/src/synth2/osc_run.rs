//! The oscillators of a voice for one frame: the unison copies with FM, hard sync and warps.

use super::frame::Frame;
use super::osc::{Copies, OscControl, Wave};
use super::params::{MAX_UNISON, SUB_WAVE};
use super::voice::VoiceControl;
use super::warp::{Remap, TableRef, Warp, Warper, WaveRead};
use crate::approx;
use crate::oscillator::poly_blep;

/// The phase change of oscillator 2 for a full FM amount and a full oscillator 1 signal, in cycles.
pub(super) const FM_DEPTH: f32 = 2.0;

/// The phase increment that the FM warp takes for a noise source.
pub(super) const NOISE_INCREMENT: f32 = 0.25;

/// Run the unison copies of oscillator `osc` without warps for one frame.
/// Give the sum with the blend weights, the left and the right sum.
#[inline(always)]
pub(super) fn run_plain(
    frame: &Frame<'_>,
    osc: usize,
    o: &OscControl,
    modulation: CopyMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    wrapped: &mut [Option<f32>; MAX_UNISON],
) -> (f32, f32, f32) {
    let copies = &o.copies;
    if modulation.shift == 0.0 && !modulation.sync {
        // The common case: a loop for each wave without the checks of FM and sync.
        match o.wave {
            Wave::Saw => run_copies(phases, increments, copies, |t, i| {
                2.0 * t - 1.0 - poly_blep(t, i)
            }),
            Wave::Sine => run_copies(phases, increments, copies, |t, _| approx::sin_cycles(t)),
            // One loop for each kind of table: the reads need no switch.
            Wave::Table => match frame.table(osc, o.table) {
                TableRef::User(bank) => run_copies(phases, increments, copies, |t, i| {
                    bank.sample(t, o.shape, i)
                }),
                TableRef::Builtin(table) => run_copies(phases, increments, copies, |t, i| {
                    table.sample(t, o.shape, i)
                }),
                table @ TableRef::Raw(_) => run_copies(phases, increments, copies, |t, i| {
                    o.wave.sample(t, i, o.shape, table)
                }),
            },
            // Pulse and triangle read no user table.
            wave => {
                let table = TableRef::Builtin(&frame.tables[0]);
                run_copies(phases, increments, copies, |t, i| {
                    wave.sample(t, i, o.shape, table)
                })
            }
        }
    } else {
        let table = frame.table(osc, o.table);
        run_copies_with_mod(
            modulation,
            phases,
            increments,
            copies,
            wrapped,
            |_, t, i| o.wave.sample(t, i, o.shape, table),
        )
    }
}

/// The warps of one oscillator of a voice for one frame, without the table.
pub(super) struct WarpFrame<'a> {
    pub(super) position: f32,
    pub(super) modes: [Warp; 2],
    pub(super) remap: &'a Remap,
    pub(super) source: f32,
    pub(super) source_increment: f32,
    pub(super) amounts: [f32; 2],
    /// The spread of the amounts over the unison copies.
    pub(super) spread: f32,
}

/// Run the unison copies of one oscillator through its warps on `table`
/// for one frame, with the FM and the hard sync of `modulation`.
pub(super) fn run_warped<T: WaveRead>(
    table: &T,
    settings: &WarpFrame<'_>,
    modulation: CopyMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    copies: &Copies,
    wrapped: &mut [Option<f32>; MAX_UNISON],
) -> (f32, f32, f32) {
    let warper = Warper {
        table,
        position: settings.position,
        modes: settings.modes,
        remap: settings.remap,
        source: settings.source,
        source_increment: settings.source_increment,
        reads: 1.0,
    };
    let (amounts, spread) = (settings.amounts, settings.spread);
    run_copies_with_mod(
        modulation,
        phases,
        increments,
        copies,
        wrapped,
        |copy, t, increment| {
            let amounts = if spread == 0.0 {
                amounts
            } else {
                let offset = 0.5 * spread * copies.offset[copy];
                amounts.map(|a| (a + offset).clamp(0.0, 1.0))
            };
            warper.sample(t, increment, amounts)
        },
    )
}

/// Give the next sample of the sub oscillator with its level and move its phase.
#[inline(always)]
pub(super) fn next_sub(phase: &mut f32, ctl: &VoiceControl, frame: &Frame<'_>) -> f32 {
    let increment = ctl.osc1_increment * ctl.sub_ratio;
    let t = *phase;
    let basic = TableRef::Builtin(&frame.tables[0]);
    let value = match frame.base[SUB_WAVE] as usize {
        0 => approx::sin_cycles(t),
        1 => Wave::Pulse.sample(t, increment, 0.0, basic),
        2 => Wave::Triangle.sample(t, increment, 0.0, basic),
        _ => Wave::Saw.sample(t, increment, 0.0, basic),
    };
    *phase = (t + increment).fract();
    value * ctl.sub
}

/// Run the unison copies of one oscillator for one frame with the wave function
/// `sample(phase, increment)`. Give the sum with the blend weights, the left sum and the right sum.
#[inline(always)]
fn run_copies(
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    copies: &Copies,
    sample: impl Fn(f32, f32) -> f32,
) -> (f32, f32, f32) {
    let (mut mono, mut left, mut right) = (0.0, 0.0, 0.0);
    for copy in 0..copies.count.min(MAX_UNISON) {
        let (t, increment) = (phases[copy], increments[copy]);
        let value = sample(t, increment);
        let next = t + increment;
        phases[copy] = if next >= 1.0 { next - 1.0 } else { next };
        mono += value * copies.weight[copy];
        left += value * copies.left[copy];
        right += value * copies.right[copy];
    }
    (mono, left, right)
}

/// The settings of [`run_copies_with_mod`].
#[derive(Debug, Clone, Copy)]
pub(super) struct CopyMod {
    pub(super) osc: usize,
    /// The phase shift of the FM in cycles.
    pub(super) shift: f32,
    pub(super) sync: bool,
}

/// Run the unison copies of one oscillator for one frame like [`run_copies`],
/// with FM and hard sync and the wave function `sample(copy, phase, increment)`.
/// Oscillator 1 writes the place of each phase wrap into `wrapped` (as a
/// part of the frame), oscillator 2 restarts there.
#[inline(never)]
fn run_copies_with_mod(
    m: CopyMod,
    phases: &mut [f32; MAX_UNISON],
    increments: &[f32; MAX_UNISON],
    copies: &Copies,
    wrapped: &mut [Option<f32>; MAX_UNISON],
    sample: impl Fn(usize, f32, f32) -> f32,
) -> (f32, f32, f32) {
    let mut sums = (0.0, 0.0, 0.0);
    for copy in 0..copies.count.min(MAX_UNISON) {
        let increment = increments[copy];
        let phase = &mut phases[copy];
        let t = if m.shift == 0.0 {
            *phase
        } else {
            (*phase + m.shift).rem_euclid(1.0)
        };
        let sample = sample(copy, t, increment);
        *phase += increment;
        if *phase >= 1.0 {
            *phase -= 1.0;
            if m.osc == 0 {
                wrapped[copy] = Some(*phase / increment);
            }
        }
        if m.osc == 1
            && m.sync
            && let Some(fraction) = wrapped[copy]
        {
            // Restart at the same point of the frame as oscillator 1.
            *phase = (fraction * increment).fract();
        }
        sums.0 += sample * copies.weight[copy];
        sums.1 += sample * copies.left[copy];
        sums.2 += sample * copies.right[copy];
    }
    sums
}
