//! The demo project: CC0 loops and one-shots, arranged at 120 BPM.
//!
//! Sounder loads the demo at the start when the command line has no files.
//! The audio files are in the `demo/audio` folder. `demo/SOURCES.md` gives
//! the origin and the license of each file.
//!
//! All loops are whole bars at 120 BPM. The clips play at their original
//! speed: warp is off in the demo.
//!
//! The demo has an arrangement (several clips on the timeline of each track,
//! with a break at bars 11 and 12) and three scenes in the Session view with
//! the same files in the clip slots. A MIDI track with the synth plays chords
//! in the "Groove" and "Full" scenes and on the timeline from bar 9. It is
//! armed: the computer keyboard plays it.
//!
//! The FX return track has a tempo-synced delay and a reverb. The drums have
//! a compressor and the bass has an EQ.
//!
//! Automation: the filter hats fade in over the first two bars, and the
//! cutoff of the chord synth opens and closes on the timeline (bars 9 to 17).
//! The chord clip in the "Full" scene has its own cutoff envelope.

use std::path::{Path, PathBuf};

use sounder_core::level::db_to_gain;
use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_dsp::effects::{compressor, echo, eq, reverb};
use sounder_dsp::synth;
use sounder_engine::{ChannelParam, ChannelTarget, DeviceKind, InstrumentKind, TrackId};
use sounder_model::{AutomationOwner, AutomationTarget, MidiClip, Note};

use crate::controller::Controller;

/// The tempo of all demo loops in BPM.
pub const TEMPO: f64 = 120.0;

/// The first bar of the transport loop.
const LOOP_START_BAR: u64 = 1;

/// The length of the transport loop in bars. It includes the tail of the last one-shot.
const LOOP_BARS: u64 = 19;

/// The name of the return track for the vocal and effect sends.
const RETURN_NAME: &str = "FX";

/// The master volume in dB. It gives headroom before the limiter.
const MASTER_VOLUME_DB: f32 = -6.0;

/// The scene names of the Session view, from the top row.
pub const SCENES: &[&str] = &["Intro", "Groove", "Full"];

/// The name of the MIDI track.
const CHORDS_NAME: &str = "Chords";

/// The timeline clip of the chord track: the start bar and the number of repeats of the clip.
const CHORDS_TIMELINE: (u64, u32) = (9, 2);

/// The scenes (indexes in [`SCENES`]) with the chord clip.
const CHORD_SCENES: &[usize] = &[1, 2];

/// The volume of the chord track in dB.
const CHORDS_VOLUME_DB: f32 = -9.0;

/// The send level of the chord track to the FX return track in dB.
const CHORDS_SEND_DB: f32 = -12.0;

/// The synth settings of the chord track: (parameter index, value).
const CHORDS_SYNTH: &[(usize, f32)] = &[
    (synth::CUTOFF, 1_400.0),
    (synth::RESONANCE, 0.2),
    (synth::FILTER_ENV, 2.0),
    (synth::FILTER_DECAY, 0.2),
    (synth::DECAY, 0.3),
    (synth::SUSTAIN, 0.35),
    (synth::RELEASE, 0.15),
];

/// The cutoff of the chord synth on the timeline: (bar, cutoff in Hz).
const CHORDS_SWEEP: &[(u64, f32)] = &[(9, 400.0), (13, 2_500.0), (17, 700.0)];

/// The scene of the chord clip with a clip envelope.
const CHORDS_ENVELOPE_SCENE: usize = 2;

/// The cutoff envelope of that chord clip: (beat from the clip start, cutoff in Hz).
/// The clip is 16 beats long, so the sweep repeats with each loop of the clip.
const CHORDS_CLIP_SWEEP: &[(u32, f32)] = &[(0, 600.0), (8, 3_200.0), (16, 600.0)];

/// The track that fades in at the start, and the bar where the fade ends.
const FADE_IN: (&str, u64) = ("Filter hats", 3);

