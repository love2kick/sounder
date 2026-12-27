use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::time::{TempoMap, TimeSignature};
use sounder_model::{
    ClipLaunch, ClipModel, ClipParams, ClipSource, FollowAction, FollowKind, LaunchMode, Project,
    Quantization, SlotModel,
};

use super::*;
use crate::transport::{LoopRange, Transport};

/// At 48 kHz and 120 BPM, one tick is 25 samples and one bar is 96000 samples.
const RATE: u32 = 48_000;
const BAR: usize = 96_000;
const BAR_TICKS: f64 = 3_840.0;

/// A slot with `frames` frames of `value`, without fades.
fn slot(value: f32, frames: usize, looped: bool, mode: LaunchMode) -> SlotModel {
    slot_with(vec![value; frames], looped, mode)
}

fn slot_with(samples: Vec<f32>, looped: bool, mode: LaunchMode) -> SlotModel {
    let frames = samples.len() as u64;
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![samples]));
    SlotModel {
        color: None,
        name: "clip".into(),
        file: None,
        clip: SlotClip::Audio(
            ClipModel {
                source: ClipSource::Memory(buffer),
                sample_rate: RATE,
                params: ClipParams {
                    looped,
                    fade_in: 0,
                    fade_out: 0,
                    ..ClipParams::full(frames, 0.0, RATE as f32)
                },
            }
            .into(),
        ),
        mode,
        envelopes: Vec::new(),
        launch: ClipLaunch::default(),
        line: None,
    }
}

/// A slot with a looped MIDI clip of one bar: note 60 at tick 0, 100 ticks long.
fn midi_slot() -> SlotModel {
    let note = sounder_model::Note {
        start: 0.0,
        length: 100.0,
        pitch: 60,
        velocity: 90,
        chance: sounder_model::FULL_CHANCE,
        ..Default::default()
    };
    SlotModel {
        color: None,
        name: "midi".into(),
        file: None,
        clip: SlotClip::Midi(Arc::new(sounder_model::MidiClip::new(
            vec![note],
            BAR_TICKS,
            true,
        ))),
        mode: LaunchMode::Trigger,
        envelopes: Vec::new(),
        launch: ClipLaunch::default(),
        line: None,
    }
}

use sounder_core::midi::MidiEvent;

impl SessionLane {
    /// Do one frame as the graph does it.
    fn process(
        &mut self,
        transport: &TransportFrame,
        grid: (Option<f64>, f64),
        signature: TimeSignature,
        notes: &mut NoteBuffer,
    ) -> (f32, f32) {
        self.advance(transport, grid, signature);
        self.mix(transport, notes)
    }
}

/// Run `samples` samples. Give the note events with their sample numbers.
fn run_notes(
    lane: &mut SessionLane,
    t: &mut Transport,
    samples: usize,
    grid: Option<f64>,
) -> Vec<(usize, u8, u8)> {
    let mut events = Vec::new();
    for n in 0..samples {
        let mut notes = NoteBuffer::default();
        lane.process(
            &frame_of(t),
            (grid, 0.0),
            TimeSignature::default(),
            &mut notes,
        );
        events.extend(notes.events().iter().filter_map(|e| match *e {
            MidiEvent::NoteOn { pitch, velocity } => Some((n, pitch, velocity)),
            MidiEvent::NoteOff { pitch, .. } => Some((n, pitch, 0)),
            MidiEvent::Control { .. } => None,
        }));
        t.step();
    }
    events
}

fn lane(slots: Vec<Option<SlotModel>>) -> SessionLane {
    let mut project = Project::new();
    for _ in &slots {
        project.add_scene("scene");
    }
    let track = project.add_track("t");
    for (scene, slot) in slots.into_iter().enumerate() {
        project.set_slot(track, scene, slot).unwrap();
    }
    SessionLane::new(project.track(track).unwrap(), RATE)
}

fn transport() -> Transport {
    Transport::new(
        TempoMap::new(f64::from(RATE), 120.0),
        TimeSignature::default(),
        LoopRange::new(0.0, BAR_TICKS * 4.0).unwrap(),
        false,
    )
}

