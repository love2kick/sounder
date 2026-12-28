use std::path::{Path, PathBuf};

use super::*;
use sounder_dsp::drums::{LEVEL, TUNE};
use sounder_io::export::{FileType, WavFormat};

use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
use crate::project_io::{ExportContent, ExportRange, ExportRequest};

fn preset(device: &str, file: &str) -> BrowserItem {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("presets");
    BrowserItem::Preset {
        device: device.into(),
        path: root.join(device).join(format!("{file}.sounderpreset")),
    }
}

fn synth2(file: &str) -> BrowserItem {
    preset("builtin.synth2", file)
}

fn request(item: BrowserItem, place: Place) -> TryRequest {
    TryRequest {
        sound: TrySound::Item(item),
        name: "Test sound".into(),
        place,
        view: TryView::Window,
        chord: false,
    }
}

fn builtin(kind: InstrumentKind) -> InstrumentChoice {
    InstrumentChoice::Builtin(kind)
}

/// A saved project with a Synth v2 track, one undone edit and its redo step.
fn song() -> (Controller, TrackId) {
    let mut c = offline_controller();
    c.new_project();
    let synth = NewTrack::Midi(Some(builtin(InstrumentKind::Synth2)));
    let track = c.add_track(synth, None).unwrap();
    c.rename_track(track, "Bass").unwrap();
    c.rename_track(track, "Lead").unwrap();
    c.undo().unwrap();
    c.set_project_file(None);
    assert!(!c.is_dirty());
    (c, track)
}

/// The things that a dropped try must leave equal.
fn state(c: &mut Controller) -> (String, usize, Vec<String>, Option<TrackId>, bool) {
    let redo = c.redo_label().map(str::to_owned).into_iter();
    let labels = c.undo_label().map(str::to_owned).into_iter().chain(redo);
    let labels = labels.collect();
    let dirty = c.is_dirty();
    let text = c.project_file_text();
    (text, c.history_depth(), labels, c.keys_track(), dirty)
}

/// The pitches that still sound after the commands to the engine.
fn held(c: &Controller) -> Vec<String> {
    let mut held: Vec<String> = Vec::new();
    for text in c.sent.iter().filter(|t| t.starts_with("TrackNote(")) {
        let (note, velocity) = text.rsplit_once(", ").unwrap();
        held.retain(|n| n != note);
        if velocity != "0)" {
            held.push(note.to_owned());
        }
    }
    held
}

fn notes(c: &Controller) -> usize {
    let sent = c.sent.iter();
    sent.filter(|t| t.starts_with("TrackNote(")).count()
}

#[test]
fn a_try_that_ends_with_esc_leaves_the_project_and_the_undo_history_equal() {
    let (mut c, track) = song();
    let before = state(&mut c);
    let instrument = Owner::Instrument(track);
    for place in [
        Place::After(track),
        Place::Replace(instrument),
        Place::NewTrack,
    ] {
        c.try_sound(request(synth2("Air pad"), place)).unwrap();
        assert_ne!(c.project().revision(), c.saved_project().revision());
        let tried = c.trying().unwrap();
        assert_eq!(tried.adds(), !matches!(place, Place::Replace(_)));
        assert_eq!(c.keys_track(), Some(tried.track()));
        assert!(!held(&c).is_empty(), "the phrase plays");
        assert!(c.drop_try());
        assert_eq!(state(&mut c), before, "{place:?}");
        assert_eq!(c.preset_name(instrument), None);
        assert!(held(&c).is_empty(), "a note stays: {:?}", held(&c));
    }
    assert!(!c.drop_try());
    // The redo step still works.
    c.redo().unwrap();
    assert_eq!(c.project().track(track).unwrap().name, "Lead");
}

#[test]
fn a_try_with_three_sounds_then_enter_is_one_undo_step() {
    let (mut c, track) = song();
    let (text, depth, ..) = state(&mut c);
    let place = Place::After(track);
    let sampler = BrowserItem::Instrument(builtin(InstrumentKind::Sampler));
    for item in [synth2("Air pad"), sampler, synth2("Acid line")] {
        c.try_sound(request(item, place)).unwrap();
        assert_eq!(c.project().tracks().len(), 2, "one track for all sounds");
        assert_eq!(c.history_depth(), depth);
    }
    let kept = c.keep_try().unwrap();
    assert!(kept.adds && c.trying().is_none());
    assert_eq!(
        c.preset_name(Owner::Instrument(kept.track)),
        Some("Acid line")
    );
    assert_eq!(c.history_depth(), depth + 1);
    assert!(c.is_dirty());
    // The result is the one of a direct choice.
    let tried = c.project_file_text();
    c.undo().unwrap();
    assert_eq!(c.project_file_text(), text);
    c.use_item(&synth2("Acid line"), place).unwrap();
    assert_eq!(c.project_file_text(), tried);
}