/// The chords of the four bars (they follow the bass loop: A, A, F, G).
const CHORDS: [[u8; 3]; 4] = [[57, 60, 64], [57, 60, 64], [53, 57, 60], [55, 59, 62]];

/// The chord stabs of one bar: (start, length) in eighth notes.
const STABS: [(u32, u32); 4] = [(0, 1), (3, 1), (4, 2), (7, 1)];

/// Make the chord clip: four bars of stabs, looped.
pub fn chord_clip() -> MidiClip {
    let eighth = f64::from(TICKS_PER_QUARTER / 2);
    let bar = eighth * 8.0;
    let mut notes = Vec::new();
    for (index, chord) in CHORDS.iter().enumerate() {
        for &(start, length) in &STABS {
            for &pitch in chord {
                notes.push(Note {
                    start: index as f64 * bar + f64::from(start) * eighth,
                    // A bit shorter than the step: the stabs do not touch.
                    length: f64::from(length) * eighth * 0.8,
                    pitch,
                    velocity: if start == 0 { 100 } else { 80 },
                });
            }
        }
    }
    MidiClip::new(notes, bar * CHORDS.len() as f64, true)
}

/// A file in the folder that marks a demo folder.
const MARKER_FILE: &str = "audio/drums_main_120.wav";

/// One track of the demo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemoTrack {
    /// The file in `demo/audio`.
    pub file: &'static str,
    /// The track name.
    pub name: &'static str,
    /// The timeline clips: the start bar and the clip length in bars if the
    /// content repeats (`None` for a one-shot).
    pub clips: &'static [(u64, Option<u64>)],
    /// The track volume in dB.
    pub volume_db: f32,
    /// The pan position: -1 is left, 0 is center, 1 is right.
    pub pan: f32,
    /// The level of the send to the FX return track in dB, or `None` for no send.
    pub send_db: Option<f32>,
    /// The scenes (indexes in [`SCENES`]) that have this file in a clip slot.
    /// A loop repeats in the slot, a one-shot plays one time.
    pub scenes: &'static [usize],
    /// The effects of the track.
    pub effects: &'static [DemoEffect],
}

impl DemoTrack {
    /// Tell if the file is a loop: the clips repeat it.
    pub fn is_loop(&self) -> bool {
        self.clips.first().is_some_and(|(_, bars)| bars.is_some())
    }
}

