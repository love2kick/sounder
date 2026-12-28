//! A convolution reverb: the signal through a recorded or a made impulse response.
//!
//! The convolution runs in the frequency domain (overlap-save) in two
//! segments with uniform parts:
//!
//! - The head: the first [`TAIL_START`] frames of the impulse in parts of
//!   [`BLOCK`] frames. Each input block goes through one FFT at the block end.
//!   The products of the older parts are made during the block, spread over
//!   its frames, so the block end does only the FFT, the newest part and the
//!   inverse FFT.
//! - The tail: the rest of the impulse in parts of [`TAIL_BLOCK`] frames. The
//!   work for one input block of the tail (the FFT, the products of all parts
//!   and the inverse FFT) runs in small steps during the next tail block. The
//!   tail starts late enough in the impulse that its result is ready in time.
//!
//! So no frame does the work of a whole long impulse, and the large tail parts
//! read much less memory for each frame than small parts would.
//!
//! The two channels share one complex FFT: the left side is the real part and
//! the right side the imaginary part. The FFT is `rustfft`, which picks the
//! vector code of the CPU (AVX, SSE or NEON). The spectra keep the real and
//! the imaginary values in separate arrays, so the products compile to vector
//! code too.
//!
//! The wet signal of a block comes one block later: the latency is [`BLOCK`]
//! frames. The dry signal has the same delay, and the engine compensates it.
//!
//! The parts of the impulse are a [`Kernel`]. [`prepare`] makes it from an
//! impulse and the values of [`Shape`] (start, length, fades, stretch), away from the
//! audio thread. A running reverb takes a new kernel with
//! [`Convolution::take_from`] and cross-fades to it. The other values change
//! the wet sound while it plays.
//!
//! [`Convolution::new`] makes all buffers. [`crate::Device::process`] does not allocate.

use std::f32::consts::PI;

use crate::param::{ParamInfo, Unit};

mod device;
mod exchange;
mod kernel;
mod picture;
mod resample;
mod segment;
mod shape;
mod wet;

#[cfg(test)]
mod tests;

pub use device::Convolution;
pub use kernel::Kernel;
pub use picture::{COLUMNS, ImpulsePicture, prepare};
pub use shape::Shape;
pub use wet::Response;

/// The parameter index of the factory space (used without an impulse file).
pub const SPACE: usize = 0;
/// The parameter index of the pre-delay in milliseconds.
pub const PRE_DELAY: usize = 1;
/// The parameter index of the dry level.
pub const DRY: usize = 2;
/// The parameter index of the wet level.
pub const WET: usize = 3;
/// The parameter index of the start of the part of the impulse that sounds.
pub const START: usize = 4;
/// The parameter index of the length of the part of the impulse that sounds.
pub const LENGTH: usize = 5;
/// The parameter index of the fade at the start of the impulse.
pub const FADE_IN: usize = 6;
/// The parameter index of the fade at the end of the impulse.
pub const FADE_OUT: usize = 7;
/// The parameter index of the factor of the length of the impulse.
pub const STRETCH: usize = 8;
/// The parameter index of the gain of the low shelf of the wet sound.
pub const LOW_GAIN: usize = 9;
/// The parameter index of the frequency of the low shelf.
pub const LOW_FREQ: usize = 10;
/// The parameter index of the gain of the high shelf of the wet sound.
pub const HIGH_GAIN: usize = 11;
/// The parameter index of the frequency of the high shelf.
pub const HIGH_FREQ: usize = 12;
/// The parameter index of the low cut of the wet sound.
pub const LOW_CUT: usize = 13;
/// The parameter index of the high cut of the wet sound.
pub const HIGH_CUT: usize = 14;
/// The parameter index of the stereo width of the wet sound.
pub const WIDTH: usize = 15;
/// The parameter index of the ducking.
pub const DUCKING: usize = 16;

/// The number of parameters.
const COUNT: usize = 17;

/// Tell if parameter `index` changes the impulse: the reverb then needs a new [`Kernel`].
pub fn changes_impulse(index: usize) -> bool {
    index == SPACE || (START..=STRETCH).contains(&index)
}

/// The names of the factory spaces, in the order of the [`SPACE`] parameter.
pub const SPACES: [&str; 3] = ["Room", "Plate", "Hall"];

/// Give the factory space of the parameter values: its place in [`SPACES`].
pub fn space(values: &[f32]) -> usize {
    let value = values.get(SPACE).copied().unwrap_or(PARAMS[SPACE].default);
    value.round().clamp(0.0, 2.0) as usize
}

const IMPULSE: &str = "Impulse";
const TONE: &str = "Tone";
const LEVEL: &str = "Level";

const fn part(name: &'static str, min: f32, max: f32, default: f32) -> ParamInfo {
    ParamInfo::linear(name, min, max, default, Unit::Percent).in_group(IMPULSE)
}