/// B-1: a row of previews keeps the sound from before the first one.
#[test]
fn five_previews_then_esc_or_enter_leave_no_step_or_one() {
    let (mut c, track) = song();
    let before = state(&mut c);
    let place = Place::Replace(Owner::Instrument(track));
    let names = [
        "Air pad",
        "Acid line",
        "Analog bass",
        "Arp saw",
        "Bell keys",
    ];
    let preview = |c: &mut Controller| {
        for name in names {
            c.try_sound(request(synth2(name), place)).unwrap();
        }
    };
    preview(&mut c);
    c.drop_try();
    assert_eq!(state(&mut c), before);
    preview(&mut c);
    c.keep_try().unwrap();
    assert_eq!(c.history_depth(), before.1 + 1);
    assert_eq!(c.preset_name(Owner::Instrument(track)), Some("Bell keys"));
    c.undo().unwrap();
    assert_eq!(c.project_file_text(), before.0);
}

#[test]
fn a_save_and_an_autosave_never_hold_a_try() {
    let dir = sounder_test_dir::TestDir::new("try");
    let (mut c, track) = song();
    let before = c.project_file_text();
    let try_it = |c: &mut Controller| {
        c.try_sound(request(synth2("Air pad"), Place::After(track)))
            .unwrap();
        assert_eq!(c.project().tracks().len(), 2);
    };
    try_it(&mut c);
    assert!(!c.is_dirty(), "a try is no unsaved change");
    assert_eq!(c.project_file_text(), before);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    assert!(c.trying().is_none());
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("Air pad"), "the file has the try");
    // The stop of the program during a try, with an unsaved edit before it.
    c.rename_track(track, "Edited").unwrap();
    try_it(&mut c);
    c.autosave_now();
    let autosave = crate::project_io::autosave_path(Some(&path));
    let saved = std::fs::read_to_string(&autosave).unwrap();
    assert!(saved.contains("Edited") && !saved.contains("Air pad"));
    c.shutdown();
}

#[test]
fn undo_and_redo_end_the_try() {
    let (mut c, track) = song();
    let before = state(&mut c);
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    c.undo().unwrap();
    assert_eq!(state(&mut c), before, "the undo takes back only the try");
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    c.redo().unwrap();
    assert_eq!(c.project().tracks().len(), 1);
    assert_eq!(c.project().track(track).unwrap().name, "Lead");
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    c.step_history(-1);
    assert_eq!(state(&mut c), before);
}

/// Another edit must not lose the sound, and must not hide it in its own step.
#[test]
fn an_edit_during_a_try_keeps_the_sound_as_its_own_step() {
    let (mut c, track) = song();
    let depth = c.history_depth();
    let place = Place::Replace(Owner::Instrument(track));
    c.try_sound(request(synth2("Air pad"), place)).unwrap();
    c.rename_track(track, "Pad").unwrap();
    assert!(c.trying().is_none());
    assert_eq!(c.history_depth(), depth + 2);
    // The window counts the use one time.
    assert_eq!(c.take_kept_item(), Some(synth2("Air pad")));
    assert_eq!(c.take_kept_item(), None);
    c.undo().unwrap();
    assert_eq!(c.preset_name(Owner::Instrument(track)), Some("Air pad"));
    c.undo().unwrap();
    // An edit of several parts is one step after the step of the try.
    c.try_sound(request(synth2("Air pad"), place)).unwrap();
    let eq = crate::controller::DeviceChoice::Builtin(sounder_model::DeviceKind::Eq);
    c.use_item(&BrowserItem::Effect(eq), Place::Track(track))
        .unwrap();
    assert_eq!(c.history_depth(), depth + 2);
}

