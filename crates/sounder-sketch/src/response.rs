//! The response of the filter of Sketch for a picture of its curve.

use sounder_dsp::filter::{StackedSvf, SvfTap};

/// Give the gain in dB at `hz` of the low-pass filter of a voice at `cutoff`
/// (Hz) and `resonance` (0 to 1) at the sample rate `rate`.
pub fn response_db(hz: f32, cutoff: f32, resonance: f32, rate: f32) -> f32 {
    StackedSvf::response_db(SvfTap::Low, false, hz, cutoff, resonance, rate)
}

#[cfg(test)]
mod tests {
    use sounder_dsp::Svf;

    use super::*;

    const RATE: f32 = 48_000.0;

    /// Measure the gain in dB of the filter of a voice for a sine at `hz`.
    fn measured_db(hz: f32, cutoff: f32, resonance: f32) -> f32 {
        let mut filter = Svf::new();
        let frames = RATE as usize;
        let mut sum = (0.0_f64, 0.0_f64);
        for n in 0..2 * frames {
            let phase = std::f64::consts::TAU * f64::from(hz) * n as f64 / f64::from(RATE);
            let out = filter.process(phase.sin() as f32, cutoff, resonance, RATE);
            // The first second is for the ring of the filter.
            if n >= frames {
                sum.0 += f64::from(out) * phase.sin();
                sum.1 += f64::from(out) * phase.cos();
            }
        }
        let gain = 2.0 * sum.0.hypot(sum.1) / frames as f64;
        20.0 * gain.log10() as f32
    }

    #[test]
    fn the_curve_is_the_gain_of_the_filter_of_a_voice() {
        for (cutoff, resonance) in [(300.0, 0.0), (1_000.0, 0.5), (8_000.0, 0.9)] {
            for hz in [100.0, 300.0, 1_000.0, 4_000.0, 8_000.0, 16_000.0] {
                let curve = response_db(hz, cutoff, resonance, RATE);
                let real = measured_db(hz, cutoff, resonance);
                assert!(
                    (curve - real).abs() < 0.2,
                    "{hz} Hz, cutoff {cutoff}, resonance {resonance}: {curve} dB, not {real} dB"
                );
            }
        }
    }
}
