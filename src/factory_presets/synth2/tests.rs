use sounder_dsp::analysis::peak;
use sounder_dsp::{Instrument, Synth2};
use sounder_engine::{InstrumentKind, instrument_params};

use super::*;

const RATE: f32 = 48_000.0;

/// Render a chord (0.8 s held, 0.4 s release), then a low and a high note
/// (0.5 s held, 0.3 s release each).
fn render(values: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut synth = Synth2::new(RATE, values);
    let mut out = (Vec::new(), Vec::new());
    for (notes, hold, release) in [
        (&[48, 55, 64][..], 0.8, 0.4),
        (&[33], 0.5, 0.3),
        (&[84], 0.5, 0.3),
    ] {
        for note in notes {
            synth.note_on(*note, 100);
        }
        let hold = (hold * RATE) as usize;
        for frame in 0..hold + (release * RATE) as usize {
            if frame == hold {
                for note in notes {
                    synth.note_off(*note);
                }
            }
            let (l, r) = synth.next_frame();
            out.0.push(l);
            out.1.push(r);
        }
    }
    out
}

#[test]
fn presets_play_clean() {
    let params = instrument_params(InstrumentKind::Synth2);
    for (name, _, changes) in PRESETS {
        let values = super::super::values(params, changes);
        let (left, right) = render(&values);
        for side in [&left, &right] {
            assert!(side.iter().all(|s| s.is_finite()), "{name}: not finite");
            let p = peak(side);
            assert!(p < 1.0, "{name}: clips at {p}");
            assert!(p > 0.03, "{name}: too quiet at {p}");
            let mean = side.iter().sum::<f32>() / side.len() as f32;
            assert!(mean.abs() < 0.01, "{name}: DC {mean}");
        }
    }
}

/// Render each preset with the mod wheel, pressure, slide, bend and a
/// playing transport, so the matrix sources and the synced LFOs run.
fn render_with_expression(values: &[f32]) -> Vec<f32> {
    use sounder_core::midi::ControlKind;
    use sounder_dsp::{Device, TransportInfo};
    let mut synth = Synth2::new(RATE, values);
    synth.set_transport(&TransportInfo {
        playing: true,
        tempo: 128.0,
        beats_per_frame: 128.0 / 60.0 / f64::from(RATE),
        ..TransportInfo::default()
    });
    synth.control(ControlKind::Cc(1), 70);
    synth.control(ControlKind::ChannelPressure, 50);
    let mut out = Vec::new();
    for (notes, hold, release) in [
        (&[48, 55, 64][..], 0.6, 0.3),
        (&[33], 0.4, 0.2),
        (&[84], 0.4, 0.2),
    ] {
        for note in notes {
            synth.note_on(*note, 100);
            synth.control(ControlKind::PolyPressure(*note), 90);
            synth.control(ControlKind::NoteSlide(*note), 30);
            synth.control(ControlKind::NoteBend(*note), 8_600);
        }
        let hold = (hold * RATE) as usize;
        for frame in 0..hold + (release * RATE) as usize {
            if frame == hold {
                for note in notes {
                    synth.note_off(*note);
                }
            }
            let (l, r) = synth.next_frame();
            out.push(l);
            out.push(r);
        }
    }
    out
}

/// The null test of the presets against reference renders of an older build.
///
/// Set `SOUNDER_PRESET_REF` to a folder. A preset with no file there gets
/// its render written. A preset with a file gets compared: the peak of the
/// difference must stay under -80 dBFS.
#[test]
#[ignore = "needs the reference folder in SOUNDER_PRESET_REF"]
fn presets_null_against_reference() {
    let Ok(folder) = std::env::var("SOUNDER_PRESET_REF") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let params = instrument_params(InstrumentKind::Synth2);
    let mut worst = f32::NEG_INFINITY;
    for (name, _, changes) in PRESETS {
        let values = super::super::values(params, changes);
        let render = render_with_expression(&values);
        let path = folder.join(format!("{}.f32", name.replace(' ', "_")));
        let Ok(bytes) = std::fs::read(&path) else {
            let bytes: Vec<u8> = render.iter().flat_map(|s| s.to_le_bytes()).collect();
            std::fs::write(&path, bytes).unwrap();
            continue;
        };
        let reference: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        assert_eq!(reference.len(), render.len(), "{name}");
        let diff = reference
            .iter()
            .zip(&render)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        let db = 20.0 * diff.max(1e-12).log10();
        println!("{name}: difference peak {db:.1} dBFS");
        worst = worst.max(db);
        assert!(db < -80.0, "{name}: difference peak {db:.1} dBFS");
    }
    println!("worst difference peak {worst:.1} dBFS");
}

#[test]
fn categories_have_presets_with_tags() {
    assert!(PRESETS.len() >= 60, "{}", PRESETS.len());
    for category in ["bass", "lead", "pad", "keys", "pluck", "arp", "fx", "drums"] {
        let count = PRESETS
            .iter()
            .filter(|(_, tags, _)| tags.first() == Some(&category))
            .count();
        assert!(count >= 5, "{category}: {count}");
    }
    let mut names: Vec<&str> = PRESETS.iter().map(|(name, _, _)| *name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), PRESETS.len());
}