#[test]
fn a_recording_and_a_try_do_not_run_together() {
    let (mut c, track) = song();
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    c.set_overdub(true);
    assert!(c.trying().is_none(), "the recording ends the try");
    let error = c.try_sound(request(synth2("Air pad"), Place::After(track)));
    assert_eq!(error.unwrap_err(), "Stop the recording to try sounds.");
    assert_eq!(c.project().tracks().len(), 1);
}

#[test]
fn a_render_and_an_export_start_without_the_try() {
    let (mut c, track) = song();
    c.insert_timeline_midi_clip(track, 0.0, 3_840.0).unwrap();
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    // The offline controller can refuse the render: the try ends before it.
    let _ = c.freeze_all_midi();
    assert!(c.trying().is_none());
    assert_eq!(c.project().tracks().len(), 1);
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    let dir = sounder_test_dir::TestDir::new("try-x");
    c.start_export(ExportRequest {
        path: dir.join("mix.wav"),
        file_type: FileType::Wav,
        format: WavFormat::Int24,
        dither: false,
        range: ExportRange::Bars(1, 2),
        tail_seconds: 0.0,
        content: ExportContent::default(),
        mp3: Default::default(),
        target: None,
    })
    .unwrap();
    assert!(c.trying().is_none());
    assert_eq!(c.project().tracks().len(), 1);
    c.cancel_export();
    while c.export_progress().is_some() {
        std::thread::sleep(Duration::from_millis(5));
        c.tick();
    }
}

#[test]
fn another_project_forgets_the_try() {
    let (mut c, track) = song();
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    c.new_project();
    assert!(c.trying().is_none());
    assert!(held(&c).is_empty());
    assert!(!c.drop_try(), "the old project does not come back");
}

#[test]
fn a_sound_that_does_not_load_changes_nothing() {
    let (mut c, track) = song();
    let before = state(&mut c);
    let place = Place::After(track);
    let missing = || BrowserItem::Instrument(InstrumentChoice::Plugin("org.none".into()));
    c.try_sound(request(missing(), place)).unwrap_err();
    c.try_sound(request(synth2("No such file"), place))
        .unwrap_err();
    c.try_sound(request(preset("builtin.reverb", "Hall"), place))
        .unwrap_err();
    let wave = BrowserItem::Sample(PathBuf::from("/no.wav"));
    c.try_sound(request(wave, place)).unwrap_err();
    assert!(c.trying().is_none());
    assert_eq!(state(&mut c), before);
    // The sound before the one that fails stays.
    c.try_sound(request(synth2("Air pad"), place)).unwrap();
    c.try_sound(request(missing(), place)).unwrap_err();
    let tried = c.trying().unwrap().track();
    assert_eq!(c.preset_name(Owner::Instrument(tried)), Some("Air pad"));
    c.drop_try();
    assert_eq!(state(&mut c), before);
}

/// A try at another place, or of the other view, starts from the song.
#[test]
fn a_try_at_another_place_ends_the_first_one() {
    let (mut c, track) = song();
    let before = state(&mut c);
    c.try_sound(request(synth2("Air pad"), Place::After(track)))
        .unwrap();
    let place = Place::Replace(Owner::Instrument(track));
    let mut other = request(synth2("Acid line"), place);
    other.view = TryView::Browser;
    c.try_sound(other).unwrap();
    assert_eq!(c.project().tracks().len(), 1);
    c.drop_try();
    assert_eq!(state(&mut c), before);
}

#[test]
fn a_try_keeps_the_learn_connections_until_the_choice() {
    let (mut c, track) = song();
    let target = LearnTarget::Instrument(track, 0);
    c.learn
        .map
        .push((sounder_model::MidiSource::Control(0, 20), target));
    let place = Place::Replace(Owner::Instrument(track));
    let sampler = || BrowserItem::Instrument(builtin(InstrumentKind::Sampler));
    c.try_sound(request(sampler(), place)).unwrap();
    c.drop_try();
    assert_eq!(
        c.learned(),
        [(sounder_model::MidiSource::Control(0, 20), target)]
    );
    c.try_sound(request(sampler(), place)).unwrap();
    assert!(c.try_is_silent());
    c.keep_try().unwrap();
    assert!(c.learned().is_empty());
}

