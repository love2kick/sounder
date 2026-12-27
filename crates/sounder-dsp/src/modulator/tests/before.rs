//! The modulators with the values of an older project give the same samples as before phase 180.

use super::super::old;
use super::*;
use crate::effects::testing::Noise;

/// The sizes of the parts between two reads, with the ones of blocks of 96, 240 and 441 frames.
const PARTS: [usize; 9] = [32, 32, 32, 16, 9, 23, 1, 31, 256];

/// Run both devices while the old values move, also in sync, with jumps of the song and with notes.
fn compare(name: &str, infos: &'static [ParamInfo], old: &mut dyn Device, new: &mut dyn Device) {
    let mut noise = Noise(3);
    let mut song = TransportInfo {
        tempo: 133.0,
        beats_per_frame: 133.0 / 60.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    for n in 0..6_000 {
        if n % 50 == 0 {
            let index = ((0.5 + 0.5 * noise.next()) * infos.len() as f32) as usize % infos.len();
            let value = infos[index].from_normalized(0.5 + 0.5 * noise.next());
            old.set_param(index, value);
            new.set_param(index, value);
        }
        if n % 700 == 0 {
            song.playing = n % 1_400 == 0;
            song.beats = f64::from(noise.next().abs()) * 50.0;
        }
        old.set_transport(&song);
        new.set_transport(&song);
        // A note of the track starts nothing again: Retrigger is off.
        new.note_start(n % 13);
        let count = PARTS[n % PARTS.len()];
        let mut frames: Vec<(f32, f32)> =
            (0..count).map(|_| (noise.next(), noise.next())).collect();
        if n % 5 == 0 {
            for frame in &frames {
                if n % 10 == 0 {
                    old.set_sidechain(frame.1, frame.0 * 0.1);
                    new.set_sidechain(frame.1, frame.0 * 0.1);
                }
                old.process(frame.0, frame.1);
                new.process(frame.0, frame.1);
            }
        } else {
            old.process_frames(&mut frames.clone());
            let before = frames.clone();
            new.process_frames(&mut frames);
            assert_eq!(frames, before, "{name}: the audio passes");
        }
        song = song.advanced(count as u32);
        let [a, b] = [&*old, &*new].map(|d| (d.modulation().unwrap(), d.modulation_is_bipolar()));
        assert_eq!((a.0.to_bits(), a.1), (b.0.to_bits(), b.1), "{name} {n}");
    }
}

#[test]
fn the_old_values_give_the_same_samples() {
    let lfo_infos: &'static [ParamInfo] = &lfo::OLD_RANGE_PARAMS[..5];
    compare(
        "LFO",
        lfo_infos,
        &mut old::LfoModulator::new(RATE, &[]),
        &mut LfoModulator::new(RATE, &defaults(lfo_infos)),
    );
    compare(
        "envelope follower",
        &follower::PARAMS[..3],
        &mut old::EnvelopeFollower::new(RATE, &[]),
        &mut EnvelopeFollower::new(RATE, &[]),
    );
    let step_infos: &'static [ParamInfo] = &steps::OLD_RANGE_PARAMS[..steps::SWING];
    compare(
        "step modulator",
        step_infos,
        &mut old::StepModulator::new(RATE, &[]),
        &mut StepModulator::new(RATE, &defaults(step_infos)),
    );
    compare(
        "random modulator",
        &random::PARAMS[..3],
        &mut old::RandomModulator::new(RATE, &[]),
        &mut RandomModulator::new(RATE, &[]),
    );
}
