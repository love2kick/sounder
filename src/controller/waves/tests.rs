use std::f32::consts::TAU;

use sounder_core::buffer::AudioBuffer;
use sounder_core::wave::FRAME_SIZE;
use sounder_model::{ClipModel, ClipParams, RackOwner};
use sounder_modkit::ModPatch;
use sounder_synths::kit::decode_kit;

use super::*;
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
use crate::presets;

fn synth_track(controller: &mut Controller) -> TrackId {
    controller
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
            None,
        )
        .unwrap()
}

/// Write a 16-bit WAV file of `frames` frames of 2048 samples: a sine
/// that gets more harmonics from frame to frame.
fn write_table(path: &Path, frames: usize) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for n in 0..frames * FRAME_SIZE {
        let (frame, x) = (n / FRAME_SIZE, (n % FRAME_SIZE) as f32 / FRAME_SIZE as f32);
        let value: f32 = (1..=1 + frame)
            .map(|h| (TAU * h as f32 * x).sin() / h as f32)
            .sum();
        writer.write_sample((value * 16_000.0) as i16).unwrap();
    }
    writer.finalize().unwrap();
}

#[test]
fn a_wav_file_becomes_the_table_of_an_oscillator_with_undo() {
    let folder = sounder_test_dir::TestDir::new("wt-import");
    let path = folder.join("Glass.wav");
    write_table(&path, 4);
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    let owner = ModOwner::Track(track);
    c.sent.clear();
    c.import_wavetable(owner, 1, &path, TableForm::Auto)
        .unwrap();
    let table = c.waves(owner).unwrap().tables[1].clone().unwrap();
    assert_eq!((table.name.as_str(), table.frame_count()), ("Glass", 4));
    let params = &c
        .project
        .track(track)
        .unwrap()
        .instrument
        .as_ref()
        .unwrap()
        .params;
    assert_eq!(params[osc_param(1, WAVE)], TABLE_WAVE);
    assert_eq!(params[osc_param(1, TABLE)], USER_TABLE as f32);
    // The project file keeps the table.
    let text = c.project_file_text();
    assert!(
        text.contains(&format!("version: {}", sounder_model::FORMAT_VERSION))
            && text.contains("waves:")
    );
    c.undo().unwrap();
    assert!(c.waves(owner).unwrap().is_empty());
    let params = &c
        .project
        .track(track)
        .unwrap()
        .instrument
        .as_ref()
        .unwrap()
        .params;
    assert_eq!(params[osc_param(1, TABLE)], 0.0);
    c.redo().unwrap();
    assert_eq!(c.waves(owner).unwrap().tables[1].as_deref(), Some(&*table));
    // Errors: a missing file, an oscillator out of range, a synth without tables.
    assert!(
        c.import_wavetable(owner, 0, &folder.join("none.wav"), TableForm::Auto)
            .is_err()
    );
    assert!(
        c.import_wavetable(owner, 3, &path, TableForm::Auto)
            .is_err()
    );
    let classic = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
            None,
        )
        .unwrap();
    assert!(c.waves(ModOwner::Track(classic)).is_err());
}

#[test]
fn an_audio_clip_becomes_a_table_cut_at_its_pitch() {
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    let owner = ModOwner::Track(track);
    let samples: Vec<f32> = (0..48_000)
        .map(|n| (TAU * 220.0 * n as f32 / 48_000.0).sin() * 0.5)
        .collect();
    let clip = c.add_audio_clip_for_test(ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(
            48_000,
            vec![samples.clone(), samples],
        ))),
        sample_rate: 48_000,
        params: ClipParams::full(48_000, 0.0, 48_000.0),
    });
    assert_eq!(c.audio_clips().len(), 1);
    c.wavetable_from_clip(owner, 0, clip, TableForm::Cut(8))
        .unwrap();
    let table = c.waves(owner).unwrap().tables[0].clone().unwrap();
    assert_eq!(table.frame_count(), 8);
    // One cycle of a sine in each frame: harmonic 1, no harmonic 2.
    let frame = table.frame(3);
    let harmonic = |h: f32| {
        let (mut re, mut im) = (0.0, 0.0);
        for (n, value) in frame.iter().enumerate() {
            let phase = TAU * h * n as f32 / FRAME_SIZE as f32;
            re += value * phase.cos();
            im += value * phase.sin();
        }
        (re * re + im * im).sqrt()
    };
    assert!(harmonic(2.0) < 0.01 * harmonic(1.0));
    assert!(
        c.wavetable_from_clip(owner, 0, ClipId(999), TableForm::Auto)
            .is_err()
    );
}