#[test]
fn a_plugin_try_gives_the_old_plugin_back() {
    let (mut c, _) = song();
    crate::controller::register_builtin_synths();
    let scanner = sounder_plugin::Scanner::InProcess;
    c.set_plugin_catalog(sounder_plugin::catalog::scan(&[], &scanner, None, false));
    let mono = InstrumentChoice::Plugin(sounder_mono::ID.into());
    let track = c.add_track(NewTrack::Midi(Some(mono)), None).unwrap();
    c.set_instrument_param(track, 0, 0.25).unwrap();
    c.store_plugin_states();
    let before = state(&mut c);
    let place = Place::Replace(Owner::Instrument(track));
    let fm6 = InstrumentChoice::Plugin(sounder_fm6::ID.into());
    c.try_sound(request(BrowserItem::Instrument(fm6), place))
        .unwrap();
    c.drop_try();
    assert_eq!(state(&mut c), before);
    // The state of the plugin that runs is the old one, too.
    c.store_plugin_states();
    assert_eq!(c.project_file_text(), before.0);
}

#[test]
fn the_phrase_of_a_kit_waits_for_its_samples() {
    let (mut c, track) = song();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let kits = std::fs::read_dir(root.join("demo/kits")).unwrap();
    let kit = kits
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "sounderkit"))
        .unwrap();
    c.try_sound(request(BrowserItem::Kit(kit), Place::After(track)))
        .unwrap();
    let loads = |c: &Controller| c.tries.phrase.as_ref().is_some_and(|p| p.start.is_none());
    assert!(!loads(&c) || notes(&c) == 0, "a note before the samples");
    let start = Instant::now();
    while c.tries.phrase.is_some() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the phrase hangs"
        );
        c.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(notes(&c), 6, "three hits");
    assert!(held(&c).is_empty());
    assert!(!c.try_is_silent());
    c.drop_try();
    assert_eq!(c.project().tracks().len(), 1);
}

#[test]
fn a_phrase_is_one_note_a_chord_or_three_pads() {
    assert_eq!(
        phrase_notes(None, false, 0.5),
        [(0.0, 60, 100), (0.5, 60, 0)]
    );
    let chord = phrase_notes(None, true, 0.5);
    assert_eq!(chord.iter().filter(|n| n.0 == 1.0 && n.2 == 0).count(), 3);
    let pads: Vec<_> = phrase_notes(Some(&[36, 37, 38]), true, 1.0);
    let starts = pads.iter().filter(|n| n.2 > 0).map(|n| n.1);
    assert_eq!(starts.collect::<Vec<_>>(), [36, 38, 36]);
    assert_eq!(pads[1], (0.5, 36, 0), "the end comes before the next start");
}

// --- Samples (phase 192) ---

/// A folder with short tones that goes away at the end of the test.
struct Tones(sounder_test_dir::TestDir);

impl Tones {
    /// Write `count` tones of 0.1 s, `hit_0` to `hit_<count - 1>`: each one is 1 dB
    /// louder than the one before.
    fn new(name: &str, count: usize) -> Self {
        let tones = Self(sounder_test_dir::TestDir::new(name));
        for n in 0..count {
            let level = 0.02 * 10.0_f32.powf(n as f32 / 20.0);
            let wave = (0..4_800).map(|i| (i as f32 * 0.05).sin() * level);
            let buffer = AudioBuffer::new(48_000, vec![wave.collect()]);
            crate::audio_edit::write_wav(&tones.path(n), &buffer).unwrap();
        }
        tones
    }

    fn path(&self, n: usize) -> PathBuf {
        self.0.join(format!("hit_{n}.wav"))
    }

    /// Give the request of the browser for tone `n`.
    fn request(&self, n: usize, place: Place) -> TryRequest {
        sample_request(self.path(n), place)
    }
}

fn sample_request(path: PathBuf, place: Place) -> TryRequest {
    TryRequest {
        name: path.file_stem().unwrap().to_string_lossy().into_owned(),
        sound: TrySound::Item(BrowserItem::Sample(path)),
        place,
        view: TryView::Browser,
        chord: false,
    }
}

fn wait(c: &mut Controller) {
    assert!(c.wait_for_imports(Duration::from_secs(20)));
}