fn frame_of(t: &Transport) -> TransportFrame {
    TransportFrame {
        playing: t.is_playing(),
        position: t.position(),
        generation: t.generation(),
        samples_per_tick: t.samples_per_tick(),
        loop_start: t.active_loop_start(),
        read_ahead: 0.0,
        tempo_generation: 0,
    }
}

/// Run `samples` samples. Give the left channel.
fn run(lane: &mut SessionLane, t: &mut Transport, samples: usize, grid: Option<f64>) -> Vec<f32> {
    (0..samples)
        .map(|_| {
            let out = lane.process(
                &frame_of(t),
                (grid, 0.0),
                TimeSignature::default(),
                &mut NoteBuffer::default(),
            );
            t.step();
            out.0
        })
        .collect()
}

fn first_sound(samples: &[f32]) -> Option<usize> {
    samples.iter().position(|&s| s != 0.0)
}

/// A looped slot of one bar at 120 BPM with warp on: a ramp from 0 to 1.
/// Its render for 120 BPM is the audio itself.
fn warped_ramp_slot() -> SlotModel {
    let samples: Vec<f32> = (0..BAR).map(|n| n as f32 / BAR as f32).collect();
    let mut slot = slot_with(samples, true, LaunchMode::Trigger);
    let SlotClip::Audio(audio) = &mut slot.clip else {
        unreachable!()
    };
    audio.warp = Some(120.0);
    let tempo = sounder_model::ClipTempo::constant(120.0);
    audio.stretched = Some(sounder_model::Stretched {
        key: audio.render_key_for(&tempo),
        tempo,
        source: audio.clip.source.clone(),
    });
    slot
}

#[test]
fn warped_slot_clip_follows_the_tempo_before_the_render() {
    let mut lane = lane(vec![Some(warped_ramp_slot())]);
    let mut t = transport();
    t.set_tempo(140.0);
    t.play();
    lane.press(0, true);
    let out = run(&mut lane, &mut t, 24_000, None);
    let start = first_sound(&out).unwrap_or(0).saturating_sub(1);
    // At 140 BPM the render of 120 BPM stretches to 6/7 of its length: the
    // grains read near the grid (7/6 frames for each sample) and keep the pitch.
    let read = f64::from(out[start + 12_000]) * BAR as f64;
    assert!((read - 14_000.0).abs() < 600.0, "read frame {read}");
    // The length for the follow actions is one bar in ticks at any tempo.
    let length = lane.slot_length(0, t.samples_per_tick()).unwrap();
    assert!((length - BAR_TICKS).abs() < 0.5, "{length}");
}

#[test]
fn a_new_render_of_a_playing_slot_clip_continues_at_the_same_place() {
    let base = warped_ramp_slot();
    let mut old = lane(vec![Some(base.clone())]);
    let mut t = transport();
    t.set_tempo(140.0);
    t.play();
    old.press(0, true);
    run(&mut old, &mut t, 12_000, None);
    // The render for 140 BPM: 6/7 of the frames, the same ramp.
    let frames = BAR * 6 / 7;
    let samples: Vec<f32> = (0..frames).map(|n| n as f32 / frames as f32).collect();
    let mut slot = base;
    let SlotClip::Audio(audio) = &mut slot.clip else {
        unreachable!()
    };
    let tempo = sounder_model::ClipTempo::constant(140.0);
    audio.stretched = Some(sounder_model::Stretched {
        key: audio.render_key_for(&tempo),
        tempo,
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(RATE, vec![samples]))),
    });
    let mut new = lane(vec![Some(slot)]);
    assert!(new.take_state_from(&old, None, std::iter::empty()));
    assert_eq!(new.status().playing, Some(0));
    let out = run(&mut new, &mut t, 1_000, None);
    // The ramp continues near 14000 / 96000 after the fade in of 4 ms.
    let phase = f64::from(*out.last().unwrap());
    let expected = (12_000.0 + 1_000.0) * 7.0 / 6.0 / BAR as f64;
    assert!((phase - expected).abs() < 0.002, "{phase} {expected}");
}

#[test]
fn launch_starts_at_next_bar_exactly() {
    let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.press(0, false);
    assert_eq!(lane.status().queued, Some(Queued::Launch(0)));
    let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    // The run started at sample 1000. The next bar is sample 96000.
    assert_eq!(first_sound(&out), Some(BAR - 1_000));
    assert_eq!(lane.status().playing, Some(0));
    assert_eq!(lane.status().queued, None);
    assert_eq!(out[out.len() - 1], 0.5);
}

