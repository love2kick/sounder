//! One chip: three voices that run with whole numbers at each chip cycle.

use crate::clock::CYCLES_PER_SAMPLE;
use crate::envelope::{Envelope, Rates};
use crate::noise::Noise;
use crate::oscillator::{self, Cycles, Motion, WaveSettings};
use crate::output;
use crate::tables::{Tables, Version};
use crate::waves::Waves;

/// The voices of a chip.
pub const VOICES: usize = 3;

/// The samples that a chip calculates in one step.
pub(crate) const CHUNK: usize = 32;

/// The chip cycles of a chunk.
pub(crate) const CHUNK_CYCLES: usize = CHUNK * CYCLES_PER_SAMPLE;

/// The registers of one voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceRegisters {
    /// The step of the phase at each cycle, see [`Clock::register`](crate::Clock::register).
    pub frequency: u16,
    /// The pulse width, 0 to 4095. A higher value has its lowest 12 bits.
    pub pulse_width: u16,
    /// The waves that play together.
    pub waves: Waves,
    /// The voice before this one (3 for voice 1) changes the triangle.
    pub ring: bool,
    /// The voice before this one starts the wave of this voice again.
    pub sync: bool,
    /// The phase rests at 0, and the noise goes to its start.
    pub test: bool,
    /// The gate: a change to `true` starts the attack, a change to `false` starts the release.
    pub gate: bool,
    /// The attack rate, 0 (2 ms) to 15 (8 s). All four envelope values have 4 bits.
    pub attack: u8,
    /// The decay rate, 0 (6 ms) to 15 (24 s).
    pub decay: u8,
    /// The sustain level, 0 to 15.
    pub sustain: u8,
    /// The release rate, 0 (6 ms) to 15 (24 s).
    pub release: u8,
}

/// The state of one voice without its phase.
#[derive(Clone, Copy, Debug)]
struct Voice {
    registers: VoiceRegisters,
    noise: Noise,
    envelope: Envelope,
}

/// One chip with three voices.
pub struct Chip {
    voices: [Voice; VOICES],
    phases: [u32; VOICES],
    tables: &'static Tables,
}

impl Chip {
    /// Make a silent chip.
    ///
    /// The first chip of the program calculates the tables of both versions. Do it before the
    /// audio thread starts.
    pub fn new(version: Version) -> Self {
        // The audio thread can then change the version without this work.
        for version in Version::ALL {
            Tables::of(version);
        }
        let voice = Voice {
            registers: VoiceRegisters::default(),
            noise: Noise::new(),
            envelope: Envelope::new(),
        };
        Self {
            voices: [voice; VOICES],
            phases: [0; VOICES],
            tables: Tables::of(version),
        }
    }

    /// Change the version of the chip. The voices continue.
    pub fn set_version(&mut self, version: Version) {
        self.tables = Tables::of(version);
    }

    /// Turn the "Envelope fault" of all voices on or off. It is off in a new chip.
    pub fn set_envelope_fault(&mut self, fault: bool) {
        for voice in &mut self.voices {
            voice.envelope.set_fault(fault);
        }
    }

    /// Set the registers of a voice, 0 to 2, before the next sample.
    ///
    /// # Panics
    ///
    /// Panics if `voice` is more than 2.
    pub fn set_voice(&mut self, voice: usize, registers: VoiceRegisters) {
        let state = &mut self.voices[voice];
        state.envelope.set_rates(Rates {
            attack: registers.attack & 15,
            decay: registers.decay & 15,
            sustain: registers.sustain & 15,
            release: registers.release & 15,
        });
        if registers.gate != state.registers.gate {
            state.envelope.set_gate(registers.gate);
        }
        if registers.test {
            state.noise = Noise::new();
            self.phases[voice] = 0;
        }
        state.registers = registers;
    }

    /// Tell if all envelopes are at 0 and stay there until a gate opens.
    pub fn is_silent(&self) -> bool {
        self.voices.iter().all(|voice| voice.envelope.is_closed())
    }