/// Give a song with a drum machine: pad 1 has tone 0 with its own level and tune. It
/// has undo steps, a redo step and no unsaved change.
fn drum_song(tones: &Tones) -> (Controller, TrackId) {
    let (mut c, _) = song();
    let drums = NewTrack::Midi(Some(builtin(InstrumentKind::Drums)));
    let track = c.add_track(drums, None).unwrap();
    c.load_sample(track, 0, tones.path(0)).unwrap();
    wait(&mut c);
    for (param, value) in [(LEVEL, -7.0), (TUNE, 3.0)] {
        c.set_instrument_param(track, pad_param(0, param), value)
            .unwrap();
    }
    c.rename_track(track, "Drums").unwrap();
    c.rename_track(track, "Redo").unwrap();
    c.undo().unwrap();
    c.set_project_file(None);
    (c, track)
}

fn try_it(c: &mut Controller, request: TryRequest) {
    c.try_sound(request).unwrap();
    wait(c);
}

/// Acceptance test 1 of phase 192, with 30 tries and the acts between them.
#[test]
fn tries_of_a_sample_leave_nothing_or_one_step() {
    let tones = Tones::new("try-pad", 6);
    let (mut c, track) = drum_song(&tones);
    let before = state(&mut c);
    let place = Place::Pad(track, 0);
    for round in 0..6 {
        for n in 1..6 {
            try_it(&mut c, tones.request(n, place));
            assert_eq!(c.sample_file(track, 0), Some(tones.path(n).as_path()));
            assert_eq!(c.history_depth(), before.1);
            assert!(!c.is_dirty(), "a try is no unsaved change");
            assert_eq!(c.project_file_text(), before.0, "a save has no try");
        }
        // The transport and the selected track do not end the try.
        match round {
            0 => c.play(),
            1 => c.stop(),
            2 => c.set_keys_track(TrackId(1)).unwrap(),
            _ => {}
        }
    }
    c.set_keys_track(track).unwrap();
    c.set_keys_track(before.3.unwrap()).unwrap();
    assert!(c.drop_try());
    assert_eq!(state(&mut c), before);
    for n in 1..6 {
        try_it(&mut c, tones.request(n, place));
    }
    let kept = c.keep_try().unwrap();
    assert_eq!(kept.done, format!("hit_5 is on pad 1 of {track} Drums"));
    assert_eq!(c.history_depth(), before.1 + 1);
    let label = format!("Sample hit_5 on pad 1 of {track} Drums");
    assert_eq!(c.undo_label(), Some(label.as_str()));
    assert_eq!(c.sample_file(track, 0), Some(tones.path(5).as_path()));
    let params = &c.project().track(track).unwrap().instrument.as_ref();
    let params = &params.unwrap().params;
    assert_eq!(params[pad_param(0, LEVEL)], -7.0);
    assert_eq!(params[pad_param(0, TUNE)], 3.0);
    c.undo().unwrap();
    assert_eq!(c.project_file_text(), before.0);
}

/// Acceptance test 2: the old sample plays until the new one is ready, and the
/// newest request wins.
#[test]
fn the_old_sample_stays_until_the_newest_one_is_in_memory() {
    let tones = Tones::new("try-load", 4);
    let (mut c, track) = drum_song(&tones);
    let place = Place::Pad(track, 0);
    let old = tones.path(0);
    for n in 1..4 {
        c.try_sound(tones.request(n, place)).unwrap();
        assert!(c.try_loads() && c.trying().is_none());
        assert_eq!(c.sample_file(track, 0), Some(old.as_path()));
    }
    while let Some(done) = {
        let pending = c.importer.pending() > 0;
        std::thread::sleep(Duration::from_millis(5));
        pending.then(|| c.importer.poll())
    } {
        if let Some(done) = done {
            c.handle_import(done);
        }
        let file = c.sample_file(track, 0).unwrap();
        assert!(file == old || file == tones.path(3), "{}", file.display());
    }
    assert_eq!(c.sample_file(track, 0), Some(tones.path(3).as_path()));
    // Esc, a kept edit or an agent before the end of a load: the sample does not come.
    c.try_sound(tones.request(1, place)).unwrap();
    c.stop_try();
    assert!(!c.try_loads());
    wait(&mut c);
    assert!(c.trying().is_none());
    assert_eq!(c.sample_file(track, 0), Some(old.as_path()));
}