/// An effect device of the demo: its kind and the parameter values that are
/// not the defaults (parameter index, value).
pub type DemoEffect = (DeviceKind, &'static [(usize, f32)]);

/// The effects of the FX return track: a dotted-eighth delay into a full-wet reverb.
const RETURN_EFFECTS: &[DemoEffect] = &[
    (
        DeviceKind::Delay,
        &[(echo::SYNC, 3.0), (echo::FEEDBACK, 0.3), (echo::MIX, 0.3)],
    ),
    (
        DeviceKind::Reverb,
        &[
            (reverb::SIZE, 0.8),
            (reverb::DAMPING, 0.45),
            (reverb::PRE_DELAY, 0.02),
            (reverb::MIX, 1.0),
        ],
    ),
];

/// The compressor of the drums.
const DRUM_EFFECTS: &[DemoEffect] = &[(
    DeviceKind::Compressor,
    &[
        (compressor::THRESHOLD, -20.0),
        (compressor::RATIO, 3.0),
        (compressor::ATTACK, 0.005),
        (compressor::RELEASE, 0.12),
        (compressor::MAKEUP, 3.0),
    ],
)];

/// The EQ of the bass: a little more low end, less high end.
const BASS_EFFECTS: &[DemoEffect] = &[(
    DeviceKind::Eq,
    &[
        (eq::LOW_FREQ, 80.0),
        (eq::LOW_GAIN, 2.0),
        (eq::HIGH_FREQ, 4_000.0),
        (eq::HIGH_GAIN, -6.0),
    ],
)];

/// The demo tracks, in the order of the mixer strips.
pub const TRACKS: &[DemoTrack] = &[
    DemoTrack {
        file: "drums_main_120.wav",
        name: "Drums",
        clips: &[(3, Some(8)), (13, Some(4))],
        volume_db: 0.0,
        pan: 0.0,
        send_db: None,
        scenes: &[1, 2],
        effects: DRUM_EFFECTS,
    },
    DemoTrack {
        file: "beat_funky_120.wav",
        name: "Funky beat",
        clips: &[(9, Some(2)), (13, Some(4))],
        volume_db: -6.0,
        pan: 0.0,
        send_db: None,
        scenes: &[2],
        effects: &[],
    },
    DemoTrack {
        file: "hats_filtered_120.wav",
        name: "Filter hats",
        clips: &[(1, Some(10)), (11, Some(6))],
        volume_db: -4.0,
        pan: -0.3,
        send_db: None,
        scenes: &[0, 1, 2],
        effects: &[],
    },
    DemoTrack {
        file: "perc_crossed_120.wav",
        name: "Percussion",
        clips: &[(7, Some(4)), (13, Some(4))],
        volume_db: -2.0,
        pan: 0.35,
        send_db: None,
        scenes: &[2],
        effects: &[],
    },
    DemoTrack {
        file: "bass_sounder_120.wav",
        name: "Bass",
        clips: &[(5, Some(6)), (13, Some(4))],
        volume_db: -5.0,
        pan: 0.0,
        send_db: None,
        scenes: &[1, 2],
        effects: BASS_EFFECTS,
    },
    DemoTrack {
        file: "vocal_count_in.wav",
        name: "Count-in",
        clips: &[(1, None), (11, None)],
        volume_db: 2.0,
        pan: 0.0,
        send_db: Some(-6.0),
        scenes: &[0],
        effects: &[],
    },
    DemoTrack {
        file: "vocal_word_up.wav",
        name: "Word up",
        clips: &[(9, None)],
        volume_db: 6.0,
        pan: 0.0,
        send_db: Some(-6.0),
        scenes: &[1],
        effects: &[],
    },
    DemoTrack {
        file: "vocal_check_this_out.wav",
        name: "Check this out",
        clips: &[(13, None)],
        volume_db: 2.0,
        pan: 0.0,
        send_db: Some(-6.0),
        scenes: &[2],
        effects: &[],
    },
    DemoTrack {
        file: "fx_alien_shot.wav",
        name: "Alien shot",
        clips: &[(17, None)],
        volume_db: 1.0,
        pan: 0.0,
        send_db: Some(-3.0),
        scenes: &[],
        effects: &[],
    },
];

/// Find the demo folder.
///
/// Sounder looks in `demo` next to the program, two folders up from the
/// program (`target/release` in the source tree), and in the source tree of
/// this build. Gives `None` if no folder has the demo files.
pub fn find_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let mut candidates = Vec::new();
    if let Some(dir) = &exe_dir {
        candidates.push(dir.join("demo"));
        if let Some(root) = dir.parent().and_then(Path::parent) {
            candidates.push(root.join("demo"));
        }
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("demo"));
    candidates
        .into_iter()
        .find(|dir| dir.join(MARKER_FILE).is_file())
}

