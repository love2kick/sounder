//! Offline render and measurements for the tests of the synth plugins.
//!
//! The functions drive a [`SynthEngine`] directly, without CLAP, at a fixed
//! sample rate. The measurements come from [`sounder_dsp::analysis`].

use sounder_core::wave::WavePatch;
use sounder_dsp::TransportInfo;
use sounder_dsp::analysis::{has_subnormal, magnitude};
use sounder_modkit::{Kit, ModPatch};

use crate::engine::{SynthDef, SynthEngine};
use crate::params::ParamSpec;
use crate::waves::WaveBanks;

/// The block size of the offline render, the same as a typical host block.
pub const BLOCK: usize = 256;

/// Make the engine of `D` and give it the parameter values (one for each spec).
pub fn engine_with<D: SynthDef>(sample_rate: f32, values: &[f64]) -> D::Engine {
    let mut engine = D::engine(sample_rate);
    for (index, spec) in D::PARAMS.iter().enumerate() {
        let value = values.get(index).copied().unwrap_or(spec.default);
        engine.set_param(index, value as f32);
    }
    engine
}

/// Check the sections of `D` ([`SynthDef::GROUPS`]): the first starts at
/// parameter 0, the starts go up, each start is a parameter, and each name is
/// not empty.
///
/// # Panics
///
/// Panics with the bad section if a check fails.
pub fn assert_groups<D: SynthDef>() {
    let groups = D::GROUPS;
    assert_eq!(
        groups.first().map(|g| g.0),
        Some(0),
        "the first section starts at 0"
    );
    for pair in groups.windows(2) {
        assert!(pair[0].0 < pair[1].0, "sections out of order: {pair:?}");
    }
    for (start, name) in groups {
        assert!(
            *start < D::PARAMS.len(),
            "section {name} starts after the last parameter"
        );
        assert!(!name.is_empty(), "section at {start} has no name");
    }
}

/// Check the parameters of `D` against the text file `path`: the index, the ID, the name, the
/// range, the default, the unit and the steps of each parameter.
///
/// Projects and presets save the IDs, and the routes of the Mod kit save the indexes. A changed
/// line breaks them. New parameters go to the end: run the test with `SOUNDER_UPDATE_SNAPSHOT=1`
/// to write the file again.
///
/// # Panics
///
/// Panics if a parameter is not the same as its line, or if the file cannot be written.
pub fn assert_param_table<D: SynthDef>(path: &std::path::Path) {
    use std::fmt::Write as _;

    let mut table = String::new();
    for (index, spec) in D::PARAMS.iter().enumerate() {
        let ParamSpec {
            id,
            name,
            min,
            max,
            default,
            unit,
            steps,
            mutation: _,
        } = spec;
        write!(
            table,
            "{index} | {id} | {name} | {min} to {max} | {default} | {unit}"
        )
        .expect("a text");
        writeln!(table, " | {}", steps.join(", ")).expect("a text");
    }
    if std::env::var_os("SOUNDER_UPDATE_SNAPSHOT").is_some() {
        std::fs::write(path, &table).expect("the parameter table");
    }
    // Git on Windows can change the line ends of the file.
    let saved = std::fs::read_to_string(path).unwrap_or_default();
    for (line, saved) in table.lines().zip(saved.lines()) {
        assert_eq!(line, saved, "{}", path.display());
    }
    assert_eq!(
        table.lines().count(),
        saved.lines().count(),
        "{}",
        path.display()
    );
}

/// Render `frames` frames in blocks of [`BLOCK`] with a stopped transport. Give left and right.
pub fn render<E: SynthEngine>(engine: &mut E, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    let transport = TransportInfo::default();
    for (l, r) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
        engine.render(l, r, &transport);
    }
    (left, right)
}

/// Play `key` for `hold` frames, then release it and render `tail` frames more. Give the left side.
pub fn render_note<E: SynthEngine>(
    engine: &mut E,
    key: u8,
    velocity: f32,
    hold: usize,
    tail: usize,
) -> Vec<f32> {
    engine.note_on(key, velocity);
    let (mut out, _) = render(engine, hold);
    engine.note_off(key);
    out.extend(render(engine, tail).0);
    out
}

/// Render a preset of `D` for a null test: a chord with the mod wheel, the
/// pressure and the pitch bend, while the transport plays at 120 BPM. Give
/// the left and right samples one after the other.
pub fn render_preset<D: SynthDef>(sample_rate: f32, changes: &[(u32, f64)]) -> Vec<f32> {
    let values = crate::params::preset_values(D::PARAMS, changes);
    render_values::<D>(
        sample_rate,
        &values,
        &ModPatch::default(),
        &WavePatch::default(),
    )
}