/// Acceptance test 5, and the other files without a sound.
#[test]
fn a_file_without_a_sound_tells_the_reason_and_the_last_try_stays() {
    let tones = Tones::new("try-reason", 2);
    let (mut c, track) = drum_song(&tones);
    let place = Place::Pad(track, 0);
    let long = tones.0.join("long.wav");
    let wave = vec![0.1; 48_000];
    crate::audio_edit::write_wav(&long, &AudioBuffer::new(48_000, vec![wave])).unwrap();
    c.set_stream_threshold(0.5);
    c.try_sound(sample_request(long.clone(), place)).unwrap();
    wait(&mut c);
    let problem = c.take_try_problem().unwrap();
    assert_eq!(problem, "long is too long to try: it streams from disk.");
    assert!(c.trying().is_none() && c.take_try_problem().is_none());
    try_it(&mut c, tones.request(1, place));
    for (path, text) in [(long, "too long"), (tones.0.join("no.wav"), "Cannot load")] {
        try_it(&mut c, sample_request(path, place));
        assert!(c.take_try_problem().unwrap().contains(text));
        assert_eq!(c.sample_file(track, 0), Some(tones.path(1).as_path()));
    }
    let midi = sample_request(tones.0.join("beat.mid"), place);
    assert!(c.try_sound(midi).unwrap_err().contains("MIDI file"));
    // Other places take no sample as a try.
    for place in [Place::Track(track), Place::Pad(track, PADS)] {
        c.try_sound(tones.request(1, place)).unwrap_err();
    }
    assert!(c.trying().is_some());
    c.set_overdub(true);
    let error = c.try_sound(tones.request(1, place)).unwrap_err();
    assert_eq!(error, "Stop the recording to try sounds.");
}

