//! The spectrum at the output: false tones of the rate change, and the partials of ring
//! modulation and sync.

use rustfft::{FftPlanner, num_complex::Complex};
use sounder_mdrc::{ChipBank, Clock, Version, VoiceRegisters, Waves};

/// The frames of a spectrum.
const FRAMES: usize = 8_192;

/// The level of each frequency step of `rate / FRAMES` Hz.
struct Spectrum {
    levels: Vec<f64>,
    step: f64,
}

impl Spectrum {
    /// Measure voice 1 with the waves of `voices` after their attack.
    fn of(clock: Clock, rate: f64, voices: &[VoiceRegisters]) -> Self {
        let mut bank = ChipBank::new(1, Version::Mos8580, rate);
        bank.set_clock(clock);
        for (index, voice) in voices.iter().enumerate() {
            let held = VoiceRegisters {
                gate: true,
                sustain: 15,
                ..*voice
            };
            bank.chip_mut(0)
                .expect("the bank has a chip")
                .set_voice(index, held);
        }
        let mut left = vec![0.0; FRAMES + 2_048];
        let mut right = left.clone();
        bank.render(&mut left, &mut right);
        // The window Blackman-Harris with 4 terms: its side lobes are below -92 dB.
        let mut data: Vec<Complex<f64>> = left[2_048..]
            .iter()
            .enumerate()
            .map(|(at, x)| {
                let turn = std::f64::consts::TAU * at as f64 / FRAMES as f64;
                let window = 0.35875 - 0.48829 * turn.cos() + 0.14128 * (2.0 * turn).cos()
                    - 0.01168 * (3.0 * turn).cos();
                Complex::new(f64::from(*x) * window, 0.0)
            })
            .collect();
        FftPlanner::new()
            .plan_fft_forward(FRAMES)
            .process(&mut data);
        let levels = data[..FRAMES / 2].iter().map(|x| x.norm()).collect();
        Self {
            levels,
            step: rate / FRAMES as f64,
        }
    }

    /// Give the highest level within 4 steps of `hz`.
    fn at(&self, hz: f64) -> f64 {
        let center = (hz / self.step).round() as usize;
        let near = &self.levels[center.saturating_sub(4)..=center + 4];
        near.iter().copied().fold(0.0, f64::max)
    }

    /// Give the highest level up to `limit` Hz that is not a partial of `base`, in dB relative
    /// to the strongest level.
    fn highest_false_tone(&self, base: f64, limit: f64) -> f64 {
        let strongest = self.levels[8..].iter().copied().fold(0.0, f64::max);
        let last = (limit / self.step) as usize;
        let tones = (8..last).filter(|at| {
            let hz = *at as f64 * self.step;
            (hz - (hz / base).round() * base).abs() > 6.0 * self.step
        });
        let highest = tones.map(|at| self.levels[at]).fold(0.0, f64::max);
        20.0 * (highest / strongest).log10()
    }
}

fn voice(clock: Clock, waves: Waves, hz: f64) -> VoiceRegisters {
    VoiceRegisters {
        // An odd step visits all states of the phase: the false tones are then not on partials.
        frequency: clock.register(hz) | 1,
        pulse_width: 1_024,
        waves,
        ..VoiceRegisters::default()
    }
}

#[test]
fn false_tones_stay_at_the_level_of_the_chip_clock() {
    // The limits are the calculated values of the design and 1 dB: 440, 880, 1760, 3520 Hz.
    for (waves, limits) in [
        (Waves::SAW, [-72.7, -60.2, -54.4, -48.7]),
        // The design has the pulse relative to its constant part, which is 0.9 dB above the first
        // partial. These are its values relative to the first partial.
        (Waves::PULSE, [-69.8, -57.8, -52.0, -46.1]),
    ] {
        for (hz, limit) in [440.0, 880.0, 1_760.0, 3_520.0].into_iter().zip(limits) {
            for (clock, rate, top) in [
                (Clock::Pal, 48_000.0, 20_000.0),
                (Clock::Ntsc, 48_000.0, 20_000.0),
                (Clock::Pal, 44_100.0, 16_000.0),
                (Clock::Pal, 96_000.0, 20_000.0),
            ] {
                let voice = voice(clock, waves, hz);
                let base = clock.frequency(voice.frequency);
                let found = Spectrum::of(clock, rate, &[voice]).highest_false_tone(base, top);
                println!("{waves:?} {hz} Hz {clock:?} {rate}: {found:.1} dB (design {limit})");
                // The design has the values for PAL and 48 kHz. At another rate other false tones
                // are the highest.
                let margin = if rate == 48_000.0 { 1.0 } else { 2.0 };
                assert!(found <= limit + margin, "{found} dB for {limit}");
            }
        }
    }
}

#[test]
fn ring_modulation_gives_the_sum_and_the_difference() {
    // Voice 1 takes voice 3 as its source. No other partial comes to these three places.
    let clock = Clock::Pal;
    let (own, source) = (1_500.0, 700.0);
    let mut voices = [voice(clock, Waves::TRIANGLE, own); 3];
    voices[1].waves = Waves::OFF;
    voices[2] = voice(clock, Waves::OFF, source);
    let plain = Spectrum::of(clock, 48_000.0, &voices);
    voices[0].ring = true;
    let ring = Spectrum::of(clock, 48_000.0, &voices);
    // The source is a square: its first partial is 4/π, and the product has half of it on each
    // side of the triangle. The window can hide 0.8 dB.
    for hz in [own - source, own + source] {
        let level = ring.at(hz) / plain.at(own);
        assert!(
            (level - 2.0 / std::f64::consts::PI).abs() < 0.07,
            "{hz}: {level}"
        );
    }
    assert!(ring.at(own) < 0.15 * plain.at(own));
}

#[test]
fn sync_gives_the_voice_the_pitch_of_its_source() {
    let clock = Clock::Pal;
    let mut voices = [voice(clock, Waves::SAW, 1_500.0); 3];
    voices[1].waves = Waves::OFF;
    voices[2] = voice(clock, Waves::OFF, 1_000.0);
    let plain = Spectrum::of(clock, 48_000.0, &voices);
    voices[0].sync = true;
    let sync = Spectrum::of(clock, 48_000.0, &voices);
    let strongest = plain.at(1_500.0);
    assert!(sync.at(1_000.0) > 0.2 * strongest);
    assert!(sync.at(2_000.0) > 0.2 * strongest);
    assert!(sync.at(1_500.0) < 0.01 * strongest);
}