/// Render the parameter `values`, the Mod kit `kit` and the wavetables
/// `waves` of `D` like [`render_preset`].
pub fn render_values<D: SynthDef>(
    sample_rate: f32,
    values: &[f64],
    kit: &ModPatch,
    waves: &WavePatch,
) -> Vec<f32> {
    let mut engine = engine_with::<D>(sample_rate, values);
    if !kit.is_empty() {
        engine.swap_kit(&mut Kit::new(kit));
    }
    if !waves.is_empty() {
        engine.swap_waves(&mut WaveBanks::new(waves));
    }
    engine.set_expression(&crate::Expression {
        bend: 0.1,
        modulation: 0.5,
        pressure: 0.3,
        sustain: false,
    });
    let mut transport = TransportInfo {
        playing: true,
        tempo: 120.0,
        beats_per_frame: 2.0 / f64::from(sample_rate),
        ..TransportInfo::default()
    };
    let notes = [48, 60, 64, 67];
    let hold = sample_rate as usize;
    let total = hold + hold / 2;
    let (mut left, mut right) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
    let mut out = Vec::with_capacity(2 * total);
    for (n, note) in notes.iter().enumerate() {
        engine.note_on(*note, 0.5 + 0.1 * n as f32);
    }
    for start in (0..total).step_by(BLOCK) {
        if start == hold {
            for (n, note) in notes.iter().enumerate() {
                engine.set_release_velocity(*note, 0.2 * n as f32);
                engine.note_off(*note);
            }
        }
        engine.render(&mut left, &mut right, &transport);
        transport = transport.advanced(BLOCK as u32);
        out.extend(left.iter().zip(&right).flat_map(|(l, r)| [*l, *r]));
    }
    out
}

/// The null test of the presets of `D` against reference renders of an
/// older build (see [`render_preset`]).
///
/// A preset with no file in `folder` gets its render written. A preset with
/// a file gets compared. Give the worst peak of the differences in dBFS.
///
/// # Panics
///
/// Panics if the folder cannot be written or a render has another length.
pub fn null_against_reference<D: SynthDef>(
    folder: &std::path::Path,
    presets: &[(&str, &[(u32, f64)])],
) -> f32 {
    null_renders(
        folder,
        presets
            .iter()
            .map(|(name, changes)| (name.to_string(), render_preset::<D>(48_000.0, changes))),
    )
}

/// The null test of `renders` (a name and the samples of [`render_values`])
/// against the files of an older build in `folder`, as
/// [`null_against_reference`] does. Give the worst peak of the differences in dBFS.
///
/// # Panics
///
/// Panics if the folder cannot be written or a render has another length.
pub fn null_renders(
    folder: &std::path::Path,
    renders: impl Iterator<Item = (String, Vec<f32>)>,
) -> f32 {
    std::fs::create_dir_all(folder).expect("the reference folder");
    let mut worst = f32::NEG_INFINITY;
    for (name, render) in renders {
        let path = folder.join(format!("{}.f32", name.replace(' ', "_")));
        let Ok(bytes) = std::fs::read(&path) else {
            let bytes: Vec<u8> = render.iter().flat_map(|s| s.to_le_bytes()).collect();
            std::fs::write(&path, bytes).expect("a reference file");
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
    }
    worst
}

/// Give the part of the signal energy that is not at a harmonic of `fundamental`.
///
/// 0 is a clean periodic sound, 1 is only noise or aliasing. Use a whole
/// number of cycles of the fundamental for an exact result. The harmonics
/// above half the sample rate are not counted: there, only aliasing can be.
pub fn inharmonic_ratio(signal: &[f32], fundamental: f32, sample_rate: f32) -> f32 {
    let total: f32 = signal.iter().map(|x| x * x).sum::<f32>() / signal.len().max(1) as f32;
    if total <= 0.0 {
        return 0.0;
    }
    let mut harmonic = 0.0;
    let mut frequency = fundamental;
    while frequency < sample_rate / 2.0 {
        let amplitude = magnitude(signal, frequency, sample_rate);
        harmonic += amplitude * amplitude / 2.0;
        frequency += fundamental;
    }
    (1.0 - harmonic / total).clamp(0.0, 1.0)
}

/// Give how much the brightness of `signal` moves: the largest brightness
/// of the windows of `window` samples over the smallest one. The brightness
/// of a window is the energy of the slope over the energy of the signal (it
/// grows with the square of the frequency).
pub fn brightness_spread(signal: &[f32], window: usize) -> f32 {
    let values: Vec<f32> = signal
        .chunks_exact(window)
        .map(|w| {
            let slope: f32 = w.windows(2).map(|p| (p[1] - p[0]).powi(2)).sum();
            slope / w.iter().map(|x| x * x).sum::<f32>().max(1e-12)
        })
        .collect();
    let high = values.iter().copied().fold(0.0, f32::max);
    let low = values.iter().copied().fold(f32::INFINITY, f32::min);
    high / low.max(1e-12)
}

/// Tell if the signal has a sample that is not finite or is subnormal.
pub fn has_bad_samples(signal: &[f32]) -> bool {
    signal.iter().any(|x| !x.is_finite()) || has_subnormal(signal)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn pure_saw_is_harmonic_and_noise_is_not() {
        let fundamental = 200.0;
        // An additive saw with only the harmonics below half the sample rate.
        let saw: Vec<f32> = (0..48_000)
            .map(|i| {
                let t = i as f32 / RATE;
                (1..120)
                    .map(|k| (2.0 * PI * fundamental * k as f32 * t).sin() / k as f32)
                    .sum()
            })
            .collect();
        assert!(inharmonic_ratio(&saw, fundamental, RATE) < 0.01);
        let mut seed = 1_u32;
        let noise: Vec<f32> = (0..48_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                seed as f32 / u32::MAX as f32 - 0.5
            })
            .collect();
        assert!(inharmonic_ratio(&noise, fundamental, RATE) > 0.9);
    }

    #[test]
    fn bad_samples() {
        assert!(has_bad_samples(&[0.0, f32::NAN]));
        assert!(has_bad_samples(&[1e-42]));
        assert!(!has_bad_samples(&[0.0, 0.5, -1.0]));
    }
}
