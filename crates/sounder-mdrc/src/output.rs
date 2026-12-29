//! The way from the three voices to the output of the chip: routes, filter, volume and line.
//!
//! At this place each voice still has its own samples, at a quarter of the clock.

use crate::chip::{CHUNK, VOICES};
use crate::clock::Clock;
use crate::cutoff::clean;
use crate::filter::{Filter, Tuning};
use crate::line::{Line, NoiseFloor};
use crate::model::Model;
use crate::tables::Version;
use crate::volume::{self, HIGHEST_VOLUME, Volume};

/// The level of one voice, so that three full voices stay in -1 to 1.
const VOICE_GAIN: f64 = 1.0 / VOICES as f64;

/// The samples between two checks for rest. The checks have a fixed place in the sound, so the
/// block size does not change the result.
const CHECK: usize = 8 * CHUNK;

/// The registers of the filter and the volume, and the settings of the way behind the chip.
///
/// The default sends all voices past the filter, at full volume and without the computer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputRegisters {
    /// The cutoff, 0 to 2047, see [`Version::cutoff_hz`]. A higher value has its lowest 11 bits.
    pub cutoff: u16,
    /// The resonance, 0 to 15. A higher value has its lowest 4 bits.
    pub resonance: u8,
    /// The voices that go through the filter. The others go past it.
    pub routes: [bool; VOICES],
    /// The low-pass output of the filter is on. Without an output, routed voices are silent.
    pub low: bool,
    /// The band-pass output is on.
    pub band: bool,
    /// The high-pass output is on.
    pub high: bool,
    /// The volume, 0 to 15. A higher value has its lowest 4 bits.
    pub volume: u8,
    /// A volume change makes a step in the output, as in the chip. Without it the volume glides.
    pub volume_clicks: bool,
    /// The output filter of the computer: 16 Hz to 15.9 kHz.
    pub computer_output: bool,
    /// The kind of the 6581, -1 (dark) to 1 (bright).
    pub character: f32,
    /// The level of the noise floor, 0 to 1. A chip with noise never rests.
    pub noise_floor: f32,
}

impl Default for OutputRegisters {
    fn default() -> Self {
        Self {
            cutoff: 0,
            resonance: 0,
            routes: [false; VOICES],
            low: false,
            band: false,
            high: false,
            volume: HIGHEST_VOLUME,
            volume_clicks: true,
            computer_output: false,
            character: 0.0,
            noise_floor: 0.0,
        }
    }
}

impl OutputRegisters {
    /// Give the settings of the filter.
    fn tuning(&self, version: Version, clock: Clock) -> Tuning {
        let model = Model::of(version);
        let cutoff = version.cutoff_hz(self.cutoff, self.character);
        let [open, closed] = model.damping;
        let resonance = f64::from(self.resonance & 15) / 15.0;
        let routed = self.routes.iter().filter(|routed| **routed).count();
        Tuning {
            speed: (std::f64::consts::PI * cutoff / clock.sample_rate()).tan(),
            damping: open + (closed - open) * resonance,
            outputs: [self.low, self.band, self.high].map(|on| if on { 1.0 } else { 0.0 }),
            offset: model.voice_offset * routed as f64,
        }
    }
}

/// The filter, the volume and the line of one chip.
pub(crate) struct Output {
    registers: OutputRegisters,
    version: Version,
    clock: Clock,
    filter: Filter,
    volume: Volume,
    noise: NoiseFloor,
    line: Line,
    /// The samples since the last check for rest.
    checked: usize,
    /// All states are 0, and nothing comes in.
    resting: bool,
    /// The chip wrote a sample, sound or silence. A volume before it makes no step.
    started: bool,
}

impl Output {
    /// Make an output at rest. `seed` selects the noise of the noise floor.
    pub(crate) fn new(version: Version, seed: u32) -> Self {
        let registers = OutputRegisters::default();
        let clock = Clock::default();
        Self {
            registers,
            version,
            clock,
            filter: Filter::new(Model::of(version), registers.tuning(version, clock)),
            volume: Volume::new(volume::gain(registers.volume)),
            noise: NoiseFloor::new(seed),
            line: Line::new(clock, registers.computer_output),
            checked: 0,
            resting: true,
            started: false,
        }
    }

    /// Change the version. The signal in the filter continues.
    pub(crate) fn set_version(&mut self, version: Version) {
        if version != self.version {
            self.version = version;
            self.filter.model = Model::of(version);
            self.tune();
        }
    }

