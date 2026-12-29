//! The probe on a chip: short pieces of the waves for the scopes in the window.
//!
//! The probe only reads the samples: the sound with a probe has the same bits. It takes about
//! [`PERIODS`] periods of each voice and of the output, from the start of a period on, so the
//! picture stands still. Its work for a chunk is a few additions and at most the points in it.

use crate::chip::{CHUNK, VOICES, VoiceRegisters};
use crate::clock::CYCLES_PER_SAMPLE;
use crate::oscillator::source_of;
use crate::waves::Waves;

/// The points of the picture of one wave.
pub const SCOPE_POINTS: usize = 192;

/// The periods in a picture.
pub(crate) const PERIODS: f64 = 2.0;

/// The pictures: one for each voice, then the output.
pub const SCOPES: usize = VOICES + 1;

/// The phases of a full period.
const PERIOD: f64 = (1 << 24) as f64;

/// The longest picture and the longest wait for the start of a period in samples: about 100 ms.
const LONGEST: f64 = 24_600.0;

/// The number of new starts of a picture in which the pitch or the wave changes. After that, the
/// picture goes on: a fast arpeggio on a low note would never give one.
const MOST_STARTS: u8 = 4;

/// The smallest change of a pitch that starts a picture again. A vibrato is smaller.
const PITCH_CHANGE: f64 = 0.03;

/// The state of one picture.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// It waits for the start of a period, for this number of samples until now.
    Waiting(f64),
    /// It takes points.
    Taking,
    /// It is complete and waits for its reader.
    Complete,
}

/// The picture of one wave.
struct Trace {
    taking: [f32; SCOPE_POINTS],
    complete: [f32; SCOPE_POINTS],
    stage: Stage,
    /// The points of `taking`.
    count: usize,
    /// The samples to the next point, from the start of the next chunk.
    next: f64,
    /// The samples between two points.
    step: f64,
    /// The phase step and the waves at the start.
    from: (f64, Waves),
    starts: u8,
    /// There is a complete picture.
    is_ready: bool,
}

impl Trace {
    const fn new() -> Self {
        Self {
            taking: [0.0; SCOPE_POINTS],
            complete: [0.0; SCOPE_POINTS],
            stage: Stage::Waiting(0.0),
            count: 0,
            next: 0.0,
            step: 1.0,
            from: (0.0, Waves::OFF),
            starts: 0,
            is_ready: false,
        }
    }

    /// Begin a new picture. The last complete one stays.
    fn arm(&mut self) {
        self.stage = Stage::Waiting(0.0);
        self.starts = 0;
    }

    /// Start the picture `at` samples after the start of this chunk.
    fn start(&mut self, at: f64, from: (f64, Waves)) {
        // The samples of a period: a phase that rests gives the longest picture.
        let period = PERIOD / (from.0 * CYCLES_PER_SAMPLE as f64);
        self.step = (PERIODS * period).min(LONGEST) / SCOPE_POINTS as f64;
        self.stage = Stage::Taking;
        self.count = 0;
        self.next = at;
        self.from = from;
        self.starts += 1;
    }

    /// Read the samples of a chunk. `clock` is the phase and the phase step of the voice that
    /// gives the period.
    fn read(&mut self, samples: &[f32], clock: (u32, u16), waves: Waves) {
        let length = samples.len() as f64;
        let speed = f64::from(clock.1);
        if self.stage == Stage::Taking && self.starts < MOST_STARTS {
            let (old, old_waves) = self.from;
            if waves != old_waves || (speed - old).abs() > old * PITCH_CHANGE {
                self.stage = Stage::Waiting(0.0);
            }
        }
        if let Stage::Waiting(waited) = self.stage {
            let to_start = match clock.0 {
                0 => 0.0,
                phase => (PERIOD - f64::from(phase)) / (speed * CYCLES_PER_SAMPLE as f64),
            };
            if to_start < length {
                self.start(to_start.ceil(), (speed, waves));
            } else if waited > LONGEST {
                self.start(0.0, (speed, waves));
            } else {
                self.stage = Stage::Waiting(waited + length);
            }
        }
        if self.stage == Stage::Taking {
            self.take(samples);
        }
    }

    /// Take the points that are in this chunk.
    fn take(&mut self, samples: &[f32]) {
        while let Some(sample) = samples.get(self.next as usize) {
            self.taking[self.count] = *sample;
            self.count += 1;
            self.next += self.step;
            if self.count == SCOPE_POINTS {
                std::mem::swap(&mut self.taking, &mut self.complete);
                self.is_ready = true;
                self.stage = Stage::Complete;
                return;
            }
        }
        self.next -= samples.len() as f64;
    }
}

/// The probe with its pictures.
pub(crate) struct Probe {
    traces: [Trace; SCOPES],
}

impl Probe {
    /// Make a probe without pictures.
    pub(crate) fn new() -> Self {
        Self {
            traces: [const { Trace::new() }; SCOPES],
        }
    }

    /// Forget all pictures.
    pub(crate) fn clear(&mut self) {
        for trace in &mut self.traces {
            trace.arm();
            trace.is_ready = false;
        }
    }

    /// Begin all pictures again: the samples come from another chip now. The complete ones stay.
    pub(crate) fn restart(&mut self) {
        self.traces.iter_mut().for_each(Trace::arm);
    }

    /// Give the complete pictures and begin new ones. A picture that never was complete is `None`.
    pub(crate) fn take(&mut self, mut show: impl FnMut(usize, Option<&[f32; SCOPE_POINTS]>)) {
        for (index, trace) in self.traces.iter_mut().enumerate() {
            show(index, trace.is_ready.then_some(&trace.complete));
            if trace.stage == Stage::Complete {
                trace.arm();
            }
        }
    }

    /// Read a chunk: the samples of the voices and the output of the chip. `phases` are the phases
    /// at its start, and `open` tells which voices sound.
    pub(crate) fn read(
        &mut self,
        (voices, output): (&[[f32; CHUNK]; VOICES], &[f32]),
        phases: &[u32; VOICES],
        registers: &[VoiceRegisters; VOICES],
        open: [bool; VOICES],
    ) {
        let clock_of = |voice: usize| {
            let clock = clock_voice(voice, registers);
            let speed = if registers[clock].test {
                0
            } else {
                registers[clock].frequency
            };
            (phases[clock], speed)
        };
        let [first, second, third, last] = &mut self.traces;
        for (voice, trace) in [first, second, third].into_iter().enumerate() {
            let samples = &voices[voice][..output.len()];
            trace.read(samples, clock_of(voice), registers[voice].waves);
        }
        // The slowest voice that sounds gives the period of the output.
        let slowest = (0..VOICES)
            .filter(|voice| open[*voice])
            .min_by_key(|voice| clock_of(*voice).1)
            .unwrap_or(0);
        last.read(output, clock_of(slowest), registers[slowest].waves);
    }
}

/// Give the voice whose period a voice has: with sync, and with ring modulation of the triangle, it
/// is the source.
fn clock_voice(voice: usize, registers: &[VoiceRegisters; VOICES]) -> usize {
    let mut clock = voice;
    for _ in 1..VOICES {
        let own = &registers[clock];
        let source = source_of(clock);
        let follows = own.sync || (own.ring && own.waves.has(Waves::TRIANGLE));
        if !follows || registers[source].frequency == 0 {
            break;
        }
        clock = source;
    }
    clock
}

#[cfg(test)]
mod tests;