/// LS-8: one hit while the transport stops, nothing by itself while it plays.
#[test]
fn a_tried_sample_plays_one_hit_only_without_the_pattern() {
    let tones = Tones::new("try-hit", 3);
    let (mut c, track) = drum_song(&tones);
    let place = Place::Pad(track, 0);
    let play = |c: &mut Controller| {
        while c.tries.phrase.is_some() {
            c.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    c.sent.clear();
    try_it(&mut c, tones.request(1, place));
    play(&mut c);
    assert_eq!(notes(&c), 2, "one start and one end: {:?}", c.sent);
    assert!(held(&c).is_empty());
    assert!(c.sent.iter().any(|s| s.ends_with(", 36, 100)")));
    assert_eq!(c.heard_item().unwrap().0, 1);
    c.settings.playing = true;
    c.sent.clear();
    try_it(&mut c, tones.request(2, place));
    assert_eq!(notes(&c), 0);
    assert_eq!(c.heard_item().unwrap().0, 2, "the pattern plays it");
    // Space asks for a hit.
    try_it(&mut c, tones.request(2, place));
    assert!(notes(&c) > 0);
    let transport = ["Play", "Stop", "Locate", "Seek"];
    let moves = |s: &&String| transport.iter().any(|t| s.starts_with(t));
    assert_eq!(c.sent.iter().find(moves), None);
}

/// The facts of the try line, and the ways back to a voice and to an empty pad.
#[test]
fn a_try_tells_what_it_replaces_and_the_difference_of_the_loudness() {
    let tones = Tones::new("try-facts", 5);
    let (mut c, track) = drum_song(&tones);
    for (n, db) in [(3, 3.0), (4, 4.0), (0, 0.0)] {
        try_it(&mut c, tones.request(n, Place::Pad(track, 0)));
        let sample = c.trying().unwrap().sample().unwrap();
        assert_eq!(sample.place, format!("pad 1 of {track} Drums"));
        assert_eq!(sample.before, "hit_0");
        let louder = sample.louder_db.unwrap();
        assert!((louder - db).abs() < 0.1, "{louder}");
    }
    c.drop_try();
    // Pad 2 has a synthesized voice, and pad 3 has nothing.
    let voice = pad_param(2, VOICE);
    c.set_instrument_param(track, voice, Voice::Sample.value())
        .unwrap();
    let before = c.project_file_text();
    for (pad, text) in [(1, "the voice "), (2, "the empty pad")] {
        try_it(&mut c, tones.request(1, Place::Pad(track, pad)));
        let sample = c.trying().unwrap().sample().unwrap();
        assert!(sample.before.starts_with(text), "{}", sample.before);
        assert_eq!(sample.louder_db, None);
        assert!(!c.try_is_silent());
        let instrument = c.project().track(track).unwrap().instrument.as_ref();
        assert!(plays_sample(instrument.unwrap(), pad));
        c.drop_try();
        assert_eq!(c.project_file_text(), before);
    }
}

/// A double-click or a drop on the pad of the try is one step from the song before it.
#[test]
fn a_load_at_the_place_of_the_try_is_one_step() {
    let tones = Tones::new("try-choose", 4);
    let (mut c, track) = drum_song(&tones);
    let before = state(&mut c);
    let place = Place::Pad(track, 0);
    try_it(&mut c, tones.request(1, place));
    // The first click of the double-click starts a try, too.
    c.try_sound(tones.request(2, place)).unwrap();
    let item = BrowserItem::Sample(tones.path(2));
    c.end_try_before(&item, place);
    c.use_item(&item, place).unwrap();
    wait(&mut c);
    assert!(c.trying().is_none() && !c.try_loads());
    assert_eq!(c.sample_file(track, 0), Some(tones.path(2).as_path()));
    assert_eq!(c.history_depth(), before.1 + 1);
    c.undo().unwrap();
    assert_eq!(c.project_file_text(), before.0);
    // An edit during the try keeps the sample as its own step.
    let depth = c.history_depth();
    try_it(&mut c, tones.request(3, place));
    c.set_instrument_param(track, pad_param(0, LEVEL), -3.0)
        .unwrap();
    assert!(c.trying().is_none());
    assert_eq!(c.history_depth(), depth + 2);
    assert_eq!(c.sample_file(track, 0), Some(tones.path(3).as_path()));
}

/// A walk over many samples keeps the old one and the last one in memory.
#[test]
fn a_walk_frees_the_samples_that_the_person_left() {
    let tones = Tones::new("try-memory", 40);
    let (mut c, track) = drum_song(&tones);
    let place = Place::Pad(track, 0);
    let mut buffers = Vec::new();
    for n in 1..40 {
        try_it(&mut c, tones.request(n, place));
        buffers.push(Arc::downgrade(&c.sample_of(track, 0).unwrap().buffer));
        let live = buffers.iter().filter(|b| b.strong_count() > 0).count();
        assert_eq!(live, 1, "after sample {n}");
    }
    c.drop_try();
    assert!(buffers.iter().all(|b| b.strong_count() == 0));
}

#[test]
fn the_sampler_tries_a_sample_and_a_saved_file_never_has_it() {
    let tones = Tones::new("try-sampler", 3);
    let (mut c, track) = song();
    c.set_instrument(track, Some(builtin(InstrumentKind::Sampler)))
        .unwrap();
    c.load_sample(track, 0, tones.path(0)).unwrap();
    wait(&mut c);
    let place = Place::Replace(Owner::Instrument(track));
    assert_eq!(c.sample_place(place), Some((track, 0)));
    let before = c.project_file_text();
    try_it(&mut c, tones.request(1, place));
    let sample = c.trying().unwrap().sample().unwrap();
    assert_eq!(sample.place, format!("the Sampler of {track} Bass"));
    // The stop of the program during a try.
    let path = c.save_project(Some(tones.0.join("song"))).unwrap();
    c.rename_track(track, "Edited").unwrap();
    try_it(&mut c, tones.request(2, place));
    c.autosave_now();
    let autosave = crate::project_io::autosave_path(Some(&path));
    for file in [&path, &autosave] {
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.contains("hit_0") && !text.contains("hit_1"));
        assert!(!text.contains("hit_2"));
    }
    assert!(before.contains("hit_0"));
    c.shutdown();
    let _ = std::fs::remove_file(autosave);
}

/// The output got another rate during the try: the old sample loads again.
#[test]
fn the_old_sample_comes_back_at_the_rate_of_the_output() {
    let tones = Tones::new("try-rate", 2);
    let (mut c, track) = drum_song(&tones);
    let instrument = c.project.track_mut(track).unwrap().instrument.as_mut();
    let old = SamplerSample {
        buffer: Arc::new(AudioBuffer::new(44_100, vec![vec![0.1; 4_410]])),
        ..instrument.as_ref().unwrap().sample(0).unwrap().clone()
    };
    instrument.unwrap().set_sample(0, Some(old));
    try_it(&mut c, tones.request(1, Place::Pad(track, 0)));
    c.drop_try();
    wait(&mut c);
    let sample = c.sample_of(track, 0).unwrap();
    assert_eq!(sample.file, Some(tones.path(0)));
    assert_eq!(sample.buffer.sample_rate(), 48_000);
}
