use std::collections::VecDeque;
use std::sync::{Arc, mpsc};

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{BlockStatus, LaneStatus, TrackId};
use sounder_model::{
    AudioTimelineClip, ClipId, ClipSource, SlotClip, TimelineClip, TimelineContent,
};

use super::capture::Capture;
use super::takes::{Take, take_name, take_placements, tick_at};
use super::warp_renders::WarpRenders;
use crate::controller::warp_queue::{PLAYING, SLOT, TIMELINE, WarpQueue, WarpTarget};
use crate::controller::{ClipRef, Controller};
use crate::importer::ImportKind;

use sounder_model::ClipModel;
use std::thread;
use std::time::{Duration, Instant};

use crate::controller::{NewTrack, offline_controller};

/// Add an audio track with a loop of 2 s in memory, with warp at 120 BPM.
/// Give the clip.
fn warped_loop(controller: &mut Controller) -> ClipId {
    let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 96_000]]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: sounder_model::ClipParams::full(96_000, 0.0, 48_000.0),
    };
    let track = controller.project.add_audio_track("loop", None, clip);
    let id = controller.project.track(track).unwrap().clips[0].id;
    controller.set_warp(id, Some(120.0)).unwrap();
    id
}

/// Wait until no warp render is in progress.
fn wait_for_warp(controller: &mut Controller) {
    let start = Instant::now();
    loop {
        controller.handle_warp_results();
        if controller.warp_renders_pending() == 0 {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the render hangs"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

/// Import a demo file into a new track. Give the audio of its clip.
fn import_demo(controller: &mut Controller, name: &str) -> AudioTimelineClip {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("demo/audio")
        .join(name);
    controller
        .importer
        .start(path, ImportKind::NewTrack, 48_000);
    let start = Instant::now();
    let done = loop {
        if let Some(done) = controller.importer.poll() {
            break done;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the import hangs"
        );
        thread::sleep(Duration::from_millis(5));
    };
    controller.handle_import(done);
    let clip = &controller.project.tracks().last().unwrap().clips[0];
    let TimelineContent::Audio(audio) = &clip.content else {
        panic!("an audio clip");
    };
    audio.clone()
}

#[test]
fn imported_loop_gets_warp() {
    use sounder_core::warp::WarpMode;
    let mut controller = offline_controller();
    let drums = import_demo(&mut controller, "drums_main_120.wav");
    assert_eq!(
        (drums.warp, drums.warp_mode),
        (Some(120.0), WarpMode::Beats)
    );
    let bass = import_demo(&mut controller, "bass_sounder_120.wav");
    assert_eq!(
        (bass.warp, bass.warp_mode),
        (Some(120.0), WarpMode::Complex)
    );
    // A one-shot keeps its own speed.
    let shot = import_demo(&mut controller, "vocal_check_this_out.wav");
    assert_eq!(shot.warp, None);
    // A count-in and an FX sound also keep it. Before phase 73 they got
    // 163.33 and 114.29 BPM and played slow.
    assert_eq!(
        import_demo(&mut controller, "vocal_count_in.wav").warp,
        None
    );
    assert_eq!(import_demo(&mut controller, "fx_alien_shot.wav").warp, None);
    // The setting "Warp new loops" is off.
    controller.set_warp_new_loops(false);
    assert_eq!(
        import_demo(&mut controller, "beat_funky_120.wav").warp,
        None
    );
}

#[test]
fn turn_warp_on_uses_the_tempo_of_the_audio() {
    let mut controller = offline_controller();
    controller.set_warp_new_loops(false);
    controller.set_tempo(140.0);
    import_demo(&mut controller, "drums_main_120.wav");
    let clip = controller.project.tracks()[0].clips[0].id;
    // Not the project tempo: the loop then plays at 120 BPM marked as 140 BPM.
    assert_eq!(controller.turn_warp_on(clip), Ok(120.0));
    let warped = warped_loop(&mut controller);
    controller.set_warp(warped, None).unwrap();
    // A clip with no tempo in its name and no clear beat gets the length
    // rule: 2 s is 4 beats at 120 BPM, nearer to 140 BPM than 8 beats at 240.
    // Before phase 73 it got the project tempo and played as before.
    assert_eq!(controller.turn_warp_on(warped), Ok(120.0));
    assert!(
        controller
            .notices
            .last()
            .unwrap()
            .text
            .contains("1 bar at 120.0 BPM")
    );
}

#[test]
fn warp_on_a_pad_with_no_beat_gives_two_bars_at_the_project_tempo() {
    let mut controller = offline_controller();
    controller.set_tempo(128.0);
    // A pad of 3.75 s: 2 bars at 128 BPM.
    let frames = 180_000;
    let buffer = AudioBuffer::new(48_000, vec![vec![0.1; frames as usize]]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: sounder_model::ClipParams::full(frames, 0.0, 48_000.0),
    };
    let track = controller.project.add_audio_track("pad", None, clip);
    let id = controller.project.track(track).unwrap().clips[0].id;
    assert_eq!(controller.turn_warp_on(id), Ok(128.0));
    assert!(
        controller
            .notices
            .last()
            .unwrap()
            .text
            .contains("2 bars at 128.0 BPM")
    );
    let scene = controller.project.add_scene("A");
    let pad = AudioBuffer::new(48_000, vec![vec![0.1; frames as usize]]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(pad)),
        sample_rate: 48_000,
        params: sounder_model::ClipParams::full(frames, 0.0, 48_000.0),
    };
    let slot = sounder_model::SlotModel::new("pad", None, SlotClip::Audio(clip.into()));
    controller
        .project
        .set_slot(track, scene, Some(slot))
        .unwrap();
    assert_eq!(controller.turn_slot_warp_on(track, scene), Ok(128.0));
}

#[test]
fn a_clip_that_streams_from_disk_gets_warp() {
    let mut controller = offline_controller();
    // Each file streams: the demo loop is 8 s long.
    controller.importer.set_stream_threshold(1.0);
    let drums = import_demo(&mut controller, "drums_main_120.wav");
    assert!(matches!(drums.clip.source, ClipSource::Stream(_)));
    // The tempo of the name. Before phase 73 a streamed clip got no warp.
    assert_eq!(drums.warp, Some(120.0));
    let clip = controller.project.tracks().last().unwrap().clips[0].id;
    // Before phase 73: "Warp needs a clip in memory."
    assert_eq!(controller.set_warp(clip, Some(96.0)), Ok(()));
    assert_eq!(controller.set_warp(clip, None), Ok(()));
    assert_eq!(controller.turn_warp_on(clip), Ok(120.0));
    // The engine stretches it in real time: no render waits.
    assert_eq!(controller.warp_renders_pending(), 0);
}

#[test]
fn warp_of_a_bpm_drag_is_one_undo_step() {
    let mut controller = offline_controller();
    let clip = warped_loop(&mut controller);
    // "Warp on" is its own step (D75). The first tempo change of the drag
    // is the next undo step, the drag merges into it.
    let steps = controller.history.len();
    for step in 1..=20 {
        controller
            .set_warp(clip, Some(120.0 + f64::from(step) * 0.1))
            .unwrap();
    }
    // Before phase 73 each change was one step: 20 steps.
    assert_eq!(controller.history.len(), steps + 1);
    assert_eq!(audio_of(&controller, clip).warp, Some(122.0));
}

/// "W" on several clips is one undo step and one notice.
#[test]
fn warp_of_six_clips_is_one_undo_step_and_one_notice() {
    let mut controller = offline_controller();
    let ids: Vec<ClipId> = (0..6).map(|_| warped_loop(&mut controller)).collect();
    let (steps, notices) = (controller.history.len(), controller.notices.len());
    controller.set_clips_warp(&ids, false).unwrap();
    assert!(
        ids.iter()
            .all(|id| audio_of(&controller, *id).warp.is_none())
    );
    assert_eq!(controller.history.len(), steps + 1);
    assert_eq!(controller.notices.len(), notices + 1);
    controller.set_clips_warp(&ids, true).unwrap();
    assert!(
        ids.iter()
            .all(|id| audio_of(&controller, *id).warp.is_some())
    );
    assert_eq!(controller.history.len(), steps + 2);
    assert_eq!(controller.notices.len(), notices + 2);
}

/// D75: "Warp off" after a BPM drag is its own undo step.
#[test]
fn warp_off_after_a_bpm_drag_is_its_own_undo_step() {
    let mut controller = offline_controller();
    let clip = warped_loop(&mut controller);
    controller.set_warp(clip, Some(121.0)).unwrap();
    controller.set_warp(clip, None).unwrap();
    controller.undo().unwrap();
    assert_eq!(audio_of(&controller, clip).warp, Some(121.0));
}

/// D80: a new loop length keeps the loop offset.
#[test]
fn a_new_loop_length_keeps_the_loop_offset() {
    let mut controller = offline_controller();
    let clip = warped_loop(&mut controller);
    controller.set_clip_loop(clip, Some(3_840.0)).unwrap();
    controller
        .edit_clip(clip, "offset", |clip, _| {
            if let TimelineContent::Audio(audio) = &mut clip.content {
                audio.clip.params.loop_offset = 1_000;
            }
        })
        .unwrap();
    controller.set_clip_loop(clip, Some(7_680.0)).unwrap();
    assert_eq!(audio_of(&controller, clip).clip.params.loop_offset, 1_000);
    controller.set_clip_loop(clip, None).unwrap();
    assert_eq!(audio_of(&controller, clip).clip.params.loop_offset, 0);
}

/// D79: a fade of a slot clip keeps its finished render.
#[test]
fn a_fade_of_a_slot_clip_keeps_its_render() {
    let mut controller = offline_controller();
    let track = slot_loop(&mut controller);
    controller.set_slot_warp(track, 0, Some(120.0)).unwrap();
    controller.set_tempo(100.0);
    wait_for_warp(&mut controller);
    assert!(slot_audio_of(&controller, track).stretched.is_some());
    controller.set_slot_fades(track, 0, 10.0, 20.0).unwrap();
    assert!(slot_audio_of(&controller, track).stretched.is_some());
}

/// D78: transpose and reverse of a slot clip that streams from disk are refused.
#[test]
fn transpose_of_a_streamed_slot_clip_is_refused() {
    let mut controller = offline_controller();
    let track = slot_loop(&mut controller);
    if let Some(slot) = controller.project.slot_mut(track, 0)
        && let SlotClip::Audio(audio) = &mut slot.clip
    {
        audio.clip.source = ClipSource::Stream(Arc::new(sounder_core::stream::StreamCache::new(
            1, 96_000, 1,
        )));
    }
    assert!(controller.set_slot_transpose(track, 0, 3.0).is_err());
    assert!(controller.set_slot_reverse(track, 0, true).is_err());
}

#[test]
fn a_drag_of_the_tempo_renders_the_last_tempo() {
    let mut controller = offline_controller();
    let clip = warped_loop(&mut controller);
    wait_for_warp(&mut controller);
    let before = controller.timeline.warp.finished();
    // A drag of the tempo field: one tempo change for each frame.
    for step in 1..=20 {
        controller.set_tempo(120.0 + f64::from(step));
    }
    assert!(controller.timeline.warp.queue().is_holding());
    wait_for_warp(&mut controller);
    // The first change can start a render at once, then the queue holds
    // the jobs until the drag ends.
    let renders = controller.timeline.warp.finished() - before;
    assert!((1..=2).contains(&renders), "{renders} renders");
    let (_, clip) = controller.project.clip(clip).unwrap();
    let TimelineContent::Audio(audio) = &clip.content else {
        panic!("an audio clip");
    };
    assert_eq!(audio.playback_tempo(), Some(140.0));
}

fn audio_of(controller: &Controller, id: ClipId) -> AudioTimelineClip {
    let (_, clip) = controller.project.clip(id).unwrap();
    let TimelineContent::Audio(audio) = &clip.content else {
        panic!("an audio clip");
    };
    audio.clone()
}

#[test]
fn a_moved_warped_clip_renders_for_its_new_tempo() {
    let mut controller = offline_controller();
    // 90 BPM from bar 3.
    controller
        .add_tempo_point(2.0 * 3_840.0, 90.0, false)
        .unwrap();
    let clip = warped_loop(&mut controller);
    wait_for_warp(&mut controller);
    // Bar 5 is in the part at 90 BPM.
    controller.move_clip(clip, 4.0 * 3_840.0, None).unwrap();
    let audio = audio_of(&controller, clip);
    let tempo = controller.clip_tempo(&audio, 4.0 * 3_840.0);
    assert_eq!(tempo.start, 90.0);
    assert_eq!(controller.warp_renders_pending(), 1);
    wait_for_warp(&mut controller);
    assert!(audio_of(&controller, clip).is_rendered(&tempo));
}

#[test]
fn a_duplicated_clip_renders_for_its_new_tempo() {
    let mut controller = offline_controller();
    controller
        .add_tempo_point(2.0 * 3_840.0, 90.0, false)
        .unwrap();
    let clip = warped_loop(&mut controller);
    // Two bars at 120 BPM: the copy starts in the part at 90 BPM.
    controller.set_clip_loop(clip, Some(2.0 * 3_840.0)).unwrap();
    wait_for_warp(&mut controller);
    let copy = controller.duplicate_clip(clip).unwrap();
    let audio = audio_of(&controller, copy);
    let start = controller.project.clip(copy).unwrap().1.start();
    let tempo = controller.clip_tempo(&audio, start);
    assert_eq!(tempo.start, 90.0);
    assert_eq!(controller.warp_renders_pending(), 1);
    wait_for_warp(&mut controller);
    assert!(audio_of(&controller, copy).is_rendered(&tempo));
}

#[test]
fn a_render_that_panics_leaves_no_pending_render() {
    let mut controller = offline_controller();
    let (tx, rx) = mpsc::channel();
    let queue = WarpQueue::with_render(tx, |_| panic!("a defect in the render"));
    controller.timeline.warp = WarpRenders::with_queue(queue, rx);
    let notices = controller.notices.len();
    let clip = warped_loop(&mut controller);
    assert_eq!(controller.warp_renders_pending(), 1);
    assert!(!controller.render_failed(ClipRef::Timeline(clip)));
    // Before phase 74 no result came: the render stayed pending for ever.
    wait_for_warp(&mut controller);
    assert_eq!(controller.warp_renders_pending(), 0);
    assert_eq!(controller.notices.len(), notices + 1);
    // D77: the window tells "render failed", not "render in progress".
    assert!(controller.render_failed(ClipRef::Timeline(clip)));
    // The clip does not ask again for the same render, and no second notice comes.
    controller.refresh_warp();
    assert_eq!(controller.warp_renders_pending(), 0);
    assert_eq!(controller.notices.len(), notices + 1);
}

#[test]
fn a_waiting_render_takes_the_priority_of_a_clip_that_starts_to_play() {
    let mut controller = offline_controller();
    let clip = warped_loop(&mut controller);
    wait_for_warp(&mut controller);
    // Hold the queue (a drag of the tempo), with the play position after the clip.
    controller.settings.position = 8.0 * 3_840.0;
    controller.set_tempo(121.0);
    controller.set_tempo(122.0);
    let target = WarpTarget::Clip(clip);
    assert_eq!(
        controller.timeline.warp.queue().waiting_priority(target),
        Some(TIMELINE)
    );
    // The user plays the clip: its waiting render must come first.
    controller.settings.position = 0.0;
    controller.refresh_warp();
    assert_eq!(
        controller.timeline.warp.queue().waiting_priority(target),
        Some(PLAYING)
    );
    // The status bar tells the renders of the playing clips apart. The
    // render for 121 BPM can still run: it counts for the playing clip too.
    let playing = controller.warp_renders_playing();
    assert!((1..=controller.warp_renders_pending()).contains(&playing));
}

#[test]
fn one_typed_tempo_value_renders_at_once() {
    let mut controller = offline_controller();
    warped_loop(&mut controller);
    wait_for_warp(&mut controller);
    controller.set_tempo(140.0);
    assert!(!controller.timeline.warp.queue().is_holding());
    assert_eq!(controller.warp_renders_pending(), 1);
}

#[test]
fn the_clips_that_play_render_first() {
    let mut controller = offline_controller();
    let later = warped_loop(&mut controller);
    let now = warped_loop(&mut controller);
    // The clip `later` starts at bar 9, the play position is in `now`.
    controller
        .project
        .change_clip(later, |clip| clip.set_start(3_840.0 * 8.0));
    controller.settings.position = 960.0;
    let track = controller.project.tracks()[0].id;
    controller.project.add_scene("one");
    let mut slot_clip = controller.project.clip(now).unwrap().1.clone();
    let TimelineContent::Audio(audio) = &mut slot_clip.content else {
        panic!("an audio clip");
    };
    audio.stretched = None;
    let slot =
        sounder_model::SlotModel::new("loop", None, sounder_model::SlotClip::Audio(audio.clone()));
    controller.project.set_slot(track, 0, Some(slot)).unwrap();
    controller.settings.tempo = 140.0;
    let jobs: Vec<(u8, WarpTarget)> = controller
        .warp_jobs()
        .into_iter()
        .map(|job| (job.0, job.1))
        .collect();
    assert!(jobs.contains(&(PLAYING, WarpTarget::Clip(now))), "{jobs:?}");
    assert!(
        jobs.contains(&(TIMELINE, WarpTarget::Clip(later))),
        "{jobs:?}"
    );
    assert!(
        jobs.contains(&(SLOT, WarpTarget::Slot(track, 0))),
        "{jobs:?}"
    );
}

#[test]
fn a_tempo_drag_is_one_undo_step() {
    let mut controller = offline_controller();
    let start = controller.history_depth();
    // A drag of the tempo field: one tempo change for each frame.
    for step in 1..=20 {
        controller.set_tempo(120.0 + f64::from(step));
    }
    assert_eq!(controller.history_depth(), start + 1);
    assert_eq!(controller.undo_label(), Some("Tempo"));
    controller.undo().unwrap();
    assert_eq!(controller.settings().tempo, 120.0);
    controller.redo().unwrap();
    assert_eq!(controller.settings().tempo, 140.0);
    // The same tempo again makes no step.
    controller.set_tempo(140.0);
    assert_eq!(controller.history_depth(), start + 1);
}

#[test]
fn signature_and_loop_are_in_the_undo_history_and_other_undos_keep_them() {
    let mut controller = offline_controller();
    let signature = sounder_core::time::TimeSignature::new(3, 4).unwrap();
    controller.set_signature(signature);
    controller.set_loop_bars(2, 4).unwrap();
    controller.set_tempo(90.0);
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    // The undo of the new track keeps the transport.
    controller.undo().unwrap();
    assert!(controller.project().track(track).is_none());
    assert_eq!(controller.settings().tempo, 90.0);
    controller.undo().unwrap();
    assert_eq!(controller.settings().tempo, 120.0);
    let loop_start = controller.settings().loop_range.start();
    controller.undo().unwrap();
    assert_ne!(controller.settings().loop_range.start(), loop_start);
    controller.undo().unwrap();
    assert_eq!(
        controller.settings().time_signature,
        sounder_core::time::TimeSignature::default()
    );
    // The external clock and a project load make no undo step.
    let depth = controller.history_depth();
    controller.apply_tempo(100.0);
    assert_eq!(controller.history_depth(), depth);
}

/// Put a loop of 2 s in memory into slot 1 of a new audio track. Give the track.
fn slot_loop(controller: &mut Controller) -> TrackId {
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    controller.add_scene("1");
    let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 96_000]]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: sounder_model::ClipParams {
            looped: true,
            ..sounder_model::ClipParams::full(96_000, 0.0, 48_000.0)
        },
    };
    let slot = sounder_model::SlotModel::new("loop", None, SlotClip::Audio(clip.into()));
    controller.project.set_slot(track, 0, Some(slot)).unwrap();
    track
}

