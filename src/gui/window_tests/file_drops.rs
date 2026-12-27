//! Window tests of the files that the user drops from the file manager: the order in which the
//! targets under the pointer take them.
//!
//! The targets of the panels do not lie over each other in the window. The tests put the places
//! of a patch sample, a zone map and a sampler over a pad, a slot or a track row, so that one
//! drop reaches all of them.

use super::*;
use crate::controller::mods::ModOwner;
use crate::controller::{InstrumentChoice, NewTrack, PatchOwner};
use sounder_test_dir::TestDir;

type Window = Harness<'static, SounderApp>;

/// A file that the user drags from the file manager.
#[derive(Debug)]
struct ManagerFile(PathBuf);

impl egui::DroppedFile for ManagerFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Let the system drop `files` at the place of the pointer in the next frame.
pub(super) fn drop_files(harness: &mut Window, files: Vec<PathBuf>) {
    for file in files {
        let file = std::sync::Arc::new(ManagerFile(file));
        harness.input_mut().dropped_files.push(file);
    }
}

/// The tracks of the tests. Each one has a target for a file.
#[derive(Clone, Copy)]
struct Tracks {
    drums: TrackId,
    midi: TrackId,
    audio: TrackId,
    patch: TrackId,
    sampler: TrackId,
    zones: TrackId,
}

/// Make the window with the tracks of the tests. The device panel shows the drum pads.
fn drop_window(view: View) -> (Window, Tracks) {
    let mut controller = offline_controller();
    controller.stop_autosave();
    add_synth_plugins(&mut controller);
    let builtin = |kind| NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)));
    let plugin = InstrumentChoice::Plugin(sounder_workstation::ID.to_owned());
    let mut add = |track| controller.add_track(track, None).unwrap();
    let tracks = Tracks {
        drums: add(builtin(InstrumentKind::Drums)),
        midi: add(builtin(InstrumentKind::Synth)),
        audio: add(NewTrack::Audio),
        patch: add(builtin(InstrumentKind::Patch)),
        sampler: add(builtin(InstrumentKind::Sampler)),
        zones: add(NewTrack::Midi(Some(plugin))),
    };
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(controller, saved, view);
    harness.state_mut().select_track(tracks.drums);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 4);
    (harness, tracks)
}

/// The demo drum samples with the `names`.
fn drum_files(names: &[&str]) -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums");
    let files = names.iter();
    files
        .map(|name| folder.join(format!("{name}.wav")))
        .collect()
}

/// Drop `files` at `at`, where also a patch sample, a sampler and, with `map`, a zone map lie.
fn drop_on_all(harness: &mut Window, tracks: Tracks, at: Pos2, files: Vec<PathBuf>, map: bool) {
    hover(harness, at);
    let rect = Rect::from_min_size(at, Vec2::ZERO).expand(4.0);
    let ctx = harness.ctx.clone();
    patch_samples::put_row(&ctx, rect, PatchOwner::Track(tracks.patch), 0);
    instrument::put_sampler_zone(&ctx, rect, tracks.sampler);
    if map {
        zones_page::put_map(&ctx, rect, tracks.zones);
    }
    drop_files(harness, files);
    frames(harness, 1);
    assert!(controller_mut(harness).wait_for_imports(WAIT_TIME));
    frames(harness, 2);
}

/// Give the name of a file without its folder and ending.
fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Give the name of the sample `index` of the instrument of `track`.
fn sample_of(harness: &Window, track: TrackId, index: usize) -> Option<String> {
    controller(harness).sample_file(track, index).map(stem)
}

/// Give the name of the first sample of the patch.
fn patch_sample(harness: &Window, tracks: Tracks) -> Option<String> {
    let sample = controller(harness).patch_sample(PatchOwner::Track(tracks.patch), 0)?;
    sample.file.as_deref().map(stem)
}

/// Give the names of the zones of the Workstation.
fn zone_names(harness: &Window, tracks: Tracks) -> Vec<String> {
    let map = controller(harness).zones(ModOwner::Track(tracks.zones));
    map.unwrap().zones.into_iter().map(|z| z.name).collect()
}

