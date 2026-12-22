//! The factory track presets, and the test that keeps the files in
//! `presets/tracks/` equal to them.
//!
//! Each track is made of factory presets of the built-in devices. Run the
//! tests with `SOUNDER_WRITE_PRESETS=1` to write the files again after a change.

use std::path::{Path, PathBuf};

use sounder_dsp::loudness::LoudnessMeter;
use sounder_engine::{ChannelParam, ChannelTarget, DeviceKind, InstrumentKind, TrackId};
use sounder_model::{Note, TRACK_PRESET_EXTENSION};
use sounder_plugin::Owner;

use crate::controller::{
    ClipRef, Controller, DeviceChoice, InstrumentChoice, NewTrack, offline_controller,
};
use crate::presets;

/// A factory track: the parts and the settings of its mixer channel.
struct Track {
    name: &'static str,
    /// The instrument with its preset, or `None` for a group track.
    instrument: Option<(InstrumentKind, &'static str)>,
    /// The effects with their presets.
    effects: &'static [(DeviceKind, &'static str)],
    /// The track color: an index in the palette.
    color: u8,
    /// The volume in dB.
    volume: f32,
    /// The notes of the level check (one bar).
    notes: &'static [u8],
}

/// The factory tracks.
const TRACKS: &[Track] = &[
    Track {
        name: "Hardcore kick",
        instrument: Some((InstrumentKind::Synth2, "Kick")),
        effects: &[
            (DeviceKind::Overdrive, "Crunch"),
            (DeviceKind::Clipper, "Hardcore kick"),
        ],
        color: 0,
        volume: -2.0,
        notes: &[36, 36, 36, 36],
    },
    Track {
        name: "Breakbeat bus",
        instrument: None,
        effects: &[
            (DeviceKind::Glue, "Drum bus"),
            (DeviceKind::Clipper, "Drum bus"),
            (DeviceKind::TimeShaper, "Break fill"),
        ],
        color: 1,
        volume: -2.0,
        notes: &[36, 38, 36, 38],
    },
    Track {
        name: "Lo-fi drums",
        instrument: Some((InstrumentKind::Drums, "Lo-fi")),
        effects: &[(DeviceKind::Redux, "Lo-fi"), (DeviceKind::Glue, "Drum bus")],
        color: 2,
        volume: -1.0,
        notes: &[36, 38, 36, 38],
    },
    Track {
        name: "Acid bass",
        instrument: Some((InstrumentKind::Synth2, "Acid line")),
        effects: &[
            (DeviceKind::Saturator, "Hot"),
            (DeviceKind::Delay, "Dotted eighth"),
        ],
        color: 3,
        volume: 0.0,
        notes: &[36, 48, 39, 36],
    },
    Track {
        name: "Hyper lead",
        instrument: Some((InstrumentKind::Synth2, "Hyper saw lead")),
        effects: &[
            (DeviceKind::Delay, "Ping-pong quarter"),
            (DeviceKind::Reverb, "Plate"),
        ],
        color: 4,
        volume: -2.0,
        notes: &[60, 67, 63, 70],
    },
    Track {
        name: "Wide pad",
        instrument: Some((InstrumentKind::Synth2, "Warm pad")),
        effects: &[
            (DeviceKind::Chorus, "Ensemble"),
            (DeviceKind::Reverb, "Large hall"),
        ],
        color: 5,
        volume: 5.0,
        notes: &[48, 55, 60, 63],
    },
];

/// The factory presets of the source tree.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("presets")
}

fn preset(label: &str, name: &str) -> PathBuf {
    root()
        .join(presets::builtin_id(label))
        .join(format!("{name}.{}", sounder_model::PRESET_EXTENSION))
}