fn slot_audio_of(controller: &Controller, track: TrackId) -> AudioTimelineClip {
    controller
        .project
        .slot(track, 0)
        .and_then(|s| s.clip.audio())
        .cloned()
        .expect("an audio slot")
}

/// Phase 233: "Record to the arrangement" writes each repeat of a clip at its place.
#[test]
fn the_session_recording_keeps_the_repeats_in_the_line() {
    let mut controller = offline_controller();
    let track = slot_loop(&mut controller);
    controller.set_scene_bars(0, Some(4)).unwrap();
    let repeat = sounder_model::ClipRepeat::Times(2);
    let slot = controller.project.slot_mut(track, 0).unwrap();
    slot.set_repeat(repeat);
    // 1.3 bars: a start on each second bar.
    let SlotClip::Audio(audio) = &mut slot.clip else {
        panic!("an audio clip");
    };
    let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 124_800]]);
    audio.clip.source = ClipSource::Memory(Arc::new(buffer));
    audio.clip.params.source_end = 124_800;
    let capture = Capture {
        slot: 0,
        since: 0.0,
        start: 3_840.0,
    };
    controller.capture_clip(track, capture, 5.0 * 3_840.0);
    let clips = &controller.project.track(track).unwrap().clips;
    let bars =
        |clip: &TimelineClip| [clip.start(), clip.end(120.0)].map(|t| (t / 384.0).round() / 10.0);
    let clips: Vec<_> = clips.iter().map(bars).collect();
    assert_eq!(clips, [[1.0, 1.3], [2.0, 3.3], [4.0, 5.0]]);
}