    /// Write the next samples at a quarter of the clock, -1 to 1.
    ///
    /// The chip stops its phases and its noise while it is silent.
    pub fn render(&mut self, out: &mut [f32]) {
        if self.is_silent() {
            out.fill(0.0);
            let cycles = (out.len() * CYCLES_PER_SAMPLE) as u32;
            for voice in &mut self.voices {
                voice.envelope.rest(cycles);
            }
            return;
        }
        for chunk in out.chunks_mut(CHUNK) {
            self.render_chunk(chunk);
        }
    }

    fn render_chunk(&mut self, out: &mut [f32]) {
        let mut levels: [Cycles<f32>; VOICES] = [[0.0; CHUNK_CYCLES]; VOICES];
        let cycles = out.len() * CYCLES_PER_SAMPLE;
        let mut open = [0; VOICES];
        for ((voice, levels), open) in self.voices.iter_mut().zip(&mut levels).zip(&mut open) {
            *open = voice
                .envelope
                .render(&mut levels[..cycles], &self.tables.level);
        }
        let last = open.iter().max().map_or(0, |cycles| *cycles);
        let (sounding, rest) = out.split_at_mut(last.div_ceil(CYCLES_PER_SAMPLE));
        rest.fill(0.0);
        if sounding.is_empty() {
            return;
        }
        let voices = self.render_voices(&levels, &open, sounding.len() * CYCLES_PER_SAMPLE);
        output::mix(&voices, sounding);
    }

    /// Run the voices for `cycles` and give the samples of each. A closed voice gives 0.
    fn render_voices(
        &mut self,
        levels: &[Cycles<f32>; VOICES],
        open: &[usize; VOICES],
        cycles: usize,
    ) -> [[f32; CHUNK]; VOICES] {
        let before = self.phases;
        let motions = self.voices.map(|voice| Motion {
            step: if voice.registers.test {
                0
            } else {
                u32::from(voice.registers.frequency)
            },
            sync: voice.registers.sync,
        });
        let mut phases = [[0; CHUNK_CYCLES]; VOICES];
        oscillator::run_phases(&mut self.phases, &motions, &mut phases, cycles);

        let mut samples = [[0.0; CHUNK]; VOICES];
        let mut lines = [0; CHUNK_CYCLES];
        for (index, voice) in self.voices.iter_mut().enumerate() {
            let registers = voice.registers;
            if registers.waves == Waves::OFF {
                continue;
            }
            // A closed voice stops at its last sample, so the block size does not change its noise.
            let cycles = open[index].next_multiple_of(CYCLES_PER_SAMPLE);
            let ring = &phases[oscillator::source_of(index)][..cycles];
            let settings = WaveSettings {
                waves: registers.waves,
                width: u32::from(registers.pulse_width & 0xFFF),
                ring: registers.ring.then_some(ring),
            };
            oscillator::write_wave(
                &settings,
                before[index],
                &phases[index][..cycles],
                &mut voice.noise,
                self.tables,
                &mut lines[..cycles],
            );
            let levels = &levels[index][..cycles];
            convert(
                &lines[..cycles],
                levels,
                &self.tables.wave,
                &mut samples[index],
            );
        }
        samples
    }
}

/// Convert the lines of each cycle, apply the level, and write the average of 4 cycles.
fn convert(lines: &[u32], levels: &[f32], table: &[f32; 4096], out: &mut [f32]) {
    let lines = lines.as_chunks::<CYCLES_PER_SAMPLE>().0;
    let levels = levels.as_chunks::<CYCLES_PER_SAMPLE>().0;
    for ((out, lines), levels) in out.iter_mut().zip(lines).zip(levels) {
        let value = |cycle: usize| table[(lines[cycle] & 0xFFF) as usize] * levels[cycle];
        *out = 0.25 * ((value(0) + value(1)) + (value(2) + value(3)));
    }
}

#[cfg(test)]
mod tests;