/// Load the demo project from `dir` into an empty project.
///
/// The transport settings and the mixer settings apply at once. The clips
/// come when their imports are complete.
///
/// # Errors
///
/// Gives a message if the audio output does not run.
pub fn load(controller: &mut Controller, dir: &Path) -> Result<(), String> {
    controller.set_tempo(TEMPO);
    controller.set_signature(TimeSignature::default());
    controller.set_metronome(false);
    controller.set_loop_bars(LOOP_START_BAR, LOOP_BARS)?;
    controller.set_channel(
        ChannelTarget::Master,
        ChannelParam::Volume(db_to_gain(MASTER_VOLUME_DB)),
    )?;
    let fx = controller.add_return(RETURN_NAME);
    add_effects(controller, ChannelTarget::Return(fx), RETURN_EFFECTS)?;
    for scene in SCENES {
        controller.add_scene(scene);
    }

    let mut fade_in = None;
    for track in TRACKS {
        let path = dir.join("audio").join(track.file);
        let id = controller.load_placed(path, track.name, track.clips)?;
        if track.name == FADE_IN.0 {
            fade_in = Some((id, db_to_gain(track.volume_db)));
        }
        let target = ChannelTarget::Track(id);
        controller.set_channel(target, ChannelParam::Volume(db_to_gain(track.volume_db)))?;
        controller.set_channel(target, ChannelParam::Pan(track.pan))?;
        if let Some(db) = track.send_db {
            controller.set_send(id, fx, db_to_gain(db), false)?;
        }
        add_effects(controller, target, track.effects)?;
        for &scene in track.scenes {
            let looped = track.is_loop();
            controller.preload_slot(dir.join("audio").join(track.file), id, scene, looped)?;
        }
    }

    let chords = controller.add_midi_track(InstrumentKind::Synth);
    controller.rename_track(chords, CHORDS_NAME)?;
    for &(index, value) in CHORDS_SYNTH {
        controller.set_instrument_param(chords, index, value)?;
    }
    let target = ChannelTarget::Track(chords);
    controller.set_channel(target, ChannelParam::Volume(db_to_gain(CHORDS_VOLUME_DB)))?;
    controller.set_send(chords, fx, db_to_gain(CHORDS_SEND_DB), false)?;
    for &scene in CHORD_SCENES {
        controller.set_midi_slot(chords, scene, CHORDS_NAME, chord_clip())?;
    }
    let (bar, repeats) = CHORDS_TIMELINE;
    controller.put_on_timeline(chords, CHORD_SCENES[0], bar, repeats)?;
    // Automation after all manual settings: a manual change would turn a lane off.
    add_automation(controller, chords, fade_in)?;
    // The demo setup is not an edit of the user: undo starts after it.
    controller.clear_history();
    Ok(())
}

/// Add the automation of the demo: the fade-in of a track (track and its
/// volume), the cutoff sweep of the chord track and the clip envelope.
fn add_automation(
    controller: &mut Controller,
    chords: TrackId,
    fade_in: Option<(TrackId, f32)>,
) -> Result<(), String> {
    let signature = controller.settings().time_signature;
    let bar = |bar: u64| sounder_core::time::bar_to_ticks(bar, signature);
    if let Some((track, volume)) = fade_in {
        let owner = AutomationOwner::Track(track);
        controller.add_automation_point(owner, AutomationTarget::Volume, 0.0, 0.0)?;
        controller.add_automation_point(owner, AutomationTarget::Volume, bar(FADE_IN.1), volume)?;
    }
    let cutoff = AutomationTarget::Instrument(synth::CUTOFF);
    for &(at, hz) in CHORDS_SWEEP {
        controller.add_automation_point(AutomationOwner::Track(chords), cutoff, bar(at), hz)?;
    }
    let owner = AutomationOwner::Slot(chords, CHORDS_ENVELOPE_SCENE);
    let beat = f64::from(TICKS_PER_QUARTER);
    for &(at, hz) in CHORDS_CLIP_SWEEP {
        controller.add_automation_point(owner, cutoff, f64::from(at) * beat, hz)?;
    }
    Ok(())
}

