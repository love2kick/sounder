use sounder_engine::DeviceKind;
use sounder_model::ChannelTarget;

use super::*;
use crate::controller::{DeviceChoice, NewTrack, offline_controller};

const BAR: f64 = 3_840.0;

/// Give a controller with a MIDI, a MIDI and an audio track, and a clip of
/// one bar at bar 1 on each MIDI track.
fn setup() -> (Controller, [TrackId; 3], [ClipId; 2]) {
    let mut controller = offline_controller();
    let a = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let b = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    let ca = controller.insert_timeline_midi_clip(a, 0.0, BAR).unwrap();
    let cb = controller.insert_timeline_midi_clip(b, BAR, BAR).unwrap();
    (controller, [a, b, audio], [ca, cb])
}

fn starts(controller: &Controller, track: TrackId) -> Vec<f64> {
    let mut starts: Vec<f64> = controller
        .project()
        .track(track)
        .unwrap()
        .clips
        .iter()
        .map(TimelineClip::start)
        .collect();
    starts.sort_by(f64::total_cmp);
    starts
}

#[test]
fn insert_time_moves_automation_and_takes() {
    // D41: only the clips of the main lane moved.
    use sounder_model::{AutomationOwner, AutomationTarget, automation::lane};

    let (mut controller, [a, _, _], [ca, _]) = setup();
    let owner = AutomationOwner::Track(a);
    for tick in [0.0, 2.0 * BAR] {
        controller
            .add_automation_point(owner, AutomationTarget::Pan, tick, 0.5)
            .unwrap();
    }
    let take = controller.project().clip(ca).unwrap().1.clone();
    let mut later = take.clone();
    later.set_start(2.0 * BAR);
    controller.project.add_take(a, &[take, later]).unwrap();
    controller.insert_time(&[a], BAR, BAR);
    let lanes = controller.project().lanes(owner).unwrap();
    let ticks: Vec<f64> = lane(lanes, AutomationTarget::Pan)
        .unwrap()
        .envelope
        .points()
        .iter()
        .map(|p| p.tick)
        .collect();
    // A point at the insert position keeps the curve before it.
    assert_eq!(ticks, [0.0, BAR, 3.0 * BAR]);
    let takes: Vec<f64> = controller.project().track(a).unwrap().takes[0]
        .clips
        .iter()
        .map(TimelineClip::start)
        .collect();
    assert_eq!(takes, [0.0, 3.0 * BAR]);
}

#[test]
fn insert_time_with_no_change_makes_no_undo_step() {
    // D39: the checkpoint came before the check for clips after the position.
    let (mut controller, [a, _, _], _) = setup();
    let depth = controller.history_depth();
    controller.insert_time(&[a], 4.0 * BAR, BAR);
    assert_eq!(controller.history_depth(), depth);
    controller.insert_time(&[a], 0.0, BAR);
    assert_eq!(controller.history_depth(), depth + 1);
}

#[test]
fn two_clips_paste_on_their_rows_and_undo_in_one_step() {
    let (mut controller, [a, b, _], [ca, cb]) = setup();
    assert_eq!(controller.copy_clips(&[ca, cb]).unwrap(), 2);
    assert_eq!(
        controller.clipboard_text().as_deref(),
        Some("2 clips (2 bars)")
    );
    let ids = controller.paste_clip(a, 8.0 * BAR).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(starts(&controller, a), [0.0, 8.0 * BAR]);
    assert_eq!(
        starts(&controller, b),
        [BAR, 9.0 * BAR],
        "the distance stays"
    );
    assert_eq!(controller.undo().unwrap(), "Paste clips");
    assert_eq!(starts(&controller, a), [0.0]);
    assert_eq!(starts(&controller, b), [BAR]);
}

#[test]
fn paste_on_the_wrong_kind_or_past_the_last_track_gives_the_fix() {
    let (mut controller, [_, b, audio], [ca, cb]) = setup();
    controller.copy_clip(ca).unwrap();
    let error = controller.paste_clip(audio, 0.0).unwrap_err();
    assert!(error.contains("Select a MIDI track"), "{error}");
    controller.copy_clips(&[ca, cb]).unwrap();
    // The second row lands on the audio track.
    let error = controller.paste_clip(b, 0.0).unwrap_err();
    assert!(error.contains("MIDI track"), "{error}");
    assert_eq!(starts(&controller, b), [BAR], "nothing changed");
}

#[test]
fn time_range_copy_cut_delete_and_duplicate() {
    let (mut controller, [a, b, _], _) = setup();
    // Half a bar of each clip is in the range from 0.5 to 1.5 bars.
    let (start, end) = (BAR / 2.0, 1.5 * BAR);
    assert_eq!(controller.copy_range(&[a, b], start, end).unwrap(), 2);
    assert_eq!(
        controller.clipboard_text().as_deref(),
        Some("2 clips (1 bar)")
    );
    let copies = controller.duplicate_range(&[a, b], start, end).unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(starts(&controller, a), [0.0, 1.5 * BAR]);
    assert_eq!(starts(&controller, b), [BAR, 1.5 * BAR + BAR / 2.0]);
    assert_eq!(controller.undo().unwrap(), "Duplicate time");

    controller.delete_range(&[a], start, end);
    let tempo = controller.settings().tempo;
    let clip = &controller.project().track(a).unwrap().clips[0];
    assert_eq!((clip.start(), clip.end(tempo)), (0.0, start));
    assert_eq!(controller.undo().unwrap(), "Delete time");

    assert_eq!(controller.cut_range(&[b], start, end).unwrap(), 1);
    assert_eq!(starts(&controller, b), [end]);
    assert_eq!(controller.undo().unwrap(), "Cut time");
    assert!(controller.copy_range(&[a], 3.0 * BAR, 4.0 * BAR).is_err());
}

