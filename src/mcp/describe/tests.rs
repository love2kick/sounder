use std::sync::Arc;

use sounder_io::export::{FileType, WavFormat};

use super::super::{analysis, checks};
use super::*;
use crate::controller::{PREVIEW_TEMPO, offline_controller, register_builtin_synths};
use crate::presets::{self, Descriptions};
use crate::project_io::{ExportContent, ExportRange, ExportRequest};

#[test]
fn every_factory_preset_has_a_description_and_tags() {
    let root = presets::factory_root().unwrap();
    let descriptions = presets::descriptions();
    let mut missing = Vec::new();
    for file in factory_files(&root) {
        let key = presets::description_key(&file).unwrap();
        let tags = presets::all_tags(&file, presets::read(&file).unwrap().tags);
        match descriptions.get(&key) {
            Some(d) if !d.description.is_empty() && !tags.is_empty() => {}
            _ => missing.push(key),
        }
    }
    assert!(
        missing.is_empty(),
        "{} presets have no description (write the file again, see the module doc): {:?}",
        missing.len(),
        &missing[..missing.len().min(10)]
    );
}

#[test]
fn a_patch_effect_preset_names_its_knobs() {
    let d = of_patch("patchfx", &sounder_patch::factory::dub_delay());
    assert_eq!(
        d.description,
        "Sounder Patch effect \"Dub delay\": 14 modules, knobs Time, Feedback, Tone, Wet."
    );
    assert_eq!(d.tags, ["delay", "dub", "echo", "patchfx"]);
}

#[test]
fn an_effect_preset_names_its_changed_values() {
    let params = sounder_dsp::effects::reverb::PARAMS;
    let mut values: Vec<f32> = params.iter().map(|p| p.default).collect();
    values[0] = 0.25;
    let d = of_params("Reverb", &params, &values);
    assert!(
        d.description.starts_with("Reverb: Size"),
        "{}",
        d.description
    );
    assert_eq!(d.tags, ["reverb"]);
}

/// The loudness range in LUFS of a preset that holds its sound. The
/// synths leave headroom: the default sounds give -25 to -28 LUFS.
const LOUDNESS: (f64, f64) = (-32.0, -8.0);

/// The level of the note end against the peak in dB under which a
/// sound is short (a pluck, a hit, a piano): its peak counts.
const SHORT_SUSTAIN: f64 = -12.0;

/// The lowest peak in dBFS of a short preset (a pluck, a hit): the
/// gated loudness of a short sound says little.
const SHORT_PEAK: f64 = -30.0;

/// The highest peak in dBFS: more is clipped.
const MAX_PEAK: f64 = -1.0;

/// The most distance in cents of the pitch class from the played note.
const MAX_CENTS: f64 = 30.0;

/// The factory presets of earlier phases that keep their sound although
/// the check finds a problem (see the notes of phase 108).
const KEPT: [&str; 6] = [
    // The peak of the kick of a phase 107 patch.
    "builtin.patch/Step drums",
    // The lead waits for the pressure of an MPE controller.
    "builtin.synth2/MPE lead",
    // The filter envelope bends the pitch of the short attack.
    "builtin.synth2/Pluck",
    // The cross modulation gives the growl a low partial.
    "org.sounder.supernova/Feedback Growl",
    // The detector of the preview gives a wrong pitch for this combined wave at C2. The tests of the
    // synth measure the partials: they are right (`crates/sounder-mdrc/tests/presets/`).
    "org.sounder.chip/Hollow Barrel",
    // The layers of the combi are tuned against each other.
    "org.sounder.workstation/Combi Mallets",
];

/// Give the distance in cents of the pitch class of a preview from the
/// played note: an octave is a choice of the sound.
fn pitch_class_cents(sound: &Descriptors) -> Option<f64> {
    sound
        .pitch_cents
        .map(|c| c - 1_200.0 * (c / 1_200.0).round())
}

/// Give the problem of a preview of a preset of `category`, or `None`:
/// a clipped peak, a loudness out of range (a peak for a short sound), a
/// pitch that is not the played note (not for drums, effects and bells,
/// whose partials are free).
fn judge(category: &str, sound: &Descriptors) -> Option<String> {
    let short = sound.sustain_db <= SHORT_SUSTAIN;
    let cents = pitch_class_cents(sound).filter(|c| c.abs() > MAX_CENTS);
    if sound.peak_dbfs > MAX_PEAK {
        Some(format!("peak {:.1} dBFS", sound.peak_dbfs))
    } else if short && sound.peak_dbfs < SHORT_PEAK {
        Some(format!("short and quiet: peak {:.1} dBFS", sound.peak_dbfs))
    } else if !short && !(LOUDNESS.0..=LOUDNESS.1).contains(&sound.loudness_lufs) {
        Some(format!("loudness {:.1} LUFS", sound.loudness_lufs))
    } else if !["drums", "fx", "bell"].contains(&category)
        && let Some(cents) = cents
    {
        Some(format!("pitch {cents:+.0} cents"))
    } else {
        None
    }
}

