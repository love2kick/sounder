//! The factory presets: one file for each category, and a text with the start times.

use std::any::Any;
use std::fmt::Write as _;
use std::path::Path;

use hound::{SampleFormat, WavSpec, WavWriter};
use sounder_dsp::TransportInfo;
use sounder_mdrc::{Mdrc, MdrcEngine, PARAMS, PRESETS, PitchStep, Preset, index};
use sounder_modkit::Kit;
use sounder_synths::params::preset_values;
use sounder_synths::testing::engine_with;
use sounder_synths::{Expression, SynthEngine};

use crate::Result;

/// The seconds of a preset and of the pause after it.
const LENGTH: f64 = 2.4;
const PAUSE: f64 = 0.3;

/// The frames of a render block.
const BLOCK: usize = 64;

/// The file names and their categories. "chord" is a tag: its presets are not in the other files.
const FILES: [(&str, &[&str]); 9] = [
    ("1_bass", &["bass"]),
    ("2_lead", &["init", "lead"]),
    ("3_arpeggio", &["arp"]),
    ("4_chords", &["chord"]),
    ("5_pads", &["pad", "strings"]),
    ("6_keys_and_plucks", &["keys", "pluck"]),
    ("7_bells", &["bell"]),
    ("8_drums", &["drums"]),
    ("9_effects", &["fx"]),
];

/// A note of a phrase: start and end in seconds, the key and the velocity.
type Note = (f64, f64, u8, f32);

/// Tell if a chord with one key is the point of `preset`.
fn is_chord(preset: &Preset) -> bool {
    preset.category != "arp" && preset.tags.contains(&"chord")
}

/// Give the notes for `preset`.
fn phrase(preset: &Preset, values: &[f64]) -> Vec<Note> {
    let one_note = values[index::VOICE_MODE] >= 2.0;
    let tables = preset.frame_tables();
    let holds_keys = (tables.pitch.steps().iter()).any(|step| matches!(step, PitchStep::Held(_)));
    let in_tempo = preset.tags.contains(&"tempo");
    let chord = |start: f64, end: f64, keys: &[u8]| -> Vec<Note> {
        keys.iter().map(|key| (start, end, *key, 0.8)).collect()
    };
    match preset.category {
        _ if holds_keys => chord(0.0, 2.2, &[57, 60, 64, 67]),
        "bass" if in_tempo => vec![(0.0, 1.0, 40, 0.8), (1.0, 2.1, 43, 0.8)],
        "bass" => vec![
            (0.0, 0.2, 40, 0.9),
            (0.25, 0.4, 40, 0.6),
            (0.5, 0.7, 43, 0.8),
            (0.75, 0.9, 40, 0.6),
            (1.0, 1.2, 47, 1.0),
            (1.25, 1.45, 45, 0.7),
            (1.5, 2.2, 40, 0.9),
        ],
        "lead" if in_tempo => vec![(0.0, 1.0, 69, 0.8), (1.0, 2.1, 72, 0.8)],
        // The keys overlap: a preset with a glide uses it.
        "lead" | "init" => vec![
            (0.0, 0.26, 69, 0.8),
            (0.25, 0.51, 72, 0.7),
            (0.5, 0.76, 74, 0.8),
            (0.75, 2.2, 76, 0.9),
        ],
        "arp" => vec![(0.0, 1.0, 57, 0.8), (1.05, 2.1, 60, 0.8)],
        "drums" => {
            let keys = if preset.tags.contains(&"tuned") {
                [43, 40, 38, 36]
            } else {
                [48; 4]
            };
            (0..4)
                .zip(keys)
                .map(|(hit, key)| {
                    let start = 0.5 * f64::from(hit);
                    (start, start + 0.2, key, [1.0, 0.6, 0.9, 0.8][hit as usize])
                })
                .collect()
        }
        "fx" => vec![(0.0, 2.1, 60, 0.8)],
        "bell" => vec![
            (0.0, 0.3, 72, 0.9),
            (0.4, 0.7, 79, 0.7),
            (0.8, 1.2, 76, 0.8),
        ],
        _ if is_chord(preset) && one_note => vec![(0.0, 1.9, 57, 0.8)],
        _ if is_chord(preset) => vec![(0.0, 0.7, 57, 0.8), (0.9, 1.9, 60, 0.9)],
        "pad" | "strings" if one_note => vec![(0.0, 1.9, 57, 0.8)],
        "pad" | "strings" => chord(0.0, 1.8, &[57, 60, 64]),
        _ => [
            chord(0.0, 0.6, &[57, 60, 64]),
            vec![
                (0.75, 0.95, 69, 0.6),
                (1.0, 1.2, 72, 0.8),
                (1.25, 1.9, 76, 1.0),
            ],
        ]
        .concat(),
    }
}

