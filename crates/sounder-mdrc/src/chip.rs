//! One chip: three voices that run with whole numbers at each chip cycle, and its output.

use crate::clock::{CYCLES_PER_SAMPLE, Clock};
use crate::envelope::{Envelope, Rates};
use crate::noise::Noise;
use crate::oscillator::{self, Cycles, Motion, WaveSettings};
use crate::output::{Output, OutputRegisters};
use crate::probe::Probe;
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

/// One chip with three voices, a filter and an output.
pub struct Chip {
    voices: [Voice; VOICES],
    phases: [u32; VOICES],
    tables: &'static Tables,
    output: Output,
}

impl Chip {
    /// Make a silent chip.
    ///
    /// The first chip of the program calculates the tables of both versions. Do it before the
    /// audio thread starts.
    pub fn new(version: Version) -> Self {
        Self::with_seed(version, 0)
    }

    /// Make a silent chip with its own noise floor. The same `seed` gives the same noise.
    pub fn with_seed(version: Version, seed: u32) -> Self {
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
            output: Output::new(version, seed),
        }
    }

    /// Change the version of the chip. The voices continue.
    pub fn set_version(&mut self, version: Version) {
        self.tables = Tables::of(version);
        self.output.set_version(version);
    }

    /// Tell the chip its clock, for the frequencies of its filters. A new chip has PAL.
    ///
    /// [`ChipBank::set_clock`](crate::ChipBank::set_clock) does this for its chips.
    pub fn set_clock(&mut self, clock: Clock) {
        self.output.set_clock(clock);
    }

    /// Set the registers of the filter and the output before the next sample.
    ///
    /// The same registers again cost nothing, so a control block can always call this. Settings
    /// before the first sample make no volume step.
    pub fn set_output(&mut self, registers: OutputRegisters) {
        self.output.set_registers(registers);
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

    /// Move the phases of all voices to `phase`, of 24 bits, before the next sample.
    ///
    /// A note on a silent chip starts here, so ring modulation and sync are the same in each note.
    pub fn set_phases(&mut self, phase: u32) {
        self.phases = [phase & 0xFF_FFFF; VOICES];
    }

    /// Move the noise of a voice, 0 to 2, to its start. The phase continues.
    ///
    /// # Panics
    ///
    /// Panics if `voice` is more than 2.
    pub fn restart_noise(&mut self, voice: usize) {
        self.voices[voice].noise = Noise::new();
    }

    /// Tell if the envelope of a voice, 0 to 2, is at 0 and stays there until its gate opens.
    ///
    /// # Panics
    ///
    /// Panics if `voice` is more than 2.
    pub fn is_voice_silent(&self, voice: usize) -> bool {
        self.voices[voice].envelope.is_closed()
    }

    /// Give the registers of a voice, for a test of the exact frame of a change.
    #[cfg(test)]
    pub(crate) fn voice_registers(&self, voice: usize) -> VoiceRegisters {
        self.voices[voice].registers
    }

    /// Give the levels of the three envelopes, 0 to 1.
    pub fn envelope_levels(&self) -> [f32; VOICES] {
        self.voices
            .map(|voice| f32::from(voice.envelope.level()) / 255.0)
    }

    /// Give the cutoff in Hz and the resonance from 0 to 1 of the registers.
    pub(crate) fn filter_values(&self) -> [f32; 2] {
        self.output.filter_values()
    }

    /// Tell if all envelopes are at 0 and stay there until a gate opens.
    ///
    /// The filter can still ring, see [`is_resting`](Self::is_resting).
    pub fn is_silent(&self) -> bool {
        self.voices.iter().all(|voice| voice.envelope.is_closed())
    }

    /// Tell if the output is silent until a gate opens or the volume makes a step.
    ///
    /// The chip then does no work. This comes after [`is_silent`](Self::is_silent), when the
    /// filters are quiet. With a noise floor it never comes.
    pub fn is_resting(&self) -> bool {
        self.is_silent() && self.output.is_resting()
    }

    /// Write the next samples at a quarter of the clock. Three full voices past the filter stay
    /// near -1 to 1, the resonance of the filter can go above it.
    ///
    /// The chip stops its phases and its noise while its envelopes are closed.
    pub fn render(&mut self, out: &mut [f32]) {
        self.render_with(out, None);
    }

    /// Write the next samples as [`render`](Self::render) does. The probe reads them.
    pub(crate) fn render_with(&mut self, out: &mut [f32], mut probe: Option<&mut Probe>) {
        let mut left = out;
        if !left.is_empty() {
            self.output.start();
        }
        while !left.is_empty() {
            if self.is_resting() {
                left.fill(0.0);
                self.rest_envelopes(left.len());
                return;
            }
            self.output.wake();
            let count = left.len().min(self.output.room());
            let (chunk, later) = left.split_at_mut(count);
            self.render_chunk(chunk, probe.as_deref_mut());
            left = later;
        }
    }

    fn render_chunk(&mut self, out: &mut [f32], probe: Option<&mut Probe>) {
        let phases = self.phases;
        let mut voices = [[0.0; CHUNK]; VOICES];
        let sounding = !self.is_silent();
        if sounding {
            self.render_voices(&mut voices, out.len());
        } else {
            self.rest_envelopes(out.len());
        }
        let ended = self.is_silent();
        self.output.render(&voices, out, sounding, ended);
        if let Some(probe) = probe {
            let registers = self.voices.map(|voice| voice.registers);
            let open = self.voices.map(|voice| !voice.envelope.is_closed());
            probe.read((&voices, out), &phases, &registers, open);
        }
    }

    /// Move the closed envelopes by `count` samples.
    fn rest_envelopes(&mut self, count: usize) {
        for voice in &mut self.voices {
            voice.envelope.rest((count * CYCLES_PER_SAMPLE) as u32);
        }
    }

    /// Write the next `count` samples of each voice. The samples of a closed voice stay 0.
    fn render_voices(&mut self, samples: &mut [[f32; CHUNK]; VOICES], count: usize) {
        let mut levels: [Cycles<f32>; VOICES] = [[0.0; CHUNK_CYCLES]; VOICES];
        let mut open = [0; VOICES];
        for ((voice, levels), open) in self.voices.iter_mut().zip(&mut levels).zip(&mut open) {
            *open = voice
                .envelope
                .render(&mut levels[..count * CYCLES_PER_SAMPLE], &self.tables.level);
        }
        let last = open.iter().max().map_or(0, |cycles| *cycles);
        let cycles = last.next_multiple_of(CYCLES_PER_SAMPLE);
        if cycles > 0 {
            self.render_waves(&levels, &open, cycles, samples);
        }
    }

    /// Run the phases for `cycles` and write the samples of each voice while it is open.
    fn render_waves(
        &mut self,
        levels: &[Cycles<f32>; VOICES],
        open: &[usize; VOICES],
        cycles: usize,
        samples: &mut [[f32; CHUNK]; VOICES],
    ) {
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