#[test]
fn remap_curves_and_presets_keep_the_tables() {
    let folder = sounder_test_dir::TestDir::new("wt-preset");
    let path = folder.join("Two.wav");
    write_table(&path, 2);
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    let owner = ModOwner::Track(track);
    c.import_wavetable(owner, 0, &path, TableForm::Auto)
        .unwrap();
    c.set_remap(owner, 2, vec![[0.5, 0.9], [0.0, 0.0]]).unwrap();
    // The points come in order of x.
    assert_eq!(c.waves(owner).unwrap().remaps[2], [[0.0, 0.0], [0.5, 0.9]]);
    assert!(c.set_remap(owner, 2, vec![[0.0, 0.0]; 65]).is_err());
    let state = c
        .preset_state(sounder_plugin::Owner::Instrument(track))
        .unwrap();
    let text = String::from_utf8(state).unwrap();
    assert!(text.contains("\nwaves 1 ("), "{}", &text[..200]);
    assert_eq!(presets::decode_waves(&text), *c.waves(owner).unwrap());
    // The values of the preset still read: the wavetable line is not a value.
    let values = presets::decode_values(&sounder_dsp::synth2::PARAMS, text.as_bytes()).unwrap();
    assert_eq!(values[osc_param(0, TABLE)], USER_TABLE as f32);
    // Removing the table keeps the remap curve.
    c.set_wavetable(owner, 0, None).unwrap();
    assert!(c.waves(owner).unwrap().tables[0].is_none());
    assert!(!c.waves(owner).unwrap().is_empty());
}

#[test]
fn each_editor_edit_is_one_undo_step() {
    use sounder_dsp::wavedit::{FormulaFrames, MorphMode};
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    let owner = ModOwner::Track(track);
    let formula = WaveEdit::Formula {
        text: "sin(2*pi*x) * (1 - y) + (2*x - 1) * y".into(),
        frames: FormulaFrames::Table(2),
    };
    c.edit_wavetable(owner, 0, &formula).unwrap();
    let params = |c: &Controller| {
        c.project
            .track(track)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .params
            .clone()
    };
    assert_eq!(params(&c)[osc_param(0, TABLE)], USER_TABLE as f32);
    let table = |c: &Controller| c.waves(owner).unwrap().tables[0].clone();
    assert_eq!(table(&c).unwrap().frame_count(), 2);
    let morph = WaveEdit::Morph {
        keys: vec![0, 1],
        frames: 16,
        mode: MorphMode::Spectral,
    };
    c.edit_wavetable(owner, 0, &morph).unwrap();
    c.edit_wavetable(owner, 0, &WaveEdit::RemoveFrame(3))
        .unwrap();
    assert_eq!(table(&c).unwrap().frame_count(), 15);
    assert_eq!(c.undo().unwrap(), "Remove frame");
    assert_eq!(table(&c).unwrap().frame_count(), 16);
    assert_eq!(c.undo().unwrap(), "Morph frames");
    assert_eq!(table(&c).unwrap().frame_count(), 2);
    assert_eq!(c.undo().unwrap(), "Wave formula");
    assert!(table(&c).is_none());
    assert_eq!(params(&c)[osc_param(0, TABLE)], 0.0);
    c.redo().unwrap();
    assert_eq!(table(&c).unwrap().frame_count(), 2);
    // A wrong edit changes nothing.
    let before = c.waves(owner).unwrap().into_owned();
    assert!(
        c.edit_wavetable(owner, 0, &WaveEdit::RemoveFrame(9))
            .is_err()
    );
    assert_eq!(*c.waves(owner).unwrap(), before);
    // A factory table.
    c.factory_wavetable(owner, 2, "pwm").unwrap();
    assert_eq!(table_name(&c, owner, 2), "PWM");
    assert!(c.factory_wavetable(owner, 2, "none").is_err());
}

