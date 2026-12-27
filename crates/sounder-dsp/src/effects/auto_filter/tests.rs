use super::*;
use crate::analysis::{has_subnormal, rms};
use crate::param::defaults;

const RATE_HZ: f32 = 48_000.0;

fn run(changes: &[(usize, f32)], hz: f32, amplitude: f32, frames: usize) -> Vec<f32> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = AutoFilter::new(RATE_HZ, &params);
    (0..frames)
        .map(|n| {
            let x = amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE_HZ).sin();
            device.process(x, x).0
        })
        .collect()
}

#[test]
fn low_pass_without_modulation_cuts_high_frequencies() {
    let fixed = [(LFO_AMOUNT, 0.0), (RESONANCE, 0.0)];
    let high = rms(&run(&fixed, 8_000.0, 0.5, 9_600)[4_800..]);
    let low = rms(&run(&fixed, 200.0, 0.5, 9_600)[4_800..]);
    assert!(high < low * 0.05, "{high} {low}");
}

#[test]
fn display_value_follows_the_lfo() {
    let mut params = defaults(&PARAMS);
    params[LFO_AMOUNT] = 2.0;
    params[RATE] = 2.0;
    let mut device = AutoFilter::new(RATE_HZ, &params);
    assert!(device.display_value().is_nan());
    let mut seen = Vec::new();
    for frame in 0..RATE_HZ as usize {
        device.process(0.0, 0.0);
        if frame % 2_400 == 0 {
            seen.push(device.display_value());
        }
    }
    let low = seen.iter().copied().fold(f32::MAX, f32::min);
    let high = seen.iter().copied().fold(0.0, f32::max);
    // Two octaves around the base cutoff: the value moves far up and down.
    assert!(high > 2.0 * low, "{low} {high}");
}

#[test]
fn envelope_opens_the_filter_on_a_loud_signal() {
    let base = [(LFO_AMOUNT, 0.0), (CUTOFF, 200.0)];
    let closed = rms(&run(&base, 3_000.0, 0.8, 9_600)[4_800..]);
    let open = rms(&run(&[base[0], base[1], (ENV_AMOUNT, 4.0)], 3_000.0, 0.8, 9_600)[4_800..]);
    assert!(open > closed * 4.0, "{open} {closed}");
}

#[test]
fn synced_lfo_follows_the_transport() {
    // 1 bar at 120 BPM is 2 s. A square LFO of 4 octaves around 1 kHz
    // switches the cutoff between 62 Hz and 16 kHz each second.
    let mut params = defaults(&PARAMS);
    params[SHAPE] = 4.0;
    params[SYNC] = 3.0;
    params[LFO_AMOUNT] = 4.0;
    let mut device = AutoFilter::new(RATE_HZ, &params);
    device.set_transport(&TransportInfo {
        playing: true,
        tempo: 120.0,
        beats_per_frame: 2.0 / RATE_HZ as f64,
        ..TransportInfo::default()
    });
    let out: Vec<f32> = (0..192_000)
        .map(|n| {
            let x = 0.5 * (std::f32::consts::TAU * 5_000.0 * n as f32 / RATE_HZ).sin();
            device.process(x, x).0
        })
        .collect();
    let open = rms(&out[4_800..43_200]);
    let closed = rms(&out[52_800..91_200]);
    let open_again = rms(&out[100_800..139_200]);
    assert!(
        open > closed * 10.0 && open_again > closed * 10.0,
        "{open} {closed}"
    );
    assert!(!has_subnormal(&out));
}