/// Give the names of the tracks that came after the tracks of the tests, sorted: the
/// imports can end in another order.
fn new_tracks(harness: &Window) -> Vec<String> {
    let tracks = controller(harness).project().tracks().iter();
    let mut names: Vec<_> = tracks.skip(6).map(|t| t.name.clone()).collect();
    names.sort();
    names
}

fn some(name: &str) -> Option<String> {
    Some(name.to_owned())
}

/// The slot comes after the patch sample and the sampler. The files that are left make tracks.
#[test]
fn files_on_a_slot_go_to_the_targets_over_it_first() {
    let (mut harness, tracks) = drop_window(View::Session);
    let at = slot(&harness, tracks.audio, 0).center();
    let files = drum_files(&["kick", "snare", "clap", "ride", "rim"]);
    drop_on_all(&mut harness, tracks, at, files, false);
    assert_eq!(patch_sample(&harness, tracks), some("kick"));
    assert_eq!(sample_of(&harness, tracks.sampler, 0), some("snare"));
    let clip = controller(&harness).clip_name(ClipRef::Slot(tracks.audio, 0));
    assert_eq!(clip, Some("clap"));
    assert_eq!(new_tracks(&harness), ["ride.wav", "rim.wav"]);
}

/// The zone map comes after the patch sample and takes all other files.
#[test]
fn a_zone_map_takes_all_files_before_the_sampler_and_the_slot() {
    let (mut harness, tracks) = drop_window(View::Session);
    let at = slot(&harness, tracks.audio, 0).center();
    let files = drum_files(&["kick", "snare", "clap"]);
    drop_on_all(&mut harness, tracks, at, files, true);
    assert_eq!(patch_sample(&harness, tracks), some("kick"));
    assert_eq!(zone_names(&harness, tracks), ["snare", "clap"]);
    assert_eq!(sample_of(&harness, tracks.sampler, 0), None);
    let slot = controller(&harness).project().slot(tracks.audio, 0);
    assert!(slot.is_none(), "no clip");
    assert_eq!(new_tracks(&harness), [""; 0]);
}

/// A pad takes one file before the patch sample and the sampler.
#[test]
fn a_pad_takes_the_first_file_of_a_drop() {
    let (mut harness, tracks) = drop_window(View::Mixer);
    let pad = drums::pad_rect(&harness.ctx, tracks.drums, 2).expect("the pads show");
    let files = drum_files(&["kick", "snare", "clap", "ride"]);
    drop_on_all(&mut harness, tracks, pad.center(), files, false);
    assert_eq!(sample_of(&harness, tracks.drums, 2), some("kick"));
    assert_eq!(patch_sample(&harness, tracks), some("snare"));
    assert_eq!(sample_of(&harness, tracks.sampler, 0), some("clap"));
    assert_eq!(new_tracks(&harness), ["ride.wav"]);
}

/// The row of a MIDI track takes the MIDI files, wherever they are in the drop. The audio
/// files go to the other targets.
#[test]
fn a_track_row_takes_the_files_of_its_kind_before_all_other_targets() {
    let dir = TestDir::new("file-drops");
    std::fs::create_dir_all(&dir).unwrap();
    let song = dir.join("song.mid");
    let (mut harness, tracks) = drop_window(View::Arrangement);
    let live = controller_mut(&mut harness);
    let id = live
        .insert_timeline_midi_clip(tracks.midi, 0.0, 3840.0)
        .unwrap();
    let clip = ClipRef::Timeline(id);
    let note = sounder_model::Note::new(0.0, 960.0, 60, 100);
    live.set_notes(clip, vec![note], "Notes").unwrap();
    live.export_midi_clip(clip, &song).unwrap();
    frames(&mut harness, 2);
    let at = row_point(&harness, tracks.midi, 2.0 * 3840.0) + egui::vec2(1.0, 0.0);
    let mut files = drum_files(&["kick", "snare", "clap"]);
    files.insert(1, song);
    drop_on_all(&mut harness, tracks, at, files, false);
    assert_eq!(clip_starts(&harness, tracks.midi), [0.0, 2.0 * 3840.0]);
    assert_eq!(patch_sample(&harness, tracks), some("kick"));
    assert_eq!(sample_of(&harness, tracks.sampler, 0), some("snare"));
    assert_eq!(new_tracks(&harness), ["clap.wav"]);
}