#[test]
fn a_warped_slot_clip_renders_for_the_tempo() {
    let mut controller = offline_controller();
    let track = slot_loop(&mut controller);
    controller.set_slot_warp(track, 0, Some(120.0)).unwrap();
    wait_for_warp(&mut controller);
    let audio = slot_audio_of(&controller, track);
    assert_eq!(audio.playback_tempo(), Some(120.0));
    assert_eq!(audio.playback().source.frames(), 96_000);
    controller.set_tempo(140.0);
    wait_for_warp(&mut controller);
    let audio = slot_audio_of(&controller, track);
    assert_eq!(audio.playback_tempo(), Some(140.0));
    // One bar at 140 BPM: 6/7 of the frames.
    let frames = audio.playback().source.frames();
    assert!(frames.abs_diff(82_286) <= 2, "{frames}");
    // Warp off and undo.
    controller.set_slot_warp(track, 0, None).unwrap();
    assert_eq!(slot_audio_of(&controller, track).warp, None);
    controller.undo().unwrap();
    assert_eq!(slot_audio_of(&controller, track).warp, Some(120.0));
    assert!(controller.set_slot_warp(track, 0, Some(5.0)).is_err());
}

/// Phase 83: slots with the same loop share one render, so a big
/// project keeps one copy of the audio for each tempo.
#[test]
fn slots_with_the_same_loop_share_one_render() {
    let mut controller = offline_controller();
    let track = slot_loop(&mut controller);
    controller.add_scene("2");
    controller.add_scene("3");
    let slot = controller.project.slot(track, 0).cloned();
    for scene in 1..3 {
        controller
            .project
            .set_slot(track, scene, slot.clone())
            .unwrap();
    }
    for scene in 0..3 {
        controller.set_slot_warp(track, scene, Some(120.0)).unwrap();
    }
    wait_for_warp(&mut controller);
    let before = controller.timeline.warp.finished();
    controller.set_tempo(140.0);
    wait_for_warp(&mut controller);
    assert_eq!(
        controller.timeline.warp.finished() - before,
        1,
        "one render for three slots"
    );
    let renders: Vec<_> = (0..3)
        .map(|scene| {
            let audio = controller
                .project
                .slot(track, scene)
                .and_then(|s| s.clip.audio())
                .cloned()
                .unwrap();
            assert_eq!(audio.playback_tempo(), Some(140.0));
            audio.playback().source.clone()
        })
        .collect();
    assert!(renders.iter().all(|r| r.same_data(&renders[0])));
}