#[test]
fn the_preset_check_finds_clips_quiet_sounds_and_wrong_pitches() {
    let sound = Descriptors {
        loudness_lufs: -18.0,
        peak_dbfs: -6.0,
        centroid_hz: 1_000.0,
        flatness: 0.01,
        attack_ms: 5.0,
        sustain_db: -1.0,
        tail_ms: 100.0,
        pitch: Some("C4".into()),
        pitch_cents: Some(1_205.0),
        pitch_movement_cents: None,
        width_percent: 0.0,
        words: String::new(),
    };
    assert_eq!(judge("lead", &sound), None);
    let clipped = Descriptors {
        peak_dbfs: -0.5,
        ..sound.clone()
    };
    assert!(judge("lead", &clipped).unwrap().starts_with("peak"));
    let quiet = Descriptors {
        loudness_lufs: -40.0,
        ..sound.clone()
    };
    assert!(judge("pad", &quiet).unwrap().starts_with("loudness"));
    // A short sound is judged by its peak.
    let pluck = Descriptors {
        sustain_db: -40.0,
        ..quiet.clone()
    };
    assert_eq!(judge("pluck", &pluck), None);
    let off = Descriptors {
        pitch_cents: Some(-350.0),
        ..sound.clone()
    };
    assert!(judge("keys", &off).unwrap().starts_with("pitch"));
    assert_eq!(judge("bell", &off), None);
}

/// The note length of the preset check in beats: one bar of a held note
/// in a preview of 2 bars.
const CHECK_BEATS: f64 = 4.0;

/// The synth folders of the preset check.
const CHECKED: [&str; 8] = [
    "builtin.synth2",
    "builtin.patch",
    "org.sounder.supernova",
    "org.sounder.mono",
    sounder_mdrc::ID,
    "org.sounder.fm6",
    "org.sounder.workstation",
    "org.sounder.sketch",
];

/// Check the previews of the factory synth presets: not silent, a peak
/// of -1 dBFS at most, a loudness of -24 to -10 LUFS and, for a pitched
/// preset, the played pitch class within 30 cents. Writes a table (TSV)
/// to the file in `SOUNDER_PRESET_CHECK` and fails on a problem.
#[test]
#[ignore = "renders all synth presets; run it in release after a change of the factory presets"]
fn check_factory_synth_presets() {
    let Some(out_file) = std::env::var_os("SOUNDER_PRESET_CHECK") else {
        return;
    };
    register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::Scanner::InProcess,
        None,
        false,
    ));
    let root = presets::factory_root().unwrap();
    let out = sounder_test_dir::TestDir::new("check");
    let options = c.import_options(48_000);
    let mut table = String::from("key\tcategory\tlufs\tpeak\tsustain\tcents\tproblem\n");
    let mut problems = Vec::new();
    let files = factory_files(&root).into_iter().filter(|file| {
        let key = presets::description_key(file).unwrap_or_default();
        CHECKED
            .iter()
            .any(|folder| key.starts_with(&format!("{folder}/")))
    });
    for (i, file) in files.enumerate() {
        let key = presets::description_key(&file).unwrap();
        let preset = presets::read(&file).unwrap();
        let tags = presets::all_tags(&file, preset.tags.clone());
        let category = presets::category(&tags).unwrap_or("-");
        let note = checks::preview::preview_note(&preset.name, &tags, false);
        let (notes, length) = checks::preview::preview_notes(note, false, CHECK_BEATS);
        let sound =
            c.preset_project(&file, notes, length)
                .ok()
                .and_then(|(project, settings, _)| {
                    let request = ExportRequest {
                        path: out.join(format!("{i}.wav")),
                        file_type: FileType::Wav,
                        format: WavFormat::Float32,
                        dither: false,
                        range: ExportRange::Bars(1, 2),
                        tail_seconds: 1.0,
                        content: ExportContent::Mix,
                        mp3: Default::default(),
                        target: None,
                    };
                    let summary =
                        c.export_task_of(project, settings, request, Arc::default())().ok()?;
                    let buffer = analysis::read_file(summary.files.first()?, &options).ok()?;
                    checks::describe_sound::describe(
                        &buffer,
                        note,
                        CHECK_BEATS * 60.0 / PREVIEW_TEMPO,
                    )
                });
        let (line, problem) = match &sound {
            None => (
                format!("{key}\t{category}\t-\t-\t-\t-"),
                Some("silent".to_owned()),
            ),
            Some(s) => {
                // An octave is a choice of the sound: the pitch class counts.
                let cents = pitch_class_cents(s);
                let problem = judge(category, s);
                (
                    format!(
                        "{key}\t{category}\t{:.1}\t{:.1}\t{:.1}\t{}",
                        s.loudness_lufs,
                        s.peak_dbfs,
                        s.sustain_db,
                        cents.map_or("-".to_owned(), |c| format!("{c:+.0}"))
                    ),
                    problem,
                )
            }
        };
        table.push_str(&format!("{line}\t{}\n", problem.as_deref().unwrap_or("")));
        if let Some(problem) = problem.filter(|_| !KEPT.contains(&key.as_str())) {
            problems.push(format!("{key}: {problem}"));
        }
    }
    std::fs::write(&out_file, table).unwrap();
    assert!(
        problems.is_empty(),
        "{} problems: {problems:#?}",
        problems.len()
    );
}