#[test]
fn delete_time_closes_the_gap_on_all_tracks_in_one_step() {
    use sounder_model::{AutomationOwner, AutomationTarget, automation::lane};

    let (mut controller, [a, b, _], [ca, _]) = setup();
    // A clip at bar 3 on a, a take at bar 3, a pan curve, master and
    // return points, a locator, a tempo point and a signature change.
    controller
        .insert_timeline_midi_clip(a, 2.0 * BAR, BAR)
        .unwrap();
    let mut take = controller.project().clip(ca).unwrap().1.clone();
    take.set_start(2.0 * BAR);
    controller.project.add_take(a, &[take]).unwrap();
    let ret = controller.add_return("");
    let owners = [
        AutomationOwner::Track(a),
        AutomationOwner::Master,
        AutomationOwner::Return(ret),
    ];
    for owner in owners {
        for (tick, value) in [(0.0, 0.0), (3.0 * BAR, 1.0)] {
            controller
                .add_automation_point(owner, AutomationTarget::Pan, tick, value)
                .unwrap();
        }
    }
    controller.add_locator(3.0 * BAR, "Chorus");
    controller.add_locator(1.25 * BAR, "Gone");
    controller.add_tempo_point(2.0 * BAR, 90.0, false).unwrap();
    controller
        .add_signature_change(4.0 * BAR, TimeSignature::new(3, 4).unwrap())
        .unwrap();
    let steps = controller.history_depth();

    // Delete bar 2 (from 1 to 2 bars).
    assert!(controller.delete_time(BAR, 2.0 * BAR));
    assert_eq!(controller.history_depth(), steps + 1);
    assert_eq!(starts(&controller, a), [0.0, BAR]);
    // The clip of b was in the range: it is gone.
    assert!(starts(&controller, b).is_empty());
    let track = controller.project().track(a).unwrap();
    assert_eq!(track.takes[0].clips[0].start(), BAR);
    for owner in owners {
        let lanes = controller.project().lanes(owner).unwrap();
        let pan = lane(lanes, AutomationTarget::Pan).unwrap();
        let ticks: Vec<f64> = pan.envelope.points().iter().map(|p| p.tick).collect();
        assert_eq!(ticks.last(), Some(&(2.0 * BAR)), "{owner:?}");
    }
    let song = controller.project().song();
    let locators: Vec<(f64, &str)> = song
        .locators
        .iter()
        .map(|l| (l.tick, l.name.as_str()))
        .collect();
    assert_eq!(locators, [(2.0 * BAR, "Chorus")]);
    assert_eq!(song.tempo[0].tick, BAR);
    assert_eq!(song.signatures[0].tick, 3.0 * BAR);

    assert_eq!(controller.undo().unwrap(), "Delete time (close the gap)");
    assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR]);
    assert_eq!(starts(&controller, b), [BAR]);
}

#[test]
fn delete_time_after_the_song_makes_no_undo_step() {
    let (mut controller, _, _) = setup();
    let steps = controller.history_depth();
    assert!(!controller.delete_time(8.0 * BAR, 9.0 * BAR));
    assert!(!controller.delete_time(BAR, BAR));
    assert_eq!(controller.history_depth(), steps);
}

#[test]
fn insert_time_moves_later_clips_and_cuts_a_clip_over_the_place() {
    let (mut controller, [a, b, _], _) = setup();
    controller.insert_time(&[a, b], BAR / 2.0, BAR);
    // The clip on a is cut at half a bar, its second half moves one bar.
    assert_eq!(starts(&controller, a), [0.0, 1.5 * BAR]);
    assert_eq!(starts(&controller, b), [2.0 * BAR]);
    assert_eq!(controller.undo().unwrap(), "Insert time");
    assert_eq!(starts(&controller, a), [0.0]);
}

#[test]
fn cut_clips_and_cut_device_fill_the_clipboards() {
    let (mut controller, [a, _, audio], [ca, _]) = setup();
    assert_eq!(controller.cut_clips(&[ca]).unwrap(), 1);
    assert!(starts(&controller, a).is_empty());
    assert_eq!(controller.undo().unwrap(), "Cut clips");
    let target = ChannelTarget::Track(audio);
    let eq = controller
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    let name = controller.cut_device(eq).unwrap();
    assert!(controller.project().device(eq).is_none());
    assert_eq!(
        controller.clipboard_text(),
        Some(format!("1 clip (1 bar) · {name}"))
    );
}

#[test]
fn clip_text_counts_bars() {
    let four = TimeSignature::new(4, 4).unwrap();
    assert_eq!(clips_text(1, BAR, four), "1 clip (1 bar)");
    assert_eq!(clips_text(3, 2.5 * BAR, four), "3 clips (2.5 bars)");
}
