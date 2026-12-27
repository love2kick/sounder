//! Each factory preset of an effect must do something, and must not be silent, with usual sounds.

use std::convert::Infallible;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_engine::{EngineSettings, RenderSettings, device_params, render};
use sounder_model::{
    ChannelTarget, ClipModel, ClipParams, ClipSource, DeviceKind, InstrumentKind, InstrumentModel,
    MidiArrangementClip, MidiClip, Note, PluginPreset, Project, RackOwner, TimelineContent,
};

use super::gate_tests::{RATE, Sound, level, sound};
use super::{all, presets, values};

/// The length of the test song in seconds: two bars at 120 BPM.
const SECONDS: usize = 4;

/// Tell if a preset is silent with the usual sounds on purpose.
fn is_silent_on_purpose(kind: DeviceKind, name: &str) -> bool {
    match kind {
        // It has no carrier until the user chooses a track.
        DeviceKind::Vocoder => name == "Init",
        // A mono sound has no difference of the sides.
        DeviceKind::Utility => name == "Side only",
        _ => false,
    }
}

/// Tell if a preset does not change the sound on purpose.
fn is_neutral_on_purpose(kind: DeviceKind, name: &str) -> bool {
    match kind {
        DeviceKind::Spectrum | DeviceKind::Tuner | DeviceKind::Loudness => true,
        // Flat points to start with.
        DeviceKind::Eq => ["3 points", "5 points"].contains(&name),
        _ => false,
    }
}

/// Put the preset of a device of `kind` on `target`.
fn put(project: &mut Project, target: ChannelTarget, kind: DeviceKind, preset: &PluginPreset) {
    let state = preset.state.as_deref().unwrap();
    let params = presets::decode_values(device_params(kind), state).unwrap();
    let id = project.add_device(target, kind, params).unwrap();
    let device = project.device_mut(id).unwrap();
    if kind.is_rack() {
        device.rack = Some(Box::default());
        let rack = preset.rack.clone().unwrap();
        assert!(project.replace_rack(RackOwner::Device(id), rack));
    } else {
        let patch = presets::decode_patch(&String::from_utf8_lossy(state));
        device.patch = patch.map(Box::new);
    }
}

/// Render the test song.
fn play(project: &Project) -> Sound {
    let settings = RenderSettings {
        sample_rate: RATE,
        start: 0.0,
        end: SECONDS as f64 * 1_920.0,
        tail_seconds: 0.0,
        limiter: false,
        workers: 0,
    };
    let mut out = Vec::new();
    let sink = |block: &[f32]| {
        out.extend(block.chunks(2).map(|frame| (frame[0], frame[1])));
        Ok::<(), Infallible>(())
    };
    render(project, &EngineSettings::default(), &settings, sink, |_| {}).unwrap();
    out
}

/// Give a project with an audio track that plays `sound` with its peak at `peak` dB.
fn audio_project(sound: &Sound, peak: f32) -> (Project, ChannelTarget) {
    let top = sound
        .iter()
        .fold(0.0_f32, |top, x| top.max(x.0.abs()).max(x.1.abs()));
    let gain = db_to_gain(peak) / top;
    let frames = SECONDS * RATE as usize;
    let side = |side: fn(&(f32, f32)) -> f32| -> Vec<f32> {
        let sound = sound.iter().cycle().take(frames);
        sound.map(|frame| side(frame) * gain).collect()
    };
    let audio = AudioBuffer::new(RATE, vec![side(|frame| frame.0), side(|frame| frame.1)]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(audio)),
        sample_rate: RATE,
        params: ClipParams::full(frames as u64, 0.0, RATE as f32),
    };
    let mut project = Project::new();
    let track = project.add_audio_track("Sound", None, clip);
    (project, ChannelTarget::Track(track))
}

/// A chord of three saws with a short release in each beat.
fn chord() -> Sound {
    let frame = |n: usize| {
        let time = n as f32 / RATE as f32;
        let saws = [220.0, 277.2, 329.6].map(|hz| (hz * time).fract() * 2.0 - 1.0);
        let x = saws.iter().sum::<f32>() * (-3.0 * (time % 0.5)).exp();
        (x, x)
    };
    (0..SECONDS * RATE as usize).map(frame).collect()
}

/// Give a project whose synth plays a chord and three single notes in each bar.
fn midi_project() -> (Project, ChannelTarget) {
    let kind = InstrumentKind::Synth;
    let instrument = InstrumentModel {
        kind,
        params: values(sounder_engine::instrument_params(kind), &[]),
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    };
    let mut project = Project::new();
    let track = project.add_midi_track("Synth", Some(instrument));
    let mut notes = Vec::new();
    for bar in 0..2 {
        for (beat, pitch, velocity, length) in [
            (0, 60, 100, 700.0),
            (0, 63, 90, 700.0),
            (0, 67, 80, 700.0),
            (1, 61, 40, 1_500.0),
            (2, 66, 70, 700.0),
            (3, 70, 120, 700.0),
        ] {
            notes.push(Note {
                start: f64::from(bar * 4 + beat) * 960.0,
                length,
                pitch,
                velocity,
                ..Default::default()
            });
        }
    }
    let length = 7_680.0;
    let clip = MidiArrangementClip {
        clip: Arc::new(MidiClip::new(notes, length, false)),
        start: 0.0,
        length,
        offset: 0.0,
    };
    project.add_clip(track, "Clip", None, TimelineContent::Midi(clip));
    (project, ChannelTarget::Track(track))
}