/// Give the saved descriptions that stay in the file: the ones of the track presets and of the
/// preset files with these `keys`. A text can be written by hand, so none gets lost.
fn kept_descriptions(saved: &Descriptions, keys: &[String]) -> Descriptions {
    saved
        .iter()
        .filter(|(key, described)| {
            let has_file = keys.contains(key) || key.starts_with(presets::TRACKS_FOLDER);
            has_file && !described.description.is_empty()
        })
        .map(|(key, described)| (key.clone(), described.clone()))
        .collect()
}

#[test]
fn a_new_description_file_keeps_the_texts_and_only_adds() {
    let text = |description: &str| Described {
        description: description.into(),
        tags: vec!["by hand".into()],
    };
    let track = format!("{}/Mix", presets::TRACKS_FOLDER);
    let saved = Descriptions::from([
        ("builtin.gate/Tight".into(), text("Written by hand.")),
        ("builtin.gate/Empty".into(), text("")),
        ("builtin.gate/Gone".into(), text("Its file is not there.")),
        (track.clone(), text("A track.")),
    ]);
    let keys = ["Tight", "Empty", "New"].map(|name| format!("builtin.gate/{name}"));
    let kept = kept_descriptions(&saved, &keys);
    // The other two files get a description from their sound or their values.
    assert_eq!(kept.keys().collect::<Vec<_>>(), [&keys[0], &track]);
    assert_eq!(kept[&keys[0]].description, "Written by hand.");
}

/// Add the missing descriptions to `presets/descriptions.json`, from previews of the factory
/// presets. To describe a preset again, remove its entry first.
#[test]
#[ignore = "writes the description file; run it after new factory presets"]
fn write_preset_descriptions() {
    if std::env::var_os("SOUNDER_WRITE_DESCRIPTIONS").is_none() {
        return;
    }
    register_builtin_synths();
    let mut c = offline_controller();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::Scanner::InProcess,
        None,
        false,
    ));
    let root = presets::factory_root().unwrap();
    let out = sounder_test_dir::TestDir::new("describe");
    let options = c.import_options(48_000);
    let files = factory_files(&root);
    let keys: Vec<_> = (files.iter())
        .filter_map(|file| presets::description_key(file))
        .collect();
    let mut all = kept_descriptions(presets::descriptions(), &keys);
    for (i, (file, key)) in files.into_iter().zip(keys).enumerate() {
        if all.contains_key(&key) {
            continue;
        }
        let preset = presets::read(&file).unwrap();
        let device = device_name(&preset.plugin_id);
        let note = checks::preview::preview_note(&preset.name, &preset.tags, false);
        let (notes, length) = checks::preview::preview_notes(note, false, 1.0);
        let sound =
            c.preset_project(&file, notes, length)
                .ok()
                .and_then(|(project, settings, facts)| {
                    if facts.silent.is_some() {
                        return None;
                    }
                    let note = checks::preview::preview_note(&facts.name, &facts.tags, facts.drums);
                    let request = ExportRequest {
                        path: out.join(format!("{i}.wav")),
                        file_type: FileType::Wav,
                        format: WavFormat::Float32,
                        dither: false,
                        range: ExportRange::Bars(1, 2),
                        tail_seconds: 1.0,
                        content: ExportContent::Mix,
                        mp3: Default::default(),
                        target: None,
                    };
                    let summary =
                        c.export_task_of(project, settings, request, Arc::default())().ok()?;
                    let buffer = analysis::read_file(summary.files.first()?, &options).ok()?;
                    checks::describe_sound::describe(&buffer, note, 60.0 / PREVIEW_TEMPO)
                });
        let patch = preset
            .state
            .as_deref()
            .and_then(|state| presets::decode_patch(&String::from_utf8_lossy(state)));
        let described = match (sound, &preset.rack, patch) {
            (Some(sound), _, _) => of_sound(&device, &preset.name, &sound),
            (None, Some(rack), _) => of_rack(&device, rack),
            (None, None, Some(patch)) => {
                let label = presets::builtin_label(&preset.plugin_id).unwrap_or_default();
                of_patch(label, &patch)
            }
            (None, None, None) => {
                let label = presets::builtin_label(&preset.plugin_id).unwrap_or_default();
                let params = sounder_model::InstrumentKind::parse(label)
                    .map(sounder_engine::instrument_params)
                    .or_else(|| {
                        sounder_model::DeviceKind::parse(label).map(sounder_engine::device_params)
                    });
                match (params, &preset.state) {
                    (Some(params), Some(state)) => of_params(
                        &device,
                        params,
                        &presets::decode_values(params, state).unwrap(),
                    ),
                    _ => Described {
                        description: format!("{device} preset {}.", preset.name),
                        tags: vec![device.to_lowercase()],
                    },
                }
            }
        };
        all.insert(key, described);
    }
    let text = serde_json::to_string_pretty(&all).unwrap() + "\n";
    std::fs::write(root.join(presets::DESCRIPTIONS_FILE), text).unwrap();
}