#[test]
fn status_gives_launch_and_stop_positions() {
    let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.press(0, false);
    run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    assert_eq!(lane.status().since, BAR_TICKS);
    assert_eq!(lane.status().changed_at, BAR_TICKS);
    lane.stop(false);
    run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    assert_eq!(lane.status().playing, None);
    assert_eq!(lane.status().changed_at, BAR_TICKS * 2.0);
}

#[test]
fn session_clip_plays_on_over_loop_wrap() {
    let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.set_loop_enabled(true);
    t.locate(BAR_TICKS);
    t.play();
    run(&mut lane, &mut t, 100, Some(BAR_TICKS));
    lane.press(0, false);
    // The clip starts at bar 3. The loop (4 bars) wraps after 2 more bars.
    let out = run(&mut lane, &mut t, BAR * 3, Some(BAR_TICKS));
    assert!(t.position() < BAR_TICKS * 2.0);
    assert_eq!(out[out.len() - 1], 0.5);
    assert_eq!(lane.status().playing, Some(0));
    let (_, phase) = lane
        .playing_phase(t.position(), t.samples_per_tick())
        .unwrap();
    assert!(phase >= 0.0);
}

#[test]
fn launch_without_grid_starts_at_once() {
    let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    run(&mut lane, &mut t, 1_000, None);
    lane.press(0, false);
    assert_eq!(first_sound(&run(&mut lane, &mut t, 100, None)), Some(0));
}

#[test]
fn looped_clip_repeats_and_one_shot_ends() {
    let mut looped = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    looped.press(0, true);
    let out = run(&mut looped, &mut t, 1_000, None);
    assert_eq!(out[999], 0.5);
    assert_eq!(looped.status().playing, Some(0));

    let mut one_shot = lane(vec![Some(slot(0.5, 100, false, LaunchMode::Trigger))]);
    one_shot.press(0, true);
    let out = run(&mut one_shot, &mut t, 1_000, None);
    assert_eq!(out[999], 0.0);
    assert_eq!(one_shot.status().playing, None);
}

#[test]
fn one_clip_plays_on_each_track() {
    let mut lane = lane(vec![
        Some(slot(0.5, 100, true, LaunchMode::Trigger)),
        Some(slot(0.25, 100, true, LaunchMode::Trigger)),
    ]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, 1_000, None);
    lane.press(1, true);
    let out = run(&mut lane, &mut t, 1_000, None);
    assert_eq!(out[999], 0.25);
    assert_eq!(lane.status().playing, Some(1));
}

#[test]
fn stop_waits_for_grid_and_fades_out() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.stop(false);
    assert_eq!(lane.status().queued, Some(Queued::Stop));
    let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    assert_eq!(out[BAR - 1_000 - 1], 0.5);
    // The 4 ms fade is 192 samples.
    assert!(out[BAR - 1_000 + 200..].iter().all(|&s| s == 0.0));
    assert_eq!(lane.status().playing, None);
}

#[test]
fn gate_stops_on_release() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Gate))]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, 1_000, None);
    lane.release(0, false);
    let out = run(&mut lane, &mut t, 1_000, None);
    assert_eq!(out[999], 0.0);
    assert_eq!(lane.status().playing, None);
}

#[test]
fn trigger_ignores_release() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    lane.release(0, false);
    let out = run(&mut lane, &mut t, 1_000, None);
    assert_eq!(out[999], 0.5);
}

#[test]
fn toggle_starts_and_stops() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Toggle))]);
    let mut t = transport();
    t.play();
    lane.press(0, false);
    run(&mut lane, &mut t, 10, None);
    assert_eq!(lane.status().playing, Some(0));
    lane.press(0, false);
    run(&mut lane, &mut t, 1_000, None);
    assert_eq!(lane.status().playing, None);
    // A second press before the launch cancels it.
    lane.press(0, false);
    lane.press(0, false);
    assert_eq!(lane.status().queued, None);
}

