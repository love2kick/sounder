//! The proof that undo takes back a copy of the grid into the arrangement completely:
//! the text of the saved project after undo is the text from before, for a project with all
//! that an arrangement can hold (phase 149, R-1).

use std::collections::HashSet;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::warp::WarpMode;
use sounder_engine::{ChannelParam, ChannelTarget, LaneStatus, LaunchMode, Source, TrackId};
use sounder_model::automation::lane_or_insert;
use sounder_model::{
    AudioTimelineClip, AutomationOwner, AutomationPoint, AutomationTarget, ClipId, ClipLaunch,
    ClipModel, ClipParams, ClipSource, FollowAction, FollowKind, Locator, MidiClip, Note,
    SignatureChange, SlotClip, SlotModel, TempoPoint, TimelineContent,
};

use super::{ArrangeError, ArrangePlace, Controller, GridPart, NewTrack, offline_controller};

const BAR: f64 = 3_840.0;

fn midi(name: &str, pitch: u8, bars: f64) -> SlotModel {
    let notes = vec![
        Note::new(0.0, 480.0, pitch, 100),
        Note::new(960.0, 240.0, pitch + 3, 70),
    ];
    let clip = MidiClip::new(notes, bars * BAR, true);
    let mut slot = SlotModel::new(name, None, SlotClip::Midi(Arc::new(clip)));
    slot.color = Some(2);
    slot.mode = LaunchMode::Toggle;
    slot
}

/// A warped audio loop with fades, a gain, a transpose and an envelope.
fn audio(name: &str) -> SlotModel {
    let buffer = AudioBuffer::new(48_000, vec![vec![0.25; 96_000]; 2]);
    let mut clip = AudioTimelineClip::new(ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams {
            looped: true,
            fade_in: 1_200,
            fade_out: 2_400,
            gain: 0.7,
            ..ClipParams::full(96_000, 0.0, 48_000.0)
        },
    });
    clip.warp = Some(100.0);
    clip.warp_mode = WarpMode::Complex;
    clip.transpose = -2.0;
    let mut slot = SlotModel::new(name, Some("/loops/loop.wav".into()), SlotClip::Audio(clip));
    let lane = lane_or_insert(&mut slot.envelopes, AutomationTarget::Pan);
    lane.envelope.insert(AutomationPoint::new(0.0, 0.5));
    slot
}

/// A project with a line of each kind in the grid and an arrangement with takes, clips
/// of both kinds, automation of tracks, a return and the master, tempo points, time
/// signatures, locators and a loop.
fn rich() -> (Controller, [TrackId; 3]) {
    let mut c = offline_controller();
    c.stop_autosave();
    let ids = [NewTrack::Midi(None), NewTrack::Midi(None), NewTrack::Audio]
        .map(|track| c.add_track(track, None).unwrap());
    let bus = c.add_return("Hall");
    for (row, name) in ["Intro", "Verse", "Break"].into_iter().enumerate() {
        c.insert_named_scene(row, name).unwrap();
    }
    let follow = FollowAction {
        a: FollowKind::Next,
        chance_a: 0.75,
        ..FollowAction::default()
    };
    let mut verse = midi("Verse bass", 40, 2.0);
    verse.launch = ClipLaunch {
        legato: true,
        velocity: 0.5,
        follow: Some(follow),
        ..ClipLaunch::default()
    };
    for (track, row, slot) in [
        (ids[0], 0, midi("Bass", 36, 4.0)),
        (ids[2], 0, audio("Loop")),
        (ids[0], 1, verse),
        (ids[1], 1, midi("Lead", 60, 1.0)),
        (ids[2], 2, audio("Loop 2")),
    ] {
        c.project.set_slot(track, row, Some(slot)).unwrap();
    }
    c.set_scene_repeats(1, 2).unwrap();
    c.set_scene_tempo(1, Some(90.0)).unwrap();
    c.set_scene_follow(1, Some(follow)).unwrap();

    // The arrangement: the grid itself and one more part, then all that is not a clip.
    c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::End)
        .unwrap();
    let cell = GridPart::CellTimes((ids[2], 0), 3);
    c.copy_to_arrangement(&cell, ArrangePlace::Bar(20)).unwrap();
    for track in [ids[0], ids[2]] {
        let clips = c.project.track(track).unwrap().clips.clone();
        c.project.add_take(track, &clips).unwrap();
        c.project.add_take(track, &clips[..1]).unwrap();
    }
    c.set_channel(ChannelTarget::Track(ids[0]), ChannelParam::Volume(0.6))
        .unwrap();
    for owner in [
        AutomationOwner::Track(ids[0]),
        AutomationOwner::Track(ids[2]),
        AutomationOwner::Return(bus),
        AutomationOwner::Master,
    ] {
        let lanes = c.project.lanes_mut(owner).unwrap();
        for target in [AutomationTarget::Volume, AutomationTarget::Pan] {
            let lane = lane_or_insert(lanes, target);
            for (bar, value) in [(0.0, 0.1), (6.5, 0.3), (30.0, 0.9)] {
                lane.envelope.insert(AutomationPoint::new(bar * BAR, value));
            }
        }
    }
    let song = c.project.song_mut();
    song.tempo.push(TempoPoint {
        tick: 40.0 * BAR,
        tempo: 140.0,
        ramp: true,
    });
    song.signatures.push(SignatureChange {
        tick: 36.0 * BAR,
        numerator: 7,
        denominator: 8,
    });
    song.locators.push(Locator {
        tick: 40.0 * BAR,
        name: "Coda".into(),
    });
    song.sort();
    c.set_loop_bars(3, 5).unwrap();
    let text = c.project_file_text();
    for part in ["Coda", "Hall", "takes", "fade_in", "follow"] {
        assert!(text.contains(part), "the project has no {part}");
    }
    (c, ids)
}