#[test]
fn the_sound_settings_of_a_slot_clip_change_in_one_undo_step_each() {
    let mut controller = offline_controller();
    let track = slot_loop(&mut controller);
    controller.set_slot_transpose(track, 0, 3.4).unwrap();
    controller.set_slot_reverse(track, 0, true).unwrap();
    controller.set_slot_fades(track, 0, 10.0, 20.0).unwrap();
    let audio = slot_audio_of(&controller, track);
    assert_eq!(audio.transpose, 3.0);
    assert!(audio.clip.params.reverse);
    assert_eq!(
        (audio.clip.params.fade_in, audio.clip.params.fade_out),
        (480, 960)
    );
    controller.undo().unwrap();
    controller.undo().unwrap();
    let audio = slot_audio_of(&controller, track);
    assert_eq!(audio.transpose, 3.0);
    assert!(!audio.clip.params.reverse);
    // Two seconds of audio: one bar at 120 BPM, two bars at 240 BPM.
    let bpm = controller
        .set_warp_bars(ClipRef::Slot(track, 0), 2.0)
        .unwrap();
    assert_eq!(bpm, 240.0);
    assert_eq!(slot_audio_of(&controller, track).warp, Some(240.0));
}

#[test]
fn a_loop_in_a_slot_gets_warp() {
    use sounder_core::warp::WarpMode;
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    controller.add_scene("1");
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums_main_120.wav");
    let kind = ImportKind::Slot {
        track,
        scene: 0,
        looped: true,
    };
    controller.importer.start(path, kind, 48_000);
    let start = Instant::now();
    let done = loop {
        if let Some(done) = controller.importer.poll() {
            break done;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the import hangs"
        );
        thread::sleep(Duration::from_millis(5));
    };
    controller.handle_import(done);
    let audio = slot_audio_of(&controller, track);
    assert_eq!(
        (audio.warp, audio.warp_mode),
        (Some(120.0), WarpMode::Beats)
    );
    // The session clip length comes from the warp map: 4 bars at any tempo.
    controller.set_tempo(100.0);
    assert!((audio.content_ticks(100.0) - 4.0 * 3_840.0).abs() < 1.0);
}

