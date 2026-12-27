//! What the presets of the gate do with drums, a voice and other sounds.

use std::path::Path;

use sounder_core::level::db_to_gain;
use sounder_dsp::effects::gate;
use sounder_dsp::{Device, Gate};

use super::{GATE, values};

/// The sample rate of the tests in Hz.
pub(super) const RATE: u32 = 48_000;

/// The frames of an eighth note at 120 BPM.
const EIGHTH: usize = 12_000;

pub(super) type Sound = Vec<(f32, f32)>;

/// Read a file of the folder `demo/audio`.
pub(super) fn sound(file: &str) -> Sound {
    use sounder_io::import::{ImportOptions, ImportedSource, import_into_memory};
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("demo/audio")
        .join(file);
    let options = ImportOptions {
        sample_rate: RATE,
        cache_dir: sounder_test_dir::process_dir().to_path_buf(),
        stream_threshold: u64::MAX,
    };
    let imported = import_into_memory(&path, &options).unwrap();
    let ImportedSource::Memory(audio) = imported.source else {
        panic!("{file} is not in memory");
    };
    (0..audio.frames()).map(|n| audio.stereo_frame(n)).collect()
}

/// Give the mean level of a sound in dB.
pub(super) fn level<'a>(sound: impl IntoIterator<Item = &'a (f32, f32)>) -> f32 {
    let (mut power, mut count) = (0.0, 0);
    for frame in sound {
        power += f64::from(frame.0).powi(2) + f64::from(frame.1).powi(2);
        count += 2;
    }
    (10.0 * (power / f64::from(count) + 1e-20).log10()) as f32
}

/// Give the gate with a preset.
fn gate_of(name: &str) -> Gate {
    let (_, changes) = GATE.iter().find(|(preset, _)| *preset == name).unwrap();
    Gate::new(RATE as f32, &values(&gate::PARAMS, changes))
}

/// The sounds of the test: kick, hi-hat, snare.
const KITS: [[&str; 3]; 4] = [
    [
        "kicks/kick_909",
        "hats/hat_closed_tight",
        "snares/snare_tight",
    ],
    [
        "kicks/kick_808_short",
        "hats/hat_closed_metal",
        "snares/snare_808",
    ],
    ["kicks/kick_tight", "hats/hat_pedal", "snares/snare_noise"],
    [
        "kicks/kick_industrial",
        "hats/hat_closed_dirty",
        "snares/snare_rim",
    ],
];

/// Give a drum loop at `db`: kick, hi-hat, snare, hi-hat in eighth notes for 8 seconds.
fn drum_loop(kit: [&str; 3], db: f32) -> Sound {
    let parts = kit.map(|file| sound(&format!("drums/{file}.wav")));
    let mut out = vec![(0.0, 0.0); 32 * EIGHTH];
    for (step, room) in out.chunks_mut(EIGHTH).enumerate() {
        let part = [0, 1, 2, 1][step % 4];
        let gain = [0.8, 0.35, 0.8][part] * db_to_gain(db);
        for (out, x) in room.iter_mut().zip(parts[part].iter().take(9_000)) {
            *out = (x.0 * gain, x.1 * gain);
        }
    }
    out
}

/// Give the change of the level of the kicks, hi-hats and snares of a loop in dB, in the first
/// 100 ms of each hit.
fn changes(gate: &mut Gate, input: &Sound) -> [f32; 3] {
    let mut out = input.clone();
    gate.process_frames(&mut out);
    [0, 1, 2].map(|part| {
        let hits = |sound: &Sound| -> Sound {
            let steps = sound.chunks(EIGHTH).enumerate().skip(4);
            let steps = steps.filter(|(step, _)| [0, 1, 2, 1][step % 4] == part);
            steps.flat_map(|(_, hit)| hit[..4_800].to_vec()).collect()
        };
        level(&hits(&out)) - level(&hits(input))
    })
}