#[test]
fn a_factory_table_keeps_the_project_and_the_preset_small() {
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    let owner = ModOwner::Track(track);
    let empty = c.project_file_text().len();
    c.factory_wavetable(owner, 0, "Vowels AEIOU").unwrap();
    let factory = c.waves(owner).unwrap().tables[0].clone().unwrap();
    let text = c.project_file_text();
    assert!(
        text.len() < empty + 1_000,
        "{} bytes more",
        text.len() - empty
    );
    // The project file gives the same table back.
    let file = sounder_model::ProjectFile::from_text(&text).unwrap();
    let back = file
        .tracks
        .iter()
        .find_map(|t| t.instrument.as_ref()?.waves.tables[0].clone())
        .unwrap();
    assert_eq!(*back, *factory);
    // The preset keeps the name only.
    let state = c
        .preset_state(sounder_plugin::Owner::Instrument(track))
        .unwrap();
    let state = String::from_utf8(state).unwrap();
    assert!(
        state.contains("\nwaves 2 (") && state.len() < 20_000,
        "{}",
        state.len()
    );
    assert_eq!(
        presets::decode_waves(&state).tables[0].as_deref(),
        Some(&*factory)
    );
    // An edit embeds the samples: the table is no longer the factory table.
    c.edit_wavetable(owner, 0, &WaveEdit::Normalize).unwrap();
    let edited = c.waves(owner).unwrap().tables[0].clone().unwrap();
    assert!(!edited.is_factory());
    assert!(c.project_file_text().len() > empty + 100_000);
}

fn table_name(c: &Controller, owner: ModOwner, osc: usize) -> String {
    c.waves(owner).unwrap().tables[osc]
        .as_ref()
        .unwrap()
        .name
        .clone()
}

#[test]
fn supernova_keeps_its_table_in_the_plugin_state() {
    use sounder_plugin::catalog::{self, Scanner};
    use sounder_supernova::{index, table::USER_TABLE};

    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.plugins
        .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
    let track = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Plugin(sounder_supernova::ID.into()))),
            None,
        )
        .unwrap();
    let owner = ModOwner::Track(track);
    assert_eq!(c.wave_oscillators(owner), Ok(1));
    assert!(c.factory_wavetable(owner, 1, "PWM").is_err());
    c.factory_wavetable(owner, 0, "PWM").unwrap();
    let plugin = Owner::Instrument(track);
    let state = c.plugin_ref(plugin).and_then(|p| p.state.clone()).unwrap();
    let saved = decode_waves(&String::from_utf8_lossy(&state));
    assert_eq!(table_name(&c, owner, 0), "PWM");
    assert_eq!(saved, *c.waves(owner).unwrap());
    // The oscillator plays the table.
    let params = &c
        .project
        .track(track)
        .unwrap()
        .instrument
        .as_ref()
        .unwrap()
        .params;
    assert_eq!(params[index::TABLE], USER_TABLE as f32);
    assert_eq!(params[index::TABLE_MIX], 1.0);
    c.undo().unwrap();
    assert!(c.waves(owner).unwrap().is_empty());
    // FM6 has no wavetables.
    let fm6 = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Plugin(sounder_fm6::ID.into()))),
            None,
        )
        .unwrap();
    assert!(c.waves(ModOwner::Track(fm6)).is_err());
}

/// The kit and the tables of the running plugin `plugin`, as its state text tells them.
fn running(c: &mut Controller, plugin: Owner) -> (ModPatch, WavePatch) {
    let state = c.plugins.live_state(plugin).expect("the plugin runs");
    let state = String::from_utf8_lossy(&state);
    (decode_kit(&state), decode_waves(&state))
}