/// Give the start, the skipped ticks and the length in ticks of each
/// placement, at one tick per second.    /// Give the start, the skipped ticks and the length in ticks of each
/// placement, at one tick per second.
fn parts(take: Take, loop_on: bool, punch: (bool, bool)) -> Vec<(f64, f64, f64)> {
    take_placements(take, (1_920.0, 3_840.0), loop_on, punch, 1.0)
        .iter()
        .map(|p| (p.start, p.skip_seconds, p.max_seconds.unwrap()))
        .collect()
}

#[test]
fn recording_without_loop_is_one_take_after_the_count_in() {
    let take = Take {
        tick: -960.0,
        length: 4_800.0,
        record_start: 0.0,
    };
    assert_eq!(parts(take, false, (false, false)), [(0.0, 960.0, 3_840.0)]);
    // Punch in and out keep the loop range.
    assert_eq!(
        parts(take, false, (true, true)),
        [(1_920.0, 2_880.0, 1_920.0)]
    );
}

#[test]
fn loop_recording_gives_one_take_for_each_pass() {
    let take = Take {
        tick: 960.0,
        length: 960.0 + 1_920.0 * 2.0 + 480.0,
        record_start: 960.0,
    };
    assert_eq!(
        parts(take, true, (false, false)),
        [
            (960.0, 0.0, 2_880.0),
            (1_920.0, 2_880.0, 1_920.0),
            (1_920.0, 4_800.0, 480.0),
        ]
    );
    // Punch in cuts the first pass to the loop start.
    assert_eq!(
        parts(take, true, (true, false))[0],
        (1_920.0, 960.0, 1_920.0)
    );
}