/// Add the effects `effects` to the chain of a channel.
fn add_effects(
    controller: &mut Controller,
    target: ChannelTarget,
    effects: &[DemoEffect],
) -> Result<(), String> {
    for (kind, values) in effects {
        let id = controller.add_device(target, *kind)?;
        for &(index, value) in *values {
            controller.set_device_param(id, index, value)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use sounder_io::import::{ImportOptions, import_audio_file};

    use super::*;

    fn source_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("demo")
    }

    #[test]
    fn effect_values_are_in_range() {
        let all = TRACKS.iter().flat_map(|t| t.effects).chain(RETURN_EFFECTS);
        for (kind, values) in all {
            let params = sounder_engine::device_params(*kind);
            for &(index, value) in *values {
                let info = &params[index];
                assert_eq!(info.clamp(value), value, "{kind:?} {}", info.name);
            }
        }
    }

    #[test]
    fn source_tree_has_demo_folder() {
        assert!(source_dir().join(MARKER_FILE).is_file());
        assert!(source_dir().join("SOURCES.md").is_file());
    }

    #[test]
    fn all_demo_files_exist() {
        for track in TRACKS {
            let path = source_dir().join("audio").join(track.file);
            assert!(path.is_file(), "missing {}", path.display());
        }
    }

    #[test]
    fn loops_are_whole_bars_at_demo_tempo() {
        let options = ImportOptions {
            sample_rate: 44_100,
            cache_dir: std::env::temp_dir().join("sounder-test-demo"),
            stream_threshold: u64::MAX,
        };
        // One bar of 4/4 at 120 BPM is 2 seconds.
        let frames_per_bar = (44_100.0 * 60.0 / TEMPO * 4.0) as u64;
        for track in TRACKS.iter().filter(|t| t.is_loop()) {
            let path = source_dir().join("audio").join(track.file);
            let audio = import_audio_file(&path, &options).unwrap();
            assert_eq!(audio.frames % frames_per_bar, 0, "{}", track.file);
        }
    }

    #[test]
    fn slots_use_existing_scenes_and_each_scene_has_clips() {
        for track in TRACKS {
            assert!(
                track.scenes.iter().all(|&s| s < SCENES.len()),
                "{}",
                track.name
            );
        }
        for scene in 0..SCENES.len() {
            assert!(
                TRACKS.iter().any(|t| t.scenes.contains(&scene)),
                "scene {scene}"
            );
        }
    }

    #[test]
    fn arrangement_fits_in_transport_loop() {
        let loop_end = LOOP_START_BAR + LOOP_BARS;
        for track in TRACKS {
            for &(start, bars) in track.clips {
                assert!(start >= LOOP_START_BAR, "{}", track.name);
                let end = start + bars.unwrap_or(1);
                assert!(end <= loop_end, "{} ends after the loop", track.name);
            }
            assert!((-1.0..=1.0).contains(&track.pan), "{}", track.name);
            // One file is a loop or a one-shot in all its clips.
            let loops = track
                .clips
                .iter()
                .filter(|(_, bars)| bars.is_some())
                .count();
            assert!(loops == 0 || loops == track.clips.len(), "{}", track.name);
        }
        let (bar, repeats) = CHORDS_TIMELINE;
        assert!(bar + 4 * u64::from(repeats) <= loop_end);
    }

    #[test]
    fn chord_clip_is_four_bars_of_three_note_chords() {
        let clip = chord_clip();
        assert_eq!(clip.length(), 3_840.0 * 4.0);
        assert!(clip.looped);
        assert_eq!(clip.notes().len(), CHORDS.len() * STABS.len() * 3);
        assert!(
            clip.notes()
                .iter()
                .all(|n| n.start + n.length <= clip.length())
        );
    }

    #[test]
    fn chord_scenes_exist() {
        assert!(CHORD_SCENES.iter().all(|&s| s < SCENES.len()));
    }

    #[test]
    fn automation_points_are_in_range() {
        let info = &synth::PARAMS[synth::CUTOFF];
        let sweep = CHORDS_SWEEP.iter().map(|(_, hz)| *hz);
        for hz in sweep.chain(CHORDS_CLIP_SWEEP.iter().map(|(_, hz)| *hz)) {
            assert_eq!(info.clamp(hz), hz);
        }
        assert!(CHORD_SCENES.contains(&CHORDS_ENVELOPE_SCENE));
        assert!(TRACKS.iter().any(|t| t.name == FADE_IN.0));
        // The clip envelope ends at the clip end: the chord clip is 16 beats long.
        let beats = chord_clip().length() / f64::from(TICKS_PER_QUARTER);
        assert_eq!(f64::from(CHORDS_CLIP_SWEEP.last().unwrap().0), beats);
    }
}