/// Compare two texts of projects: the first line that differs, not megabytes of text.
fn assert_same(now: &str, expected: &str, what: &str) {
    let lines = now.lines().zip(expected.lines()).enumerate();
    let first = lines.map(|(n, (a, b))| (n, a, b)).find(|(_, a, b)| a != b);
    assert_eq!(first, None, "{what}");
    assert_eq!(now.len(), expected.len(), "{what}");
}

/// All ways into the arrangement: the full song in place of the old one and at the end, one
/// line, one cell and a block of cells.
fn ways([bass, lead, loops]: [TrackId; 3]) -> Vec<(GridPart, ArrangePlace)> {
    vec![
        (GridPart::AllLines, ArrangePlace::Replace),
        (GridPart::AllLines, ArrangePlace::ReplaceNoCopy),
        (GridPart::AllLines, ArrangePlace::End),
        (GridPart::Lines(vec![1]), ArrangePlace::Bar(3)),
        (
            GridPart::Cells(vec![(loops, 0)]),
            ArrangePlace::At(5.5 * BAR),
        ),
        (
            GridPart::Cells(vec![(bass, 0), (bass, 1), (lead, 1)]),
            ArrangePlace::PlayHead,
        ),
        (GridPart::CellOnTrack((bass, 0), lead), ArrangePlace::Bar(2)),
    ]
}

/// The IDs of all clips of the timeline and of the take lanes.
fn clip_ids(c: &Controller) -> Vec<ClipId> {
    let tracks = c.project().tracks().iter();
    tracks
        .flat_map(|t| t.clips.iter().chain(t.takes.iter().flat_map(|l| &l.clips)))
        .map(|clip| clip.id)
        .collect()
}

#[test]
fn undo_gives_back_the_saved_project_byte_for_byte_and_redo_the_result() {
    let (mut c, ids) = rich();
    let before = c.project_file_text();
    let steps = c.history_depth();
    for (part, place) in ways(ids) {
        let what = format!("{part:?} {place:?}");
        c.copy_to_arrangement(&part, place).unwrap();
        let after = c.project_file_text();
        assert_ne!(after, before, "{what}");
        for _ in 0..2 {
            c.undo().unwrap();
            assert_same(&c.project_file_text(), &before, &what);
            assert_eq!(c.history_depth(), steps, "one step: {what}");
            c.redo().unwrap();
            assert_same(&c.project_file_text(), &after, &what);
        }
        c.undo().unwrap();
    }
    assert_same(&c.project_file_text(), &before, "after all ways");
}

/// The same while the song plays and while the grid plays: the transport, the song tempo and
/// the source do not change the result.
#[test]
fn undo_is_complete_while_the_song_or_the_grid_plays() {
    for source in [Source::Arrangement, Source::Grid] {
        let (mut c, ids) = rich();
        let before = c.project_file_text();
        for (part, place) in ways(ids) {
            let what = format!("{source:?} {part:?} {place:?}");
            let lane = LaneStatus {
                playing: (source == Source::Grid).then_some(1),
                ..LaneStatus::default()
            };
            c.report_lane_for_tests(ids[0], lane);
            c.report_source_for_tests(source, true, 7.3 * BAR);
            c.copy_to_arrangement(&part, place).unwrap();
            c.report_source_for_tests(source, true, 8.1 * BAR);
            let after = c.project_file_text();
            c.undo().unwrap();
            assert_same(&c.project_file_text(), &before, &what);
            c.redo().unwrap();
            assert_same(&c.project_file_text(), &after, &what);
            c.undo().unwrap();
            assert!(c.settings().playing, "the transport plays on: {what}");
        }
    }
}

/// Other edits before and after the Replace: each undo gives its own state, and each redo too.
#[test]
fn undo_step_by_step_through_other_edits_gives_each_state() {
    let (mut c, [bass, lead, _]) = rich();
    let mut states = vec![c.project_file_text()];
    c.rename_track(lead, "Solo").unwrap();
    states.push(c.project_file_text());
    c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::Replace)
        .unwrap();
    states.push(c.project_file_text());
    c.set_tempo(133.0);
    states.push(c.project_file_text());
    c.insert_midi_clip(lead, 2, None).unwrap();
    states.push(c.project_file_text());
    c.add_locator(2.0 * BAR, "New");
    c.set_loop_bars(1, 2).unwrap();
    states.push(c.project_file_text());
    c.remove_track(bass).unwrap();
    states.push(c.project_file_text());

    let mut steps = 0;
    for state in states.iter().rev().skip(1) {
        // The locator and the loop are two steps between two states.
        while c.project_file_text() != *state {
            c.undo().unwrap();
            steps += 1;
            assert!(steps <= 7, "a state did not come back");
        }
    }
    assert_eq!(steps, 7);
    for _ in 0..steps {
        c.redo().unwrap();
    }
    assert_same(&c.project_file_text(), states.last().unwrap(), "all redone");
}