/// Undo and redo skip the decode for a plugin with the same text. Each step that changes the
/// kit or the tables must still reach the running plugin.
#[test]
fn undo_and_redo_load_the_kit_and_the_tables_into_the_running_supernova() {
    use sounder_modkit::{Route, Source};
    use sounder_plugin::catalog::{self, Scanner};

    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.plugins
        .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
    let supernova = InstrumentChoice::Plugin(sounder_supernova::ID.into());
    let track = c.add_track(NewTrack::Midi(Some(supernova)), None).unwrap();
    let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
    let rack = c.add_track(NewTrack::Midi(Some(rack)), None).unwrap();
    let rack_owner = RackOwner::Instrument(rack);
    if c.project.rack(rack_owner).unwrap().chains.is_empty() {
        c.add_rack_chain(rack_owner).unwrap();
    }
    c.set_chain_plugin(rack, 0, sounder_supernova::ID).unwrap();
    let chain = c.project.rack(rack_owner).unwrap().chains[0]
        .instrument
        .as_ref();
    let chain = chain.and_then(|instrument| instrument.id).unwrap();
    let engine = c.start_bare_engine(48_000, 256);

    let places = [
        (ModOwner::Track(track), Owner::Instrument(track)),
        (ModOwner::Chain(rack, 0), Owner::Chain(chain)),
    ];
    let mut names = sounder_core::wavefactory::names().map(|(name, _)| name);
    let other = names.find(|name| *name != "PWM").unwrap();
    for (owner, plugin) in places {
        let presets = c.presets(plugin);
        let with_table = presets.iter().find(|preset| {
            let loaded = c.project_with_preset(plugin, &preset.path);
            let state = loaded.unwrap().0;
            let state = match plugin {
                Owner::Chain(id) => state.chain_instrument(id).unwrap().plugin.clone(),
                _ => {
                    (state.track(track).unwrap().instrument.as_ref()).and_then(|i| i.plugin.clone())
                }
            };
            let state = state.and_then(|p| p.state).unwrap_or_default();
            !decode_waves(&String::from_utf8_lossy(&state)).is_empty()
        });
        let preset = with_table.unwrap_or(&presets[0]).path.clone();
        // A state for each step: the start, a table, another table, a route, a parameter, a preset.
        let cutoff = sounder_supernova::index::CUTOFF as u16;
        let mut states = vec![running(&mut c, plugin)];
        let mut keep = |c: &mut Controller| states.push(running(c, plugin));
        c.factory_wavetable(owner, 0, "PWM").unwrap();
        keep(&mut c);
        c.factory_wavetable(owner, 0, other).unwrap();
        keep(&mut c);
        c.add_mod_route(owner, Route::new(Source::Lfo(2), cutoff, 0.5))
            .unwrap();
        keep(&mut c);
        c.load_preset(plugin, &preset).unwrap();
        keep(&mut c);
        assert!(
            states.windows(2).all(|pair| pair[0] != pair[1]),
            "a step without a change"
        );
        for _ in 0..2 {
            for state in states.iter().rev().skip(1) {
                c.undo().unwrap();
                assert_eq!(running(&mut c, plugin), *state);
            }
            for state in &states[1..] {
                c.redo().unwrap();
                assert_eq!(running(&mut c, plugin), *state);
            }
        }
    }
    drop(engine);
}

/// The saved state of a synth plugin after a change of its tables is the state that the project
/// had, with its own values and the new line: the text is the same as with a new write of all.
#[test]
fn a_drawn_wave_gives_the_state_with_the_values_of_the_project() {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let choice = InstrumentChoice::Plugin(sounder_supernova::ID.into());
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    drop(c.compile_graph(48_000));
    let (owner, plugin) = (ModOwner::Track(track), Owner::Instrument(track));
    for step in 1..=4 {
        // The project has a value that the plugin does not have, as with a modulated knob.
        let instrument = c.project.track_mut(track).unwrap().instrument.as_mut();
        instrument.unwrap().params[1] = 0.1 * step as f32;
        let before = c.base_plugin_state(plugin).unwrap();
        let samples = (0..FRAME_SIZE).map(|n| (n as f32 * 0.01 * step as f32).sin());
        let edit = WaveEdit::SetFrame {
            frame: 0,
            samples: samples.collect(),
        };
        c.edit_wavetable(owner, 0, &edit).unwrap();
        let saved = c.plugin_ref(plugin).unwrap().state.clone().unwrap();
        let waves = decode_waves(&String::from_utf8_lossy(&saved));
        assert!(!waves.is_empty());
        let expected = replace_waves(&String::from_utf8_lossy(&before), &waves);
        assert_eq!(String::from_utf8_lossy(&saved), expected);
    }
}
