//! The phases of the three voices, and the wave of one voice.

use crate::chip::{CHUNK_CYCLES, VOICES};
use crate::noise::{Noise, STEP_BIT};
use crate::tables::Tables;
use crate::waves::{self, Waves};

/// The 24 bits of the phase.
const PHASE: u32 = 0xFF_FFFF;

/// The top bit of the phase.
const TOP_BIT: u32 = 0x80_0000;

/// One value for each cycle of a chunk.
pub(crate) type Cycles<T> = [T; CHUNK_CYCLES];

/// Give the voice before `voice`: the source of its ring modulation and its sync (data sheet).
pub(crate) const fn source_of(voice: usize) -> usize {
    (voice + VOICES - 1) % VOICES
}

/// How a phase moves.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Motion {
    /// The step at each cycle.
    pub(crate) step: u32,
    /// The voice before this one resets the phase.
    pub(crate) sync: bool,
}

/// Move the three phases and write the phase of each cycle. All lists of `out` have one length.
///
/// The rule for one cycle: all phases step first. Then each phase with sync goes to 0 if the top
/// bit of its source changed from 0 to 1 in this step. The step of the source counts, also when
/// the source goes to 0 in the same cycle.
pub(crate) fn run_phases(
    phases: &mut [u32; VOICES],
    motions: &[Motion; VOICES],
    out: &mut [Cycles<u32>; VOICES],
    cycles: usize,
) {
    if motions.iter().any(|motion| motion.sync) {
        run_synced(phases, motions, out, cycles);
        return;
    }
    for ((phase, motion), out) in phases.iter_mut().zip(motions).zip(out) {
        let start = *phase;
        for (out, count) in out[..cycles].iter_mut().zip(1..) {
            *out = start.wrapping_add(motion.step.wrapping_mul(count)) & PHASE;
        }
        *phase = start.wrapping_add(motion.step.wrapping_mul(cycles as u32)) & PHASE;
    }
}

/// Do the work of [`run_phases`] cycle by cycle.
fn run_synced(
    phases: &mut [u32; VOICES],
    motions: &[Motion; VOICES],
    out: &mut [Cycles<u32>; VOICES],
    cycles: usize,
) {
    let [first, second, third] = out;
    let out = first.iter_mut().zip(second).zip(third);
    for ((first, second), third) in out.take(cycles) {
        let next: [u32; VOICES] =
            std::array::from_fn(|voice| (phases[voice] + motions[voice].step) & PHASE);
        let rises: [bool; VOICES] =
            std::array::from_fn(|voice| !phases[voice] & next[voice] & TOP_BIT != 0);
        for voice in 0..VOICES {
            let reset = motions[voice].sync && rises[source_of(voice)];
            phases[voice] = if reset { 0 } else { next[voice] };
        }
        [*first, *second, *third] = *phases;
    }
}

/// The settings of a wave for one chunk.
pub(crate) struct WaveSettings<'a> {
    pub(crate) waves: Waves,
    /// The pulse width, 0 to 4095.
    pub(crate) width: u32,
    /// The phase of the source for the ring modulation, if it is on.
    pub(crate) ring: Option<&'a [u32]>,
}

/// Write the 12 lines of the waves for each cycle, without the noise.
fn write_lines(settings: &WaveSettings, phases: &[u32], tables: &Tables, lines: &mut [u32]) {
    let WaveSettings { waves, width, ring } = *settings;
    // A source that rests at 0 changes nothing.
    let silent = [0; CHUNK_CYCLES];
    let ring = ring.unwrap_or(&silent);
    let cycles = lines.iter_mut().zip(phases);
    if let Some(table) = tables.combined.of(waves) {
        let pulse = waves.has(Waves::PULSE);
        for ((line, phase), ring) in cycles.zip(ring) {
            let low = pulse && waves::pulse(*phase, width) == 0;
            *line = if low { 0 } else { table.lines(*phase, *ring) };
        }
    } else if waves.has(Waves::TRIANGLE) {
        for ((line, phase), ring) in cycles.zip(ring) {
            *line = waves::triangle(*phase, *ring);
        }
    } else if waves.has(Waves::SAW) {
        cycles.for_each(|(line, phase)| *line = waves::saw(*phase));
    } else if waves.has(Waves::PULSE) {
        cycles.for_each(|(line, phase)| *line = waves::pulse(*phase, width));
    } else {
        // Noise alone: nothing else pulls a line to 0.
        lines.fill(0xFFF);
    }
}

/// Write the 12 lines of all waves for each cycle. `before` is the phase before the first cycle.
///
/// The noise register moves only while the voice plays noise. In the chip it always moves: the
/// noise then starts at another place of the same sequence.
pub(crate) fn write_wave(
    settings: &WaveSettings,
    before: u32,
    phases: &[u32],
    noise: &mut Noise,
    tables: &Tables,
    lines: &mut [u32],
) {
    if settings.waves == Waves::NOISE {
        write_noise(before, phases, noise, lines);
        return;
    }
    write_lines(settings, phases, tables, lines);
    if settings.waves.has(Waves::NOISE) {
        let mut last = before;
        let mut value = noise.lines();
        for (line, phase) in lines.iter_mut().zip(phases) {
            if !last & phase & STEP_BIT != 0 {
                noise.step();
                // The other wave acts on the register while it takes its new bits (own model).
                noise.pull(*line);
                value = noise.lines();
            }
            last = *phase;
            *line &= value;
        }
    }
}

/// Write the lines of the noise alone.
fn write_noise(before: u32, phases: &[u32], noise: &mut Noise, lines: &mut [u32]) {
    let mut last = before;
    let mut value = noise.lines();
    for (line, phase) in lines.iter_mut().zip(phases) {
        if !last & phase & STEP_BIT != 0 {
            noise.step();
            value = noise.lines();
        }
        last = *phase;
        *line = value;
    }
}

#[cfg(test)]
mod tests;