/// The counters of the IDs go back with the undo: a later clip gets no ID of another clip,
/// on the timeline and in the take lanes.
#[test]
fn new_clips_after_an_undo_have_their_own_ids() {
    let (mut c, ids) = rich();
    c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::Replace)
        .unwrap();
    c.undo().unwrap();
    c.copy_to_arrangement(&GridPart::Cells(vec![(ids[1], 1)]), ArrangePlace::Bar(50))
        .unwrap();
    assert!(c.redo().is_err(), "a new edit ends the redo");
    let all = clip_ids(&c);
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
}

/// A frozen track: an error, no change, no undo step and no copy.
#[test]
fn a_frozen_track_stops_the_replace_and_nothing_changes() {
    let (mut c, [bass, lead, _]) = rich();
    c.freeze_all_midi().unwrap();
    super::renders::tests::wait_render(&mut c);
    assert!(c.is_frozen(bass));
    let dir = sounder_test_dir::TestDir::new("frozen");
    c.use_archive(&dir, false);
    let (before, steps) = (c.project_file_text(), c.history_depth());
    for place in [ArrangePlace::Replace, ArrangePlace::End] {
        let error = c
            .copy_to_arrangement(&GridPart::AllLines, place)
            .unwrap_err();
        assert!(String::from(error).contains("is frozen"));
    }
    assert_same(&c.project_file_text(), &before, "frozen");
    assert_eq!(c.history_depth(), steps);
    assert!(c.versions(None).unwrap().is_empty());
    // A freeze is an edit as each other: the undo of a Replace after an unfreeze keeps it.
    c.unfreeze(bass).unwrap();
    c.unfreeze(lead).unwrap();
    let before = c.project_file_text();
    c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::ReplaceNoCopy)
        .unwrap();
    c.undo().unwrap();
    assert_same(&c.project_file_text(), &before, "after the unfreeze");
}

/// R-3: a Replace keeps a copy that opens with the full arrangement, only if there is one to
/// lose. The other places keep none. Without the copy nothing changes.
#[test]
fn a_replace_keeps_a_copy_that_opens_with_the_old_arrangement() {
    let (mut c, ids) = rich();
    let temp = sounder_test_dir::TestDir::new("replace");
    let dir = temp.join("archive");
    c.use_archive(&temp, false);
    let clips = clip_ids(&c).len();
    let steps = c.history_depth();

    // The folder cannot be made: an error for the person, and no change.
    std::fs::write(&dir, "a file").unwrap();
    let before = c.project_file_text();
    let error = c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::Replace);
    assert!(matches!(error, Err(ArrangeError::NoCopy(_))), "{error:?}");
    assert_same(&c.project_file_text(), &before, "no copy");
    assert_eq!(c.history_depth(), steps);
    std::fs::remove_file(&dir).unwrap();

    let made = c
        .copy_to_arrangement(&GridPart::AllLines, ArrangePlace::Replace)
        .unwrap();
    let copy = made.copy.expect("a copy");
    let versions = c.versions(None).unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(
        (&versions[0].path, versions[0].reason().as_str()),
        (&copy, "Before Replace")
    );
    assert!(copy.starts_with(&dir));
    assert!(c.project_path().is_none(), "the project keeps its own file");
    for place in [ArrangePlace::End, ArrangePlace::ReplaceNoCopy] {
        assert_eq!(
            c.copy_to_arrangement(&GridPart::AllLines, place)
                .unwrap()
                .copy,
            None
        );
    }
    assert_eq!(c.versions(None).unwrap().len(), 1);

    let mut other = offline_controller();
    other.stop_autosave();
    other.open_version(&versions[0]).unwrap();
    assert!(
        other.project_name().starts_with("Untitled ("),
        "{}",
        other.project_name()
    );
    assert_eq!(clip_ids(&other).len(), clips);
    let song = other.project().song();
    assert!(song.locators.iter().any(|l| l.name == "Coda"));
    assert_eq!(song.master_automation.len(), 2);
    let bass = other.project().track(ids[0]).unwrap();
    assert!(matches!(bass.clips[0].content, TimelineContent::Midi(_)));

    // An empty arrangement has nothing to lose: the envelopes of the grid clips do not count.
    let (mut c, _) = rich();
    c.use_archive(&temp, false);
    super::arrange_lines::clear_arrangement(&mut c.project);
    assert_eq!(c.arrangement_content(), None);
    let made = c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::Replace);
    assert_eq!(made.unwrap().copy, None);
}