/// A song, the place for a device in it, and its sound without a device.
struct Song {
    name: &'static str,
    project: Project,
    target: ChannelTarget,
    dry: Sound,
}

impl Song {
    fn new(name: &'static str, (project, target): (Project, ChannelTarget)) -> Self {
        let dry = play(&project);
        Self {
            name,
            project,
            target,
            dry,
        }
    }
}

/// What a preset does to a song.
struct Effect {
    /// The change of the mean level in dB.
    louder: f32,
    /// The mean level of the difference to the dry sound in dB, over the dry sound.
    difference: f32,
    /// The largest change of the level in a tenth of a second in dB.
    movement: f32,
}

impl Effect {
    fn of(song: &Song, kind: DeviceKind, preset: &PluginPreset) -> Self {
        let mut project = song.project.clone();
        put(&mut project, song.target, kind, preset);
        let wet = play(&project);
        let difference: Sound = (wet.iter().zip(&song.dry))
            .map(|(wet, dry)| (wet.0 - dry.0, wet.1 - dry.1))
            .collect();
        let parts = |sound: &Sound| -> Vec<f32> { sound.chunks(4_800).map(level).collect() };
        let pairs = parts(&wet).into_iter().zip(parts(&song.dry));
        let changes = pairs.filter(|(_, dry)| *dry > -70.0);
        Self {
            louder: level(&wet) - level(&song.dry),
            difference: level(&difference) - level(&song.dry),
            movement: changes.fold(0.0, |most, (wet, dry)| most.max((wet - dry).abs())),
        }
    }

    /// Tell if a person can hear the preset. The bands of a multiband compressor turn the phase
    /// of each sound, so their difference tells nothing.
    fn is_heard(&self, kind: DeviceKind) -> bool {
        self.movement > 0.5 || kind != DeviceKind::Multiband && self.difference > -40.0
    }
}

/// Give the presets of `kinds` that are silent with two or more of the songs, or that change no
/// song. One silent song is normal: a telephone has no bass.
fn wrong_presets(kinds: impl Iterator<Item = DeviceKind>, songs: &[Song]) -> Vec<String> {
    let presets = all();
    let mut wrong = Vec::new();
    for kind in kinds {
        let id = presets::builtin_id(kind.label());
        for preset in presets.iter().filter(|preset| preset.plugin_id == id) {
            let name = &preset.name;
            let effects: Vec<Effect> =
                (songs.iter().map(|song| Effect::of(song, kind, preset))).collect();
            let text = |(song, effect): (&Song, &Effect)| {
                format!(
                    "{} {:.1} dB (difference {:.0} dB, movement {:.1} dB)",
                    song.name, effect.louder, effect.difference, effect.movement
                )
            };
            let all: Vec<String> = songs.iter().zip(&effects).map(text).collect();
            let line = format!("{kind:?} \"{name}\": {}", all.join(", "));
            println!("{line}");
            let silent = effects.iter().filter(|effect| effect.louder < -30.0);
            let is_silent = silent.count() >= 2.min(songs.len());
            if is_silent != is_silent_on_purpose(kind, name) {
                wrong.push(format!("silent: {is_silent}. {line}"));
            }
            let is_heard = effects.iter().any(|effect| effect.is_heard(kind));
            if !is_heard && name != "Init" && !is_neutral_on_purpose(kind, name) {
                wrong.push(format!("does nothing. {line}"));
            }
        }
    }
    wrong
}

/// Each preset of an audio effect and of the audio rack is audible and changes the sound. Run it
/// with `--nocapture` for the numbers.
#[test]
fn each_effect_preset_is_audible_and_changes_the_sound() {
    let songs = [
        ("drums", sound("beat_funky_120.wav"), -6.0),
        ("voice", sound("vocal_count_in.wav"), -9.0),
        ("bass", sound("bass_sounder_120.wav"), -9.0),
        ("chord", chord(), -12.0),
        ("quiet chord", chord(), -24.0),
    ]
    .map(|(name, sound, peak)| Song::new(name, audio_project(&sound, peak)));
    let kinds = DeviceKind::ALL.into_iter().chain([DeviceKind::AudioRack]);
    let wrong = wrong_presets(kinds.filter(|kind| !kind.is_modulator()), &songs);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Each preset of a MIDI effect plays notes, and other ones than the input.
#[test]
fn each_midi_effect_preset_plays_and_changes_the_notes() {
    let songs = [Song::new("notes", midi_project())];
    let kinds = DeviceKind::MIDI_EFFECTS.into_iter();
    let wrong = wrong_presets(kinds.chain([DeviceKind::MidiRack]), &songs);
    assert!(wrong.is_empty(), "{wrong:#?}");
}