/// Make a factory track in a new project.
fn make(track: &Track) -> (Controller, TrackId) {
    let mut c = offline_controller();
    let id = match track.instrument {
        Some((kind, name)) => {
            let choice = InstrumentChoice::Builtin(kind);
            let id = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
            c.load_preset(Owner::Instrument(id), &preset(kind.label(), name))
                .unwrap();
            id
        }
        None => {
            let member = c.add_track(NewTrack::Audio, None).unwrap();
            c.group_tracks(&[member]).unwrap()
        }
    };
    for (kind, name) in track.effects {
        let device = c
            .insert_device(
                ChannelTarget::Track(id),
                None,
                &DeviceChoice::Builtin(*kind),
            )
            .unwrap();
        c.load_preset(Owner::Device(device), &preset(kind.label(), name))
            .unwrap();
    }
    c.set_track_color(id, Some(track.color)).unwrap();
    let volume = 10.0_f32.powf(track.volume / 20.0);
    c.set_channel(ChannelTarget::Track(id), ChannelParam::Volume(volume))
        .unwrap();
    (c, id)
}

#[test]
fn factory_track_files_match_the_table() {
    let write = std::env::var_os("SOUNDER_WRITE_PRESETS").is_some();
    let scratch =
        std::env::temp_dir().join(format!("sounder-factory-tracks-{}", std::process::id()));
    for track in TRACKS {
        let (mut c, id) = make(track);
        if write {
            c.write_track_preset(id, track.name, &root()).unwrap();
        }
        let made = c.write_track_preset(id, track.name, &scratch).unwrap();
        let text = |path: &Path| std::fs::read_to_string(path).unwrap();
        let file = root()
            .join(presets::TRACKS_FOLDER)
            .join(format!("{}.{TRACK_PRESET_EXTENSION}", track.name));
        assert_eq!(text(&file), text(&made), "{}", track.name);
        assert!(
            presets::description(&file).is_some(),
            "{} has no description",
            track.name
        );
    }
    let files = presets::list_tracks(Some(&root()), None);
    assert_eq!(files.len(), TRACKS.len());
    let _ = std::fs::remove_dir_all(&scratch);
}

/// Each factory track plays one bar at a level that fits into a mix.
#[test]
fn factory_tracks_have_a_good_level() {
    let mut wrong = Vec::new();
    for track in TRACKS {
        let mut c = offline_controller();
        let file = root()
            .join(presets::TRACKS_FOLDER)
            .join(format!("{}.{TRACK_PRESET_EXTENSION}", track.name));
        let id = c.add_track_preset(&file, None).unwrap();
        let player = if track.instrument.is_some() {
            id
        } else {
            let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
            let player = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
            c.set_track_output(player, Some(id)).unwrap();
            player
        };
        let clip = c.insert_timeline_midi_clip(player, 0.0, 3_840.0).unwrap();
        // A pad needs a long chord, the others play four beats.
        let chord = track.name.contains("pad");
        let notes = track
            .notes
            .iter()
            .enumerate()
            .map(|(n, pitch)| match chord {
                true => Note::new(0.0, 3_600.0, *pitch, 100),
                false => Note::new(n as f64 * 960.0, 900.0, *pitch, 100),
            })
            .collect();
        c.set_notes(ClipRef::Timeline(clip), notes, "Notes")
            .unwrap();
        let path = std::env::temp_dir().join(format!(
            "sounder-level-{}-{}.wav",
            track.name,
            std::process::id()
        ));
        let request = crate::project_io::ExportRequest {
            path: path.clone(),
            file_type: sounder_io::export::FileType::Wav,
            format: sounder_io::export::WavFormat::Float32,
            dither: false,
            range: crate::project_io::ExportRange::Arrangement,
            tail_seconds: 1.0,
            content: crate::project_io::ExportContent::Track,
            mp3: Default::default(),
            target: None,
        };
        c.export_task(request, Default::default())().unwrap();
        let mut reader = hound::WavReader::open(&path).unwrap();
        let rate = reader.spec().sample_rate as f32;
        let samples: Vec<f32> = reader.samples::<f32>().map(Result::unwrap).collect();
        let _ = std::fs::remove_file(&path);
        let left: Vec<f32> = samples.iter().copied().step_by(2).collect();
        let right: Vec<f32> = samples.iter().copied().skip(1).step_by(2).collect();
        let loudness = LoudnessMeter::measure(&left, &right, rate);
        if !(-25.0..=-10.0).contains(&loudness.integrated) || loudness.true_peak > -1.0 {
            wrong.push(format!(
                "{}: {:.1} LUFS, {:.1} dBTP",
                track.name, loudness.integrated, loudness.true_peak
            ));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}
