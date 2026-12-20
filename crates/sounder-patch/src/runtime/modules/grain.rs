//! The granular player: short grains of a sample or of the recent input.
//!
//! A grain is a short part of the source (the "Size") with a Hann window.
//! New grains start at the "Density" rate, each at the "Position" in the
//! source with a random offset (the "Spray"), a pitch from the note and a
//! random pan in the "Width". "Scan" moves the position after each trigger.
//! The spray, size and density inputs add to their parameters once for each block.
//!
//! The source is a sample of the instrument (see [`Samples`]) or a ring of
//! the last second of the "In" input: then a grain reads the past of the
//! input, so a patch makes clouds of an oscillator or of an effect input.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::approx;

use super::{Dsp, Edge, Io, hz};
use crate::library::SAMPLES;

/// The samples of a patch instrument: one place for each sample number.
pub type Samples = [Option<Arc<AudioBuffer>>; SAMPLES];

/// The most grains that play at the same time in one instance.
const MAX_GRAINS: usize = 24;

/// The length of the input ring in seconds.
const INPUT_SECONDS: f32 = 1.0;

/// The largest spray offset in seconds.
const SPRAY_SECONDS: f32 = 0.25;

/// The position change of one unit of "Scan" in parts of the source per second.
const SCAN_PER_SECOND: f32 = 0.1;

/// The spray, the size and the density of a block: the parameters plus the inputs.
struct Settings {
    spray: f32,
    size: f32,
    density: f32,
}

/// One grain that plays.
#[derive(Debug, Clone, Copy, Default)]
struct Voice {
    /// The read position in frames of the source.
    position: f64,
    /// The frames of the source for one output frame.
    step: f64,
    age: u32,
    length: u32,
    left: f32,
    right: f32,
}

/// A granular player.
pub(super) struct Grain {
    samples: Samples,
    ring: Box<[f32]>,
    write: usize,
    grains: [Option<Voice>; MAX_GRAINS],
    /// The frames until the next grain.
    wait: f32,
    /// The seconds since the last trigger.
    scan: f32,
    trigger: Edge,
    random: u32,
    rate: f32,
}

impl Grain {
    /// Make the player with the samples of the instrument. Call this on the UI thread.
    pub(super) fn new(samples: &Samples, seed: u32, rate: f32) -> Self {
        Self {
            samples: samples.clone(),
            ring: vec![0.0; (INPUT_SECONDS * rate) as usize + 2].into_boxed_slice(),
            write: 0,
            grains: [None; MAX_GRAINS],
            wait: 0.0,
            scan: 0.0,
            trigger: Edge::default(),
            random: seed | 1,
            rate,
        }
    }

    /// Give a random value from 0 to 1 (xorshift).
    fn next_random(&mut self) -> f32 {
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        x as f32 / u32::MAX as f32
    }

    /// Start a grain at the frame of `pitch` and `position` (the input plus the parameter).
    fn start(&mut self, io: &Io<'_>, settings: &Settings, pitch: f32, position: f32) {
        let Some(slot) = self.grains.iter().position(Option::is_none) else {
            return;
        };
        let spread = io.param(5) * (self.next_random() * 2.0 - 1.0);
        let ratio = hz(pitch + spread) / hz(io.param(6));
        let length = (settings.size * self.rate).max(16.0);
        let spray = (self.next_random() * 2.0 - 1.0) * settings.spray * SPRAY_SECONDS * self.rate;
        let position = (position + self.scan * io.param(8) * SCAN_PER_SECOND).rem_euclid(1.0);
        let start = match self.source(io) {
            Some(buffer) => f64::from(position) * buffer.frames() as f64 + f64::from(spray),
            None => {
                // The grain reads the past: it must end before the write position.
                let size = self.ring.len() as f32;
                let back = position * 0.5 * size + length * ratio.max(1.0) + spray.abs() + 2.0;
                self.write as f64 - f64::from(back.min(size - 2.0))
            }
        };
        let pan = 0.5 + (self.next_random() - 0.5) * io.param(7);
        self.grains[slot] = Some(Voice {
            position: start,
            step: f64::from(ratio),
            age: 0,
            length: length as u32,
            left: approx::sin_cycles(0.25 + 0.25 * pan),
            right: approx::sin_cycles(0.25 * pan),
        });
    }

    /// Give the sample of the source parameter, or `None` for the input.
    fn source(&self, io: &Io<'_>) -> Option<&Arc<AudioBuffer>> {
        let number = io.param(crate::library::GRAIN_SOURCE).round() as usize;
        number
            .checked_sub(1)
            .and_then(|index| self.samples.get(index))
            .and_then(Option::as_ref)
            .filter(|buffer| buffer.frames() > 1)
    }
}

/// Give the source sample at `position` (frames) with a linear interpolation:
/// a mono mix of a stereo buffer, wrapped into its length.
fn read(buffer: &AudioBuffer, position: f64) -> f32 {
    let frames = buffer.frames();
    let position = position.rem_euclid(frames as f64);
    let index = position as usize;
    let part = (position - index as f64) as f32;
    let at = |i: usize| {
        let (left, right) = buffer.stereo_frame(i % frames);
        0.5 * (left + right)
    };
    let a = at(index);
    a + (at(index + 1) - a) * part
}

/// Give the ring sample at `position` (frames, any value) with a linear interpolation.
fn read_ring(ring: &[f32], position: f64) -> f32 {
    let size = ring.len();
    let position = position.rem_euclid(size as f64);
    let index = position as usize;
    let part = (position - index as f64) as f32;
    let a = ring[index % size];
    a + (ring[(index + 1) % size] - a) * part
}

impl Dsp for Grain {
    fn process(&mut self, io: &mut Io<'_>) {
        let (pitch, position, input, trigger) =
            (io.input(0), io.input(1), io.input(2), io.input(3));
        let settings = Settings {
            spray: (io.param(2) + io.input(4)[0]).clamp(0.0, 1.0),
            size: (io.param(3) + io.input(5)[0]).clamp(0.005, 1.0),
            density: (io.param(4) + io.input(6)[0]).clamp(1.0, 200.0),
        };
        let density = settings.density;
        let overlap = density * settings.size;
        let gain = 1.0 / overlap.max(1.0).sqrt();
        // A clone of the `Arc` does not allocate: the samples keep it.
        let source = self.source(io).cloned();
        let size = self.ring.len();
        for i in 0..io.frames {
            if source.is_none() {
                self.ring[self.write] = input[i];
                self.write = (self.write + 1) % size;
            }
            self.scan += 1.0 / self.rate;
            if self.trigger.rises(trigger[i]) {
                self.scan = 0.0;
                self.wait = 0.0;
            }
            self.wait -= 1.0;
            if self.wait <= 0.0 {
                self.start(io, &settings, pitch[i], io.param(1) + position[i]);
                self.wait += self.rate / density * (0.75 + 0.5 * self.next_random());
            }
            let (mut left, mut right) = (0.0, 0.0);
            for slot in &mut self.grains {
                let Some(grain) = slot else { continue };
                let t = grain.age as f32 / grain.length as f32;
                let window = approx::sin_cycles(0.5 * t);
                let x = match &source {
                    Some(buffer) => read(buffer, grain.position),
                    None => read_ring(&self.ring, grain.position),
                } * window
                    * window;
                left += x * grain.left;
                right += x * grain.right;
                grain.position += grain.step;
                grain.age += 1;
                if grain.age >= grain.length {
                    *slot = None;
                }
            }
            io.outs[i] = left * gain;
            io.outs[super::BLOCK + i] = right * gain;
        }
    }
}