#[test]
fn repeat_launches_again_at_each_step_until_release() {
    // A ramp: the output shows the play position in the clip.
    let ramp: Vec<f32> = (0..50_000).map(|n| n as f32 / 50_000.0).collect();
    let mut lane = lane(vec![Some(slot_with(
        ramp.clone(),
        true,
        LaunchMode::Repeat,
    ))]);
    let mut t = transport();
    t.play();
    let quarter = 960.0;
    lane.press(0, false);
    // One quarter note is 24000 samples. The launch is at sample 0.
    let out = run(&mut lane, &mut t, 24_000 + 1_000, Some(quarter));
    // After the second launch and its 192-sample crossfade, the clip is at frame 1000 again.
    assert!((out[24_000 + 999] - ramp[999]).abs() < 1e-6);
    lane.release(0, false);
    assert_eq!(lane.status().queued, Some(Queued::Stop));
    let out = run(&mut lane, &mut t, 24_000, Some(quarter));
    assert_eq!(out[out.len() - 1], 0.0);
}

#[test]
fn empty_slot_stops_the_track() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger)), None]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, 100, None);
    lane.press(1, false);
    run(&mut lane, &mut t, 1_000, None);
    assert_eq!(lane.status().playing, None);
}

#[test]
fn transport_stop_stops_clips_and_clears_pending() {
    let mut lane = lane(vec![
        Some(slot(0.5, 100, true, LaunchMode::Trigger)),
        Some(slot(0.25, 100, true, LaunchMode::Trigger)),
    ]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, 100, Some(BAR_TICKS));
    lane.press(1, false);
    t.stop();
    let out = run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    assert_eq!(out[999], 0.0);
    assert_eq!(lane.status().playing, None);
    assert_eq!(lane.status().queued, None);
}

#[test]
fn jump_moves_pending_launch_to_next_step_after_new_position() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.press(0, false);
    run(&mut lane, &mut t, 10, Some(BAR_TICKS));
    // Jump to bar 5 and a half: the launch moves to the start of bar 6.
    t.locate(BAR_TICKS * 4.5);
    let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    assert_eq!(first_sound(&out), Some(BAR / 2));
}

/// A stop of one track takes it from the arrangement, a launch too. The
/// source of all tracks changes both ways.
#[test]
fn a_stop_a_launch_and_the_source_take_the_track_from_the_arrangement() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    lane.stop(false);
    run(&mut lane, &mut t, 1, None);
    assert!(!lane.status().arrangement, "■ silences the track");
    lane.back_to_arrangement();
    assert!(lane.status().arrangement);
    lane.press(0, true);
    run(&mut lane, &mut t, 1, None);
    assert!(!lane.status().arrangement);
    assert_eq!(lane.status().playing, Some(0));

    lane.back_to_arrangement();
    assert!(lane.status().arrangement);
    assert_eq!(lane.status().playing, None);
    lane.set_source(Source::Grid);
    assert!(!lane.status().arrangement);
}

/// The status of a waiting launch has the ticks where it started to wait
/// and where it fires. A jump gives new ones (F9).
#[test]
fn a_waiting_launch_tells_its_start_and_its_end() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    let mut t = transport();
    t.play();
    run(&mut lane, &mut t, 24_000, Some(BAR_TICKS));
    lane.press(0, false);
    run(&mut lane, &mut t, 1, Some(BAR_TICKS));
    let status = lane.status();
    assert_eq!(status.queued, Some(Queued::Launch(0)));
    assert!((status.queued_at - 960.0).abs() < 1e-6);
    assert_eq!(status.fires_at, BAR_TICKS);
    t.locate(BAR_TICKS * 2.5);
    run(&mut lane, &mut t, 1, Some(BAR_TICKS));
    let status = lane.status();
    assert_eq!(
        (status.queued_at, status.fires_at),
        (BAR_TICKS * 2.5, BAR_TICKS * 3.0)
    );
    // The launch comes at the new tick, not a step later.
    run(&mut lane, &mut t, BAR / 2 + 1, Some(BAR_TICKS));
    assert_eq!(lane.status().playing, Some(0));
    assert_eq!(lane.status().since, BAR_TICKS * 3.0);
}