const fn gain(name: &'static str) -> ParamInfo {
    ParamInfo::linear(name, -24.0, 12.0, 0.0, Unit::Decibels).in_group(TONE)
}

const fn hertz(name: &'static str, min: f32, max: f32, default: f32) -> ParamInfo {
    ParamInfo::log(name, min, max, default, Unit::Hertz).in_group(TONE)
}

/// The parameters of the convolution reverb. The first four are the ones of older projects.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::stepped("Space", &SPACES, 2),
    ParamInfo::linear("Pre-delay", 0.0, 250.0, 0.0, Unit::Suffix("ms")),
    ParamInfo::linear("Dry", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Wet", 0.0, 1.0, 0.3, Unit::Percent),
    part("Start", 0.0, 0.99, 0.0),
    part("Length", 0.01, 1.0, 1.0),
    part("Fade in", 0.0, 1.0, 0.0),
    part("Fade out", 0.0, 1.0, 0.0),
    ParamInfo::log("Stretch", 0.5, 2.0, 1.0, Unit::Suffix("x")).in_group(IMPULSE),
    gain("Low gain"),
    hertz("Low freq", 50.0, 1_000.0, 250.0),
    gain("High gain"),
    hertz("High freq", 1_000.0, 16_000.0, 4_000.0),
    hertz("Low cut", 20.0, 2_000.0, 20.0),
    hertz("High cut", 200.0, 20_000.0, 20_000.0),
    ParamInfo::linear("Width", 0.0, 1.0, 1.0, Unit::Percent).in_group(LEVEL),
    ParamInfo::linear("Ducking", 0.0, 1.0, 0.0, Unit::Percent).in_group(LEVEL),
];

/// The length of one head part and the latency in frames.
pub const BLOCK: usize = 512;

/// The length of one tail part in frames.
pub const TAIL_BLOCK: usize = 4096;

/// The impulse frame where the tail starts. The tail result of an input
/// block is ready one tail block after the block ends. The output reads it
/// [`BLOCK`] frames late, so the tail must start `2 * TAIL_BLOCK - BLOCK`
/// frames into the impulse. It is a multiple of [`BLOCK`].
pub const TAIL_START: usize = 2 * TAIL_BLOCK - BLOCK;

/// The longest impulse in seconds. A longer file is cut.
pub const MAX_SECONDS: f32 = 10.0;

/// Make the impulse of factory space `space` (see [`SPACES`]) at a sample rate in Hz.
///
/// The impulse is noise with an exponential decay, a few early reflections and
/// a low-pass filter that closes over time (air). It is the same on each call.
/// Its energy is 0.5 on each side.
pub fn factory_impulse(space: usize, sample_rate: f32) -> [Vec<f32>; 2] {
    // RT60 in seconds, the start of the tail in seconds, the brightness of the end.
    let (rt60, gap, end_brightness, reflections): (f32, f32, f32, &[(f32, f32)]) = match space {
        0 => (
            0.6,
            0.004,
            0.25,
            &[(0.003, 0.6), (0.007, 0.45), (0.011, 0.35)],
        ),
        1 => (1.8, 0.0005, 0.55, &[]),
        _ => (
            3.0,
            0.02,
            0.15,
            &[(0.012, 0.5), (0.019, 0.4), (0.027, 0.3), (0.033, 0.25)],
        ),
    };
    let frames = ((rt60 * 1.2 + gap) * sample_rate) as usize;
    let mut out = [vec![0.0; frames], vec![0.0; frames]];
    for (side, impulse) in out.iter_mut().enumerate() {
        let mut seed: u32 =
            0x9E37_79B9 ^ (side as u32 + 1).wrapping_mul(0x85EB_CA6B) ^ space as u32;
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let mut low = 0.0_f32;
        let start = (gap * sample_rate) as usize;
        for (n, value) in impulse.iter_mut().enumerate().skip(start) {
            let t = (n - start) as f32 / sample_rate;
            // -60 dB at rt60: 10^(-3 t / rt60).
            let envelope = 10_f32.powf(-3.0 * t / rt60);
            let brightness = 1.0 - (1.0 - end_brightness) * (t / (rt60 * 1.2)).min(1.0);
            let a = 1.0 - (-2.0 * PI * (500.0 + 15_000.0 * brightness) / sample_rate).exp();
            low += a * (noise() - low);
            *value = low * envelope;
        }
        for (i, (time, gain)) in reflections.iter().enumerate() {
            // The two sides get the reflections at slightly different times.
            let at = ((time + 0.0007 * side as f32 * (i as f32 + 1.0)) * sample_rate) as usize;
            if let Some(v) = impulse.get_mut(at) {
                *v += gain * if (i + side) % 2 == 0 { 1.0 } else { -1.0 };
            }
        }
        let energy: f32 = impulse.iter().map(|v| v * v).sum();
        let scale = (0.5 / energy.max(1e-12)).sqrt();
        impulse.iter_mut().for_each(|v| *v *= scale);
    }
    out
}