    /// Change the clock: all filters keep their frequencies in Hz.
    pub(crate) fn set_clock(&mut self, clock: Clock) {
        if clock != self.clock {
            self.clock = clock;
            self.tune();
            self.line.set(clock, self.registers.computer_output);
        }
    }

    /// Set the registers before the next sample.
    pub(crate) fn set_registers(&mut self, registers: OutputRegisters) {
        // A control block without a change costs nothing.
        if registers == self.registers {
            return;
        }
        let before = std::mem::replace(&mut self.registers, registers);
        self.tune();
        if registers.computer_output != before.computer_output {
            self.line.set(self.clock, registers.computer_output);
        }
        self.noise.set_level(clean(registers.noise_floor, 0.0));
        if !self.noise.is_off() {
            self.wake();
        }
        self.change_volume(before.volume & HIGHEST_VOLUME);
    }

    /// Go from the volume register `before` to the present one.
    fn change_volume(&mut self, before: u8) {
        let volume = self.registers.volume & HIGHEST_VOLUME;
        if volume == before {
            return;
        }
        let gain = volume::gain(volume);
        if !self.started {
            self.volume = Volume::new(gain);
        } else if self.registers.volume_clicks {
            // The constant part of the chip goes through the volume too.
            let step = Model::of(self.version).volume_step;
            self.line.step(step * (gain - volume::gain(before)));
            self.volume = Volume::new(gain);
            self.wake();
        } else if self.resting {
            self.volume = Volume::new(gain);
        } else {
            self.volume.glide_to(gain);
        }
    }

    /// Give the cutoff in Hz and the resonance from 0 to 1 of the registers.
    pub(crate) fn filter_values(&self) -> [f32; 2] {
        let registers = &self.registers;
        let cutoff = (self.version).cutoff_hz(registers.cutoff, registers.character);
        [cutoff as f32, f32::from(registers.resonance & 15) / 15.0]
    }

    fn tune(&mut self) {
        self.filter.tuning = self.registers.tuning(self.version, self.clock);
    }

    /// Tell if silent voices give a silent output.
    pub(crate) fn is_resting(&self) -> bool {
        self.resting
    }

    /// Tell that the chip writes samples: from now on a volume change makes a step.
    pub(crate) fn start(&mut self) {
        self.started = true;
    }

    /// Leave the rest. The checks then start again from here.
    pub(crate) fn wake(&mut self) {
        if self.resting {
            self.resting = false;
            self.checked = 0;
        }
    }

    /// Give the most samples for the next call of [`render`](Self::render).
    pub(crate) fn room(&self) -> usize {
        CHUNK.min(CHECK - self.checked)
    }

    /// Write the output for the samples of the voices, at most [`room`](Self::room).
    ///
    /// `sounding` is false if all samples of the voices are 0. `ended` tells that the voices are
    /// silent after these samples.
    pub(crate) fn render(
        &mut self,
        voices: &[[f32; CHUNK]; VOICES],
        out: &mut [f32],
        sounding: bool,
        ended: bool,
    ) {
        let count = out.len();
        let routes = self.registers.routes;
        let mut samples = mix(voices, routes.map(|routed| !routed));
        let routed = routes.contains(&true);
        if (sounding && routed) || !self.filter.is_resting() {
            let mut filtered = mix(voices, routes);
            self.filter.run(&mut filtered, count);
            // The filter of the chip turns the sign around ("The C64 Digi").
            for (sample, filtered) in samples.iter_mut().zip(&filtered) {
                *sample -= filtered;
            }
        }
        let samples = &mut samples[..count];
        self.volume.apply(samples);
        self.noise.add(samples);
        self.line.run(samples);
        for (out, sample) in out.iter_mut().zip(samples) {
            *out = (*sample * VOICE_GAIN) as f32;
        }
        self.checked += count;
        if self.checked == CHECK {
            self.checked = 0;
            self.check(ended, routed);
        }
    }

    /// Let the parts rest that have no input and are quiet.
    fn check(&mut self, ended: bool, routed: bool) {
        if ended || !routed {
            self.filter.settle();
        }
        self.resting = ended
            && self.noise.is_off()
            && !self.volume.is_gliding()
            && self.filter.is_resting()
            && self.line.settle();
    }
}

/// Give the sum of the selected voices.
fn mix(voices: &[[f32; CHUNK]; VOICES], selected: [bool; VOICES]) -> [f64; CHUNK] {
    let [first, second, third] = voices;
    let [a, b, c] = selected.map(|on| if on { 1.0 } else { 0.0 });
    std::array::from_fn(|at| f64::from(first[at] * a + second[at] * b + third[at] * c))
}

#[cfg(test)]
mod tests;