/// A block of 512 frames at 48 kHz and 120 BPM (25 samples per tick).
fn block(time_ms: u64, start: f64, playing: bool) -> BlockStatus {
    BlockStatus {
        peak: 0.0,
        playing,
        position: start + 512.0 / 25.0,
        limiter_gain: 1.0,
        start_position: start,
        time: time_ms * 1_000_000,
        samples_per_tick: 25.0,
        ..BlockStatus::default()
    }
}

#[test]
fn legato_session_clip_keeps_its_content_position_in_arrangement() {
    use sounder_model::{MidiClip, SlotModel};

    let mut controller = super::super::offline_controller();
    let track = controller
        .add_track(super::super::NewTrack::Midi(None), None)
        .unwrap();
    controller.add_scene("");
    controller.add_scene("");
    for (scene, name) in [(0, "a"), (1, "b")] {
        let clip = Arc::new(MidiClip::new(Vec::new(), 3_840.0 * 4.0, true));
        let slot = SlotModel::new(name, None, SlotClip::Midi(clip));
        controller
            .project
            .set_slot(track, scene, Some(slot))
            .unwrap();
    }
    controller.timeline.recording = true;
    let lane = |playing, since, changed_at| LaneStatus {
        playing: Some(playing),
        queued: None,
        arrangement: false,
        recording: None,
        since,
        changed_at,
        ..LaneStatus::default()
    };
    controller.capture_session(track, &lane(0, 0.0, 0.0));
    // A legato launch of "b" at bar 2 keeps the launch position 0.
    controller.capture_session(track, &lane(1, 0.0, 3_840.0));
    controller.settings.position = 7_680.0;
    controller.end_arrangement_recording();

    let clips = &controller.project().track(track).unwrap().clips;
    let parts: Vec<_> = clips
        .iter()
        .map(|clip| match &clip.content {
            TimelineContent::Midi(midi) => {
                (clip.name.clone(), midi.start, midi.length, midi.offset)
            }
            TimelineContent::Audio(_) => unreachable!("a MIDI track"),
        })
        .collect();
    assert_eq!(
        parts,
        [
            ("a".to_owned(), 0.0, 3_840.0, 0.0),
            ("b".to_owned(), 3_840.0, 3_840.0, 3_840.0)
        ]
    );
}