/// "Kick only" keeps the kick and makes the others quieter, "Snare without kick" keeps the snare,
/// and "Tight drums" keeps all hits, at the usual level of a drum loop.
#[test]
fn the_drum_presets_keep_the_drums_of_their_names() {
    for kit in KITS {
        for db in [-6.0, -12.0] {
            let input = drum_loop(kit, db);
            let [kick, hat, _] = changes(&mut gate_of("Kick only"), &input);
            assert!(kick > -2.0 && hat < -8.0, "{kit:?} {db}: {kick} {hat}");
            let [kick, _, snare] = changes(&mut gate_of("Snare without kick"), &input);
            assert!(kick < -10.0 && snare > -2.0, "{kit:?} {db}: {kick} {snare}");
            let all = changes(&mut gate_of("Tight drums"), &input);
            assert!(
                all.iter().all(|change| *change > -2.0),
                "{kit:?} {db}: {all:?}"
            );
        }
        // A snare has low sound too: a loud one can open the gate of the kick.
        let [_, _, snare] = changes(&mut gate_of("Kick only"), &drum_loop(kit, -12.0));
        assert!(snare < -20.0, "{kit:?}: {snare}");
    }
}

/// The time between two hits of "Tight drums" has less of the noise of the room.
#[test]
fn tight_drums_makes_the_time_between_the_hits_quieter() {
    let mut input = drum_loop(KITS[0], -6.0);
    let mut seed = 1_u32;
    for frame in &mut input {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = 0.005 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
        *frame = (frame.0 + noise, frame.1 + noise);
    }
    let mut out = input.clone();
    gate_of("Tight drums").process_frames(&mut out);
    let ends = |sound: &Sound| -> Sound {
        let steps = sound.chunks(EIGHTH);
        steps.flat_map(|hit| hit[EIGHTH - 960..].to_vec()).collect()
    };
    let change = level(&ends(&out)) - level(&ends(&input));
    assert!(change < -12.0, "{change}");
}

/// "Quiet voice pauses" does not change the words, and the pauses go down by its 14 dB.
#[test]
fn the_voice_preset_changes_only_the_pauses() {
    let words = sound("vocal_count_in.wav");
    // Three seconds of breath and room noise at -52 dB after the words.
    let mut input = words.clone();
    input.resize(words.len() + 3 * RATE as usize, (0.0, 0.0));
    let mut seed = 1_u32;
    for frame in &mut input {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = 0.0025 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
        *frame = (frame.0 + noise, frame.1 + noise);
    }
    for db in [0.0, -12.0] {
        let gain = db_to_gain(db);
        let input: Sound = input.iter().map(|x| (x.0 * gain, x.1 * gain)).collect();
        let mut out = input.clone();
        gate_of("Quiet voice pauses").process_frames(&mut out);
        let change = |part: std::ops::Range<usize>| level(&out[part.clone()]) - level(&input[part]);
        let words = change(0..words.len());
        assert!(words > -0.5, "{db}: {words}");
        let pause = change(input.len() - RATE as usize..input.len());
        assert!((pause + 14.0).abs() < 0.5, "{db}: {pause}");
    }
}

/// "Side-chain chop" plays a pad in the rhythm of the drums on its side-chain.
#[test]
fn side_chain_chop_follows_the_drums() {
    let drums = drum_loop(KITS[0], -6.0);
    let mut gate = gate_of("Side-chain chop");
    let out: Sound = (drums.iter())
        .map(|side| {
            gate.set_sidechain(side.0, side.1);
            gate.process(0.1, 0.1)
        })
        .collect();
    for hit in out.chunks(EIGHTH).step_by(4) {
        let (start, end) = (level(&hit[240..1_200]), level(&hit[EIGHTH - 480..]));
        assert!(start > -20.5 && end < -38.0, "{start} {end}");
    }
}

/// No preset but "Init" makes a sound silent, also a sound without anything for its detector.
#[test]
fn no_gate_preset_makes_a_sound_silent() {
    for (name, _) in &GATE[1..] {
        for hz in [40.0, 500.0, 9_000.0] {
            let tone =
                |n: usize| 0.05 * (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin();
            let input: Sound = (0..96_000).map(|n| (tone(n), tone(n))).collect();
            let mut out = input.clone();
            gate_of(name).process_frames(&mut out);
            let change = level(&out[48_000..]) - level(&input[48_000..]);
            assert!(change > -24.1, "{name} at {hz} Hz: {change} dB");
        }
    }
}
