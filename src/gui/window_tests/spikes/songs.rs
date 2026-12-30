//! The songs of the measure: copies of two demo songs, and a song with each kind of device
//! that has work in the background.

use std::path::{Path, PathBuf};

use sounder_dsp::effects::convolution::SPACE;
use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::{ChannelTarget, DeviceKind, Note};

use super::super::synth_support::add_synth_plugins;
use super::super::synth_times::drum_files;
use crate::controller::mods::ModOwner;
use crate::controller::{ClipRef, Controller, DeviceChoice, InstrumentChoice, NewTrack};

/// One bar of 4/4 in ticks.
const BAR: f64 = 3840.0;

/// The bars of the clips of the made song.
const BARS: usize = 16;

/// A song of the measure.
pub(super) struct Song {
    pub(super) name: &'static str,
    /// The place where the measure starts, in ticks.
    pub(super) position: f64,
    /// The project file of a copied demo song, or `None` for the made song.
    file: Option<PathBuf>,
    /// The folder for the new files.
    folder: PathBuf,
}

/// Copy a folder with its folders.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Give the songs of the measure with their files in `dir`.
pub(super) fn all(dir: &Path) -> Vec<Song> {
    let demo = dir.join("demo");
    copy_folder(&crate::demo::find_dir().unwrap(), &demo);
    let copied = |name, file: &str, bar: usize| Song {
        name,
        position: bar as f64 * BAR,
        file: Some(demo.join(file)),
        folder: dir.to_owned(),
    };
    vec![
        copied("jcore", "jcore/neon_sakura_overdrive.sounder", 64),
        copied("tbm", "tbm/tbm_v4.sounder", 32),
        made(dir),
    ]
}

/// Give the made song with its new files in `dir`.
pub(super) fn made(dir: &Path) -> Song {
    Song {
        name: "made",
        position: BAR,
        file: None,
        folder: dir.to_owned(),
    }
}

impl Song {
    /// Open the song in `controller`. All its files are loaded then.
    pub(super) fn open(&self, controller: &mut Controller) {
        controller.set_record_dir(self.folder.join("recordings"));
        add_synth_plugins(controller);
        match &self.file {
            Some(file) => controller.open_project(file).unwrap(),
            None => make(controller),
        }
        controller.stop_autosave();
        let time = std::time::Duration::from_secs(60);
        assert!(controller.wait_for_imports(time), "the files load");
    }
}

/// Give chords and a fast line for the made song.
fn notes() -> Vec<Note> {
    let chord = |beat: usize| {
        let start = beat as f64 * BAR / 4.0;
        let root = 48 + [0, 5, 3, 7][beat / 4 % 4];
        let chord = [0, 3, 7].map(|step| Note::new(start, BAR / 4.0, root + step, 90));
        let line = [12, 15].map(|step| Note::new(start, BAR / 8.0, root + step, 100));
        chord.into_iter().chain(line)
    };
    (0..BARS * 4).flat_map(chord).collect()
}

/// Add a MIDI track with a clip on the timeline and one in the first two scenes.
fn midi_track(controller: &mut Controller, instrument: InstrumentChoice) -> TrackId {
    let track = controller.add_track(NewTrack::Midi(Some(instrument)), None);
    let track = track.unwrap();
    let clip = controller
        .insert_timeline_midi_clip(track, 0.0, BARS as f64 * BAR)
        .unwrap();
    controller
        .set_notes(ClipRef::Timeline(clip), notes(), "Notes")
        .unwrap();
    for scene in 0..2 {
        controller
            .insert_midi_clip(track, scene, Some(BARS as u32))
            .unwrap();
        controller
            .set_notes(ClipRef::Slot(track, scene), notes(), "Notes")
            .unwrap();
    }
    for kind in [DeviceKind::Eq, DeviceKind::Compressor] {
        let effect = DeviceChoice::Builtin(kind);
        controller
            .insert_device(ChannelTarget::Track(track), None, &effect)
            .unwrap();
    }
    track
}

/// Make the song with each device that has work in the background.
fn make(controller: &mut Controller) {
    controller.set_tempo(126.0);
    controller.add_scenes_until(2);
    for id in [
        sounder_supernova::ID,
        sounder_mono::ID,
        sounder_mdrc::ID,
        sounder_fm6::ID,
        sounder_sketch::ID,
        sounder_workstation::ID,
    ] {
        let track = midi_track(controller, InstrumentChoice::Plugin(id.to_owned()));
        if id == sounder_workstation::ID {
            let files = drum_files();
            controller
                .add_zone_files(ModOwner::Track(track), &files, 36)
                .unwrap();
        }
    }
    for kind in [InstrumentKind::Synth2, InstrumentKind::Patch] {
        midi_track(controller, InstrumentChoice::Builtin(kind));
    }
    let audio = crate::demo::find_dir().unwrap().join("audio");
    for (kind, count) in [(InstrumentKind::Sampler, 1), (InstrumentKind::Drums, 8)] {
        let track = midi_track(controller, InstrumentChoice::Builtin(kind));
        let files = drum_files();
        for index in 0..count {
            let file = if kind == InstrumentKind::Sampler {
                audio.join("bass_sounder_120.wav")
            } else {
                files[index % files.len()].clone()
            };
            controller.load_sample(track, index, file).unwrap();
        }
    }
    for file in ["beat_funky_120.wav", "perc_crossed_120.wav"] {
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        controller
            .add_clip_from_file(track, audio.join(file), 0.0)
            .unwrap();
        assert!(controller.wait_for_imports(std::time::Duration::from_secs(60)));
        let clip = controller.project().track(track).unwrap().clips[0].id;
        controller.turn_warp_on(clip).unwrap();
        controller
            .set_clip_loop(clip, Some(BARS as f64 * BAR))
            .unwrap();
    }
    let room = controller.add_return("Hall");
    let effect = DeviceChoice::Builtin(DeviceKind::Convolution);
    let hall = controller.insert_device(ChannelTarget::Return(room), None, &effect);
    controller
        .set_device_param(hall.unwrap(), SPACE, 2.0)
        .unwrap();
}