#[test]
fn report_change_sends_once_after_each_change() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    let mut reports = 0;
    lane.report_change(|_| {
        reports += 1;
        true
    });
    lane.report_change(|_| {
        reports += 1;
        true
    });
    assert_eq!(reports, 1);
    lane.press(0, false);
    // A full status queue: the lane tries again at the next call.
    lane.report_change(|_| false);
    lane.report_change(|status| {
        reports += 1;
        status.queued == Some(Queued::Launch(0))
    });
    assert_eq!(reports, 2);
}

#[test]
fn graph_swap_keeps_playing_clip_in_moved_slot() {
    let clip = slot(0.5, 100, true, LaunchMode::Trigger);
    let mut old = lane(vec![Some(clip.clone()), None]);
    let mut t = transport();
    t.play();
    old.press(0, true);
    run(&mut old, &mut t, 1_000, None);

    // A new scene at the top moves the clip to slot 1.
    let mut new = lane(vec![None, Some(clip)]);
    new.take_state_from(&old, None, std::iter::empty());
    assert_eq!(new.status().playing, Some(1));
    assert!(!new.status().arrangement);
    let out = run(&mut new, &mut t, 10, None);
    assert!(out.iter().all(|&s| s == 0.5));
}

#[test]
fn scene_map_keeps_playing_clip_in_its_row() {
    // The same clip data in two scenes: without a map, the data match
    // would keep slot 0. The map says that old scene 0 is now scene 1.
    let clip = slot(0.5, 100, true, LaunchMode::Trigger);
    let mut old = lane(vec![Some(clip.clone()), Some(clip.clone())]);
    let mut t = transport();
    t.play();
    old.press(0, true);
    run(&mut old, &mut t, 1_000, None);

    let mut new = lane(vec![Some(clip.clone()), Some(clip.clone()), Some(clip)]);
    new.take_state_from(&old, Some(&[Some(1), Some(2)]), std::iter::empty());
    assert_eq!(new.status().playing, Some(1));
    let out = run(&mut new, &mut t, 10, None);
    assert!(out.iter().all(|&s| s == 0.5));

    // A removed scene stops its clip.
    let mut removed = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
    removed.take_state_from(&old, Some(&[None, Some(0)]), std::iter::empty());
    assert_eq!(removed.status().playing, None);
}

#[test]
fn next_step_rounds_up_to_grid() {
    assert_eq!(next_step(0.0, Some(960.0), 0.0), 0.0);
    assert_eq!(next_step(1.0, Some(960.0), 0.0), 960.0);
    assert_eq!(next_step(960.0 - 1e-9, Some(960.0), 0.0), 960.0);
    assert_eq!(next_step(123.4, None, 0.0), 123.4);
    // After a 3/4 bar from tick 2880, 4/4 bars count from there.
    assert_eq!(next_step(3_000.0, Some(3_840.0), 2_880.0), 6_720.0);
}