#[test]
fn session_record_copies_clip_envelopes_for_each_pass() {
    use sounder_model::{
        AutomationLane, AutomationPoint, AutomationTarget, Envelope, MidiClip, SlotModel,
    };

    let mut controller = super::super::offline_controller();
    let track = controller
        .add_track(super::super::NewTrack::Midi(None), None)
        .unwrap();
    controller.add_scene("");
    let clip = Arc::new(MidiClip::new(Vec::new(), 960.0, true));
    let mut slot = SlotModel::new("a", None, SlotClip::Midi(clip));
    let mut lane = AutomationLane::new(AutomationTarget::Pan);
    lane.envelope = Envelope::new(vec![
        AutomationPoint::new(0.0, -1.0),
        AutomationPoint::new(480.0, 1.0),
    ]);
    slot.envelopes.push(lane);
    controller.project.set_slot(track, 0, Some(slot)).unwrap();
    controller.timeline.recording = true;
    let status = LaneStatus {
        playing: Some(0),
        queued: None,
        arrangement: false,
        recording: None,
        since: 3_840.0,
        changed_at: 3_840.0,
        ..LaneStatus::default()
    };
    controller.capture_session(track, &status);
    controller.settings.position = 3_840.0 + 1_920.0;
    controller.end_arrangement_recording();

    // The curve stays in the clip, one time for each pass.
    let lanes = &controller.project().track(track).unwrap().clips[0].envelopes;
    let ticks: Vec<f64> = lanes[0].envelope.points().iter().map(|p| p.tick).collect();
    assert_eq!(ticks, [0.0, 480.0, 959.0, 960.0, 1_440.0]);
}

