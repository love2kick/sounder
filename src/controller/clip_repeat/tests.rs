use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_model::{
    AudioTimelineClip, ClipModel, ClipParams, ClipSource, MidiClip, TimelineContent,
};

use super::*;
use crate::controller::{ArrangePlace, GridPart, NewTrack, offline_controller};

const BAR: f64 = 3_840.0;

fn audio(bars: f64) -> AudioTimelineClip {
    let frames = (bars * 96_000.0) as usize;
    AudioTimelineClip::new(ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.5; frames]]))),
        sample_rate: 48_000,
        params: ClipParams::full(frames as u64, 0.0, 48_000.0),
    })
}

/// An audio track with a clip of 1.3 bars that plays one time in line 1 of 4 bars, and a MIDI
/// track with a loop of one bar.
fn setup() -> (Controller, [TrackId; 2]) {
    let mut c = offline_controller();
    let sample = c.add_track(NewTrack::Audio, None).unwrap();
    let midi = c.add_track(NewTrack::Midi(None), None).unwrap();
    c.add_scenes_until(2);
    c.set_scene_bars(0, Some(4)).unwrap();
    let clip = SlotClip::Audio(audio(1.3));
    c.set_slot_for_test(sample, 0, SlotModel::new("vocal", None, clip));
    let clip = SlotClip::Midi(Arc::new(MidiClip::new(Vec::new(), BAR, true)));
    c.set_slot_for_test(midi, 0, SlotModel::new("riff", None, clip));
    (c, [sample, midi])
}

fn repeats(c: &Controller, tracks: [TrackId; 2]) -> [ClipRepeat; 2] {
    tracks.map(|track| c.project().slot(track, 0).unwrap().repeat())
}

#[test]
fn a_change_of_more_slots_is_one_undo_step() {
    let (mut c, tracks) = setup();
    let cells = tracks.map(|track| (track, 0));
    let old = [ClipRepeat::Once, ClipRepeat::Loop];
    assert_eq!(repeats(&c, tracks), old);
    c.set_slots_repeat(&cells, ClipRepeat::Times(3)).unwrap();
    assert_eq!(repeats(&c, tracks), [ClipRepeat::Times(3); 2]);
    c.undo().unwrap();
    assert_eq!(repeats(&c, tracks), old);

    // On: a sample fills its line, a MIDI clip keeps its loop. Off: both play one time.
    c.set_slots_looped(&cells, true).unwrap();
    assert_eq!(repeats(&c, tracks), [ClipRepeat::Fill, ClipRepeat::Loop]);
    c.set_slots_looped(&cells, false).unwrap();
    assert_eq!(repeats(&c, tracks), [ClipRepeat::Once; 2]);
    c.undo().unwrap();
    c.undo().unwrap();
    assert_eq!(repeats(&c, tracks), old);

    // Empty slots do not count, and no change makes no step.
    let error = c.set_slots_looped(&[(tracks[0], 1)], true).unwrap_err();
    assert!(error.contains("empty"), "{error}");
    c.set_slots_looped(&[(tracks[0], 1), cells[1]], true)
        .unwrap();
    assert!(c.set_slot_looped(tracks[0], 1, true).is_err());
    assert_eq!(repeats(&c, tracks), old);
}

/// The copy into the arrangement follows the repeats: the line, and one slot alone.
#[test]
fn the_arrangement_gets_the_repeats() {
    let (mut c, [track, midi]) = setup();
    c.clear_slot(midi, 0).unwrap();
    let mut made = |repeat, part: &GridPart| {
        c.set_slots_repeat(&[(track, 0)], repeat).unwrap();
        let made = c.copy_to_arrangement(part, ArrangePlace::End).unwrap();
        c.undo().unwrap();
        let bars = |tick: f64| (tick / BAR * 10.0).round() / 10.0;
        let clips = made
            .clips
            .iter()
            .map(|&(_, _, start, end)| (bars(start), bars(end)));
        (clips.collect::<Vec<_>>(), bars(made.end))
    };
    let line = GridPart::Lines(vec![0]);
    let twice = vec![(0.0, 1.3), (2.0, 3.3)];
    assert_eq!(made(ClipRepeat::Fill, &line), (twice.clone(), 4.0));
    assert_eq!(made(ClipRepeat::Times(1), &line), (vec![(0.0, 1.3)], 4.0));
    let one = GridPart::Cells(vec![(track, 0)]);
    assert_eq!(made(ClipRepeat::Fill, &one), (vec![(0.0, 1.3)], 2.0));
    assert_eq!(made(ClipRepeat::Times(2), &one), (twice, 4.0));
}

/// A sample from the arrangement repeats in its line. A clip that is a loop there stays as it is.
#[test]
fn a_sample_of_the_arrangement_fills_its_line() {
    let (mut c, [track, _]) = setup();
    c.clear_slot(track, 0).unwrap();
    let params = audio(1.3).clip;
    let id = c.add_audio_clip_for_test(params);
    c.copy_clip_to_slot(id, track, 0).unwrap();
    let repeat = |c: &Controller| c.project().slot(track, 0).unwrap().repeat();
    assert_eq!(repeat(&c), ClipRepeat::Fill);
    c.project.change_clip(id, |clip| {
        if let TimelineContent::Audio(audio) = &mut clip.content {
            (audio.clip.params.looped, audio.clip.params.loop_length) = (true, BAR);
        }
    });
    c.copy_clip_to_slot(id, track, 0).unwrap();
    assert_eq!(repeat(&c), ClipRepeat::Loop);
}