/// Play the phrase of `preset`. On a lead, the mod wheel goes up in the last note.
fn play(preset: &Preset, rate: u32) -> [Vec<f32>; 2] {
    let values = preset_values(&PARAMS, preset.changes);
    let mut engine: MdrcEngine = engine_with::<Mdrc>(rate as f32, &values);
    engine.swap_kit(&mut Kit::new(&preset.mod_patch()));
    let mut tables: Box<dyn Any + Send> = Box::new(preset.frame_tables());
    engine.swap_data(&mut tables);
    let notes = phrase(preset, &values);
    let frames = (LENGTH * f64::from(rate)) as usize;
    let start = TransportInfo {
        playing: true,
        tempo: 120.0,
        beats_per_frame: 2.0 / f64::from(rate),
        ..TransportInfo::default()
    };
    let mut sound = [vec![0.0; frames], vec![0.0; frames]];
    let [left, right] = &mut sound;
    for (at, (left, right)) in left
        .chunks_mut(BLOCK)
        .zip(right.chunks_mut(BLOCK))
        .enumerate()
    {
        let now = (at * BLOCK) as f64 / f64::from(rate);
        let next = now + BLOCK as f64 / f64::from(rate);
        for (from, to, key, velocity) in &notes {
            if (now..next).contains(from) {
                engine.note_on(*key, *velocity);
            }
            if (now..next).contains(to) {
                engine.note_off(*key);
            }
        }
        let wheel = if preset.category == "lead" {
            ((now - 1.3) / 0.7).clamp(0.0, 1.0)
        } else {
            0.0
        };
        engine.set_expression(&Expression {
            modulation: wheel as f32,
            ..Expression::default()
        });
        engine.render(left, right, &start.advanced((at * BLOCK) as u32));
    }
    // A long sound ends here with a short fade.
    let fade = rate as usize / 10;
    for side in &mut sound {
        for (left_over, x) in side[frames - fade..].iter_mut().rev().enumerate() {
            *x *= left_over as f32 / fade as f32;
        }
    }
    sound
}

/// Write the files and the text with the order. Only the chords and the pads are stereo: the files
/// must stay small.
pub fn write_all(folder: &Path) -> Result<()> {
    let mut list = String::from("MDRC, the factory presets. Start times in minutes:seconds.\n");
    for (name, categories) in FILES {
        // The other files are smaller: 32 kHz is enough for them.
        let rate = if name.ends_with("drums") {
            48_000
        } else {
            32_000
        };
        let presets: Vec<_> = PRESETS
            .iter()
            .filter(|preset| {
                let category = if is_chord(preset) {
                    "chord"
                } else {
                    preset.category
                };
                categories.contains(&category)
            })
            .collect();
        let sounds: Vec<_> = presets.iter().map(|preset| play(preset, rate)).collect();
        let wide = ["4_chords", "5_pads"].contains(&name);
        let spec = WavSpec {
            channels: if wide { 2 } else { 1 },
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(folder.join(format!("{name}.wav")), spec)?;
        writeln!(list, "\n{name}.wav")?;
        for (at, (preset, [left, right])) in presets.iter().zip(&sounds).enumerate() {
            let start = at as f64 * (LENGTH + PAUSE);
            let peak = left
                .iter()
                .chain(right)
                .fold(0.0_f32, |p, x| p.max(x.abs()));
            // A chord of many notes can be louder than full level.
            let gain = (0.95 / peak).min(1.0);
            let turned = if gain < 1.0 {
                format!("  (turned down by {:.1} dB)", -20.0 * gain.log10())
            } else {
                String::new()
            };
            writeln!(
                list,
                "  {}:{:04.1}  {}{turned}",
                start as u32 / 60,
                start % 60.0,
                preset.name
            )?;
            let silence = (PAUSE * f64::from(rate)) as usize;
            let pairs = left.iter().zip(right).map(|(l, r)| (*l, *r));
            for (left, right) in pairs.chain(std::iter::repeat_n((0.0, 0.0), silence)) {
                let middle = (left + right) / 2.0;
                let samples = if wide { &[left, right][..] } else { &[middle] };
                for sample in samples {
                    writer.write_sample((sample * gain * 32_767.0) as i16)?;
                }
            }
        }
        writer.finalize()?;
    }
    std::fs::write(folder.join("order.txt"), list)?;
    Ok(())
}