#[test]
fn audible_tick_uses_latency_and_block_position() {
    let timings: VecDeque<BlockStatus> = [block(0, 0.0, true), block(10, 1_000.0, true)].into();
    // 20 ms latency: block 2 is audible from 30 ms. At 40 ms, 10 ms (480
    // frames, 19.2 ticks) of block 2 played.
    let tick = tick_at(&timings, 20_000_000, 48_000, 40_000_000).unwrap();
    assert!((tick - 1_019.2).abs() < 1e-9, "tick {tick}");
    // At 25 ms, 5 ms (240 frames, 9.6 ticks) of block 1 played.
    let tick = tick_at(&timings, 20_000_000, 48_000, 25_000_000).unwrap();
    assert!((tick - 9.6).abs() < 1e-9, "tick {tick}");
}

#[test]
fn audible_tick_before_the_first_block_extrapolates() {
    let timings: VecDeque<BlockStatus> = [block(0, 0.0, false), block(10, 0.0, true)].into();
    // 5 ms before the first playing block: a negative position, which the import cuts away.
    let tick = tick_at(&timings, 0, 48_000, 5_000_000).unwrap();
    assert!((tick + 9.6).abs() < 1e-9, "tick {tick}");
    assert!(tick_at(&VecDeque::new(), 0, 48_000, 0).is_none());
}

#[test]
fn take_names_differ_by_number() {
    assert_ne!(take_name(1, "a"), take_name(2, "a"));
    assert!(take_name(3, "Vox 1").ends_with("-3-Vox_1.wav"));
}

#[test]
fn an_audio_copy_has_the_fades_of_its_clip() {
    let mut controller = offline_controller();
    import_demo(&mut controller, "vocal_count_in.wav");
    let id = controller.project.tracks().last().unwrap().clips[0].id;
    let clip = controller.project.clips_mut().find(|c| c.id == id).unwrap();
    if let TimelineContent::Audio(audio) = &mut clip.content {
        (audio.clip.params.fade_in, audio.clip.params.fade_out) = (100, 200);
    }
    let copy = controller.copy_clips_by(&[id], 3_840.0, 0).unwrap()[0];
    let params = |id| match &controller.project.clip(id).unwrap().1.content {
        TimelineContent::Audio(audio) => audio.clip.params,
        TimelineContent::Midi(_) => panic!("an audio clip"),
    };
    let mut expected = params(id);
    expected.start += 3_840.0;
    assert_eq!(params(copy), expected);
    assert_eq!((params(copy).fade_in, params(copy).fade_out), (100, 200));
}