#[test]
fn midi_slot_plays_notes_from_launch_and_loops() {
    let mut lane = lane(vec![Some(midi_slot())]);
    let mut t = transport();
    t.play();
    run_notes(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.press(0, false);
    let events = run_notes(&mut lane, &mut t, BAR * 2, Some(BAR_TICKS));
    // The run started at sample 1000. Bars start at 96000 and 192000.
    let starts: Vec<usize> = events
        .iter()
        .filter(|(_, _, velocity)| *velocity > 0)
        .map(|(n, ..)| *n + 1_000)
        .collect();
    assert_eq!(starts, [BAR, BAR * 2]);
    // 100 ticks are 2500 samples.
    assert!(events.contains(&(BAR + 2_500 - 1_000, 60, 0)));
}

#[test]
fn stop_ends_midi_notes() {
    let mut lane = lane(vec![Some(midi_slot())]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run_notes(&mut lane, &mut t, 100, None);
    lane.stop(true);
    let events = run_notes(&mut lane, &mut t, 100, None);
    assert_eq!(events, [(0, 60, 0)]);
    assert_eq!(lane.status().playing, None);
}

#[test]
fn recording_starts_and_ends_on_grid() {
    let mut lane = lane(vec![None]);
    let mut t = transport();
    t.play();
    run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.record(0, false);
    assert_eq!(lane.status().queued, Some(Queued::Record(0)));
    run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    assert_eq!(lane.status().recording, Some(0));
    assert_eq!(lane.recording_slot(), Some(0));
    assert!(!lane.status().arrangement);

    lane.press(0, false);
    assert_eq!(lane.status().queued, Some(Queued::EndRecord));
    run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    assert_eq!(lane.status().recording, None);
    assert_eq!(
        lane.take_finished(),
        Some(FinishedRecording {
            slot: 0,
            start: BAR_TICKS,
            end: BAR_TICKS * 2.0,
            length: BAR_TICKS
        })
    );
    assert_eq!(lane.take_finished(), None);
}

#[test]
fn transport_stop_ends_recording() {
    let mut lane = lane(vec![None]);
    let mut t = transport();
    t.play();
    lane.record(0, true);
    run(&mut lane, &mut t, 2_500, None);
    t.stop();
    run(&mut lane, &mut t, 10, None);
    let finished = lane.take_finished().unwrap();
    assert_eq!(finished.start, 0.0);
    assert!((finished.end - 100.0).abs() < 1e-6);
}

#[test]
fn press_on_waiting_record_slot_cancels() {
    let mut lane = lane(vec![None]);
    let mut t = transport();
    t.play();
    lane.record(0, false);
    lane.press(0, false);
    assert_eq!(lane.status().queued, None);
    run(&mut lane, &mut t, BAR + 10, Some(BAR_TICKS));
    assert_eq!(lane.status().recording, None);
}

#[test]
fn play_from_starts_clip_at_once_at_given_start() {
    let mut lane = lane(vec![Some(midi_slot())]);
    let mut t = transport();
    t.play();
    run_notes(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    // The clip starts at tick 0: its first note is in the past, the next one is at bar 2.
    lane.play_from(0, 0.0);
    assert_eq!(lane.status().playing, None, "the arrangement has the track");
    lane.set_source(Source::Grid);
    lane.play_from(0, 0.0);
    assert_eq!(lane.status().playing, Some(0));
    let events = run_notes(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    let starts: Vec<usize> = events
        .iter()
        .filter(|(_, _, velocity)| *velocity > 0)
        .map(|(n, ..)| *n + 1_000)
        .collect();
    assert_eq!(starts, [BAR]);
}
/// Give `slot` the launch settings `launch`.
fn with_launch(mut slot: SlotModel, launch: ClipLaunch) -> SlotModel {
    slot.launch = launch;
    slot
}

fn follow(a: FollowKind, time: f64) -> ClipLaunch {
    ClipLaunch {
        follow: Some(FollowAction {
            a,
            time,
            ..FollowAction::default()
        }),
        ..ClipLaunch::default()
    }
}

#[test]
fn follow_action_launches_next_clip_at_exact_sample() {
    let mut lane = lane(vec![
        Some(with_launch(
            slot(0.5, 100, true, LaunchMode::Trigger),
            follow(FollowKind::Next, BAR_TICKS),
        )),
        Some(slot(0.25, 100, true, LaunchMode::Trigger)),
    ]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    assert_eq!(lane.status().playing, Some(0));
    run(&mut lane, &mut t, 1, Some(BAR_TICKS));
    assert_eq!(lane.status().playing, Some(1));
    assert_eq!(lane.status().since, BAR_TICKS);
    // Slot 2 has no follow action: it plays on.
    run(&mut lane, &mut t, BAR * 2, Some(BAR_TICKS));
    assert_eq!(lane.status().playing, Some(1));
}

#[test]
fn follow_action_stays_in_group_and_can_stop() {
    // Slots 1 and 2 are a group. Slot 4 is in another group.
    let next = |value| {
        Some(with_launch(
            slot(value, 100, true, LaunchMode::Trigger),
            follow(FollowKind::Next, 960.0),
        ))
    };
    let mut lane = lane(vec![next(0.1), next(0.2), None, next(0.4)]);
    let mut t = transport();
    t.play();
    lane.press(1, true);
    run(&mut lane, &mut t, 24_001, None);
    assert_eq!(lane.status().playing, Some(0));

    let mut stop = lane_with_stop();
    stop.press(0, true);
    run(&mut stop, &mut t, 24_001, None);
    assert_eq!(stop.status().playing, None);
}

fn lane_with_stop() -> SessionLane {
    lane(vec![Some(with_launch(
        slot(0.5, 100, true, LaunchMode::Trigger),
        follow(FollowKind::Stop, 960.0),
    ))])
}

#[test]
fn linked_follow_time_is_clip_length() {
    // 24000 frames are one quarter note.
    let mut launch = follow(FollowKind::Next, 0.0);
    launch.follow.as_mut().unwrap().linked = true;
    let mut lane = lane(vec![
        Some(with_launch(
            slot(0.5, 24_000, true, LaunchMode::Trigger),
            launch,
        )),
        Some(slot(0.25, 100, true, LaunchMode::Trigger)),
    ]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, 24_000, None);
    assert_eq!(lane.status().playing, Some(0));
    run(&mut lane, &mut t, 1, None);
    assert_eq!(lane.status().playing, Some(1));
}

#[test]
fn legato_launch_continues_at_play_position() {
    let ramp: Vec<f32> = (0..50_000).map(|n| n as f32 / 50_000.0).collect();
    let legato = ClipLaunch {
        legato: true,
        ..ClipLaunch::default()
    };
    let mut lane = lane(vec![
        Some(slot(0.5, 100, true, LaunchMode::Trigger)),
        Some(with_launch(
            slot_with(ramp.clone(), true, LaunchMode::Trigger),
            legato,
        )),
    ]);
    let mut t = transport();
    t.play();
    lane.press(0, true);
    run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.press(1, false);
    let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    // The launch is at sample 96000, the clip keeps the start at sample 0:
    // the last sample (number 96999) plays clip frame 96999 % 50000.
    let last = out[out.len() - 1];
    assert!((last - ramp[(BAR + 999) % 50_000]).abs() < 1e-6, "{last}");
    assert_eq!(lane.status().since, 0.0);
    assert_eq!(lane.status().changed_at, BAR_TICKS);
}

#[test]
fn clip_launch_grid_overrides_global_grid() {
    let quarter = ClipLaunch {
        quantization: Some(Quantization::Quarter),
        ..ClipLaunch::default()
    };
    let mut lane = lane(vec![Some(with_launch(
        slot(0.5, 100, true, LaunchMode::Trigger),
        quarter,
    ))]);
    let mut t = transport();
    t.play();
    run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
    lane.press(0, false);
    let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
    // The next quarter note is at sample 24000, not at the bar.
    assert_eq!(first_sound(&out), Some(24_000 - 1_000));
}

#[test]
fn launch_velocity_sets_clip_volume() {
    let velocity = ClipLaunch {
        velocity: 1.0,
        ..ClipLaunch::default()
    };
    let mut lane = lane(vec![Some(with_launch(
        slot(0.5, 100, true, LaunchMode::Trigger),
        velocity,
    ))]);
    let mut t = transport();
    t.play();
    lane.launch_at(0, Some(0.0), t.generation(), 64);
    let out = run(&mut lane, &mut t, 1_000, None);
    assert!((out[999] - 0.5 * 64.0 / 127.0).abs() < 1e-6);
}

#[test]
fn launch_velocity_scales_midi_note_velocity() {
    let mut midi = midi_slot();
    midi.launch.velocity = 1.0;
    let mut lane = lane(vec![Some(midi)]);
    let mut t = transport();
    t.play();
    lane.launch_at(0, Some(0.0), t.generation(), 64);
    let events = run_notes(&mut lane, &mut t, 100, None);
    // 90 * 64 / 127 = 45.4.
    assert_eq!(events, [(0, 60, 45)]);
}

#[test]
fn scene_launch_at_tick_and_stop_at_tick() {
    let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger)), None]);
    let mut t = transport();
    t.play();
    lane.launch_at(0, Some(BAR_TICKS), t.generation(), FULL_VELOCITY);
    let out = run(&mut lane, &mut t, BAR + 10, None);
    assert_eq!(first_sound(&out), Some(BAR));
    // The empty slot of a scene stops the track.
    lane.launch_at(1, Some(BAR_TICKS * 2.0), t.generation(), FULL_VELOCITY);
    assert_eq!(lane.status().queued, Some(Queued::Stop));
    run(&mut lane, &mut t, BAR, None);
    assert_eq!(lane.status().playing, None);
    lane.press(0, true);
    lane.stop_at(BAR_TICKS * 4.0, t.generation());
    run(&mut lane, &mut t, BAR, None);
    assert_eq!(lane.status().playing, None);
}
