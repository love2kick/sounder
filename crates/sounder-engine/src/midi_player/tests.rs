use sounder_core::time::{TempoMap, TimeSignature};
use sounder_model::Note;

use sounder_core::midi::ControlPoint;

use super::*;
use crate::transport::{LoopRange, Transport};

/// At 48 kHz and 120 BPM, one tick is 25 samples.
fn transport() -> Transport {
    Transport::new(
        TempoMap::new(48_000.0, 120.0),
        TimeSignature::default(),
        LoopRange::new(0.0, 3_840.0).unwrap(),
        false,
    )
}

fn frame_of(transport: &Transport) -> TransportFrame {
    TransportFrame {
        playing: transport.is_playing(),
        position: transport.position(),
        generation: transport.generation(),
        samples_per_tick: transport.samples_per_tick(),
        loop_start: transport.active_loop_start(),
        read_ahead: 0.0,
        tempo_generation: transport.tempo_generation(),
    }
}

/// Run for `samples` samples. Give each event with its sample number.
fn run(
    player: &mut MidiPlayer,
    transport: &mut Transport,
    samples: usize,
) -> Vec<(usize, MidiEvent)> {
    let mut events = Vec::new();
    for n in 0..samples {
        let mut buffer = NoteBuffer::default();
        player.next_frame(&frame_of(transport), &mut buffer);
        events.extend(buffer.events().iter().map(|e| (n, *e)));
        transport.step();
    }
    events
}

fn on(pitch: u8, velocity: u8) -> MidiEvent {
    MidiEvent::NoteOn { pitch, velocity }
}

fn off(pitch: u8) -> MidiEvent {
    MidiEvent::note_off(pitch)
}

fn bend(value: u16) -> MidiEvent {
    MidiEvent::Control {
        kind: ControlKind::PitchBend,
        value,
    }
}

fn clip(notes: &[(f64, f64, u8)], length: f64, looped: bool) -> Arc<MidiClip> {
    let notes = notes
        .iter()
        .map(|&(start, length, pitch)| Note {
            start,
            length,
            pitch,
            velocity: 100,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        })
        .collect();
    Arc::new(MidiClip::new(notes, length, looped))
}

#[test]
fn notes_hold_over_a_tempo_change() {
    // One long note from tick 0 to tick 960.
    let mut player = MidiPlayer::new(clip(&[(0.0, 960.0, 60)], 960.0, false), 0.0, 960.0);
    let mut t = transport();
    t.play();
    let events = run(&mut player, &mut t, 1_000);
    assert_eq!(events, [(0, on(60, 100))]);
    // A drag of the tempo field: many small changes while the note plays.
    for tempo in [124.0, 128.0, 132.0, 140.0] {
        t.set_tempo(tempo);
        assert!(run(&mut player, &mut t, 100).is_empty(), "{tempo}");
    }
}

#[test]
fn notes_start_and_end_on_their_samples() {
    let mut player = MidiPlayer::new(
        clip(&[(0.0, 10.0, 60), (20.0, 4.0, 64)], 960.0, false),
        40.0,
        f64::INFINITY,
    );
    let mut t = transport();
    t.play();
    let events = run(&mut player, &mut t, 2_000);
    // The clip starts at tick 40: sample 1000.
    assert_eq!(
        events,
        [
            (1_000, on(60, 100)),
            (1_250, off(60)),
            (1_500, on(64, 100)),
            (1_600, off(64))
        ]
    );
}

#[test]
fn a_clip_that_starts_between_two_frames_plays_its_first_note() {
    // D89: at 25 samples a tick, tick 40.01 is between samples 1000 and
    // 1001. The note at the clip start plays at the first frame after it:
    // it must not count as a note before a jump.
    for start in [40.01, 40.5, 40.99] {
        let mut player =
            MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), start, f64::INFINITY);
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 1_600);
        let frame = (start * 25.0_f64).ceil() as usize;
        assert_eq!(events.first(), Some(&(frame, on(60, 100))), "start {start}");
    }
}

#[test]
fn a_launch_between_two_frames_plays_the_first_note() {
    let mut player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 0.0, 0.0);
    let mut t = transport();
    t.play();
    player.launch(40.3, f64::INFINITY);
    let events = run(&mut player, &mut t, 1_600);
    assert_eq!(events.first(), Some(&(1_008, on(60, 100))));
}

#[test]
fn read_ahead_keeps_note_at_play_start() {
    // The graph reads 4 ticks ahead (100 samples of latency): the note at
    // tick 0 is in the read-ahead window at the play start, so it plays.
    let mut player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 0.0, 960.0);
    let mut t = transport();
    t.play();
    let mut buffer = NoteBuffer::default();
    let ahead = TransportFrame {
        position: t.position() + 4.0,
        read_ahead: 4.0,
        ..frame_of(&t)
    };
    player.next_frame(&ahead, &mut buffer);
    assert_eq!(buffer.events(), [on(60, 100)]);

    // Without the read-ahead window, a jump to tick 4 skips the note.
    let mut player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 0.0, 960.0);
    let mut buffer = NoteBuffer::default();
    let jump = TransportFrame {
        position: 4.0,
        ..frame_of(&t)
    };
    player.next_frame(&jump, &mut buffer);
    assert!(buffer.events().is_empty());
}

#[test]
fn offset_skips_content_before_it() {
    // The clip starts at tick 0 and plays its content from tick 20: note 64 at once.
    let mut player = MidiPlayer::new(
        clip(
            &[(0.0, 10.0, 60), (20.0, 4.0, 64), (60.0, 4.0, 67)],
            960.0,
            false,
        ),
        0.0,
        f64::INFINITY,
    )
    .with_offset(20.0);
    let mut t = transport();
    t.play();
    let events = run(&mut player, &mut t, 2_000);
    assert_eq!(
        events,
        [
            (0, on(64, 100)),
            (100, off(64)),
            (1_000, on(67, 100)),
            (1_100, off(67))
        ]
    );
}

#[test]
fn looped_clip_repeats_and_ends_notes_at_loop_end() {
    let mut player = MidiPlayer::new(
        clip(&[(0.0, 10.0, 60), (30.0, 20.0, 62)], 40.0, true),
        0.0,
        100.0,
    );
    let mut t = transport();
    t.play();
    let events = run(&mut player, &mut t, 3_000);
    let starts: Vec<usize> = events
        .iter()
        .filter(|(_, e)| *e == on(60, 100))
        .map(|(n, _)| *n)
        .collect();
    // Content of 40 ticks (1000 samples), region of 100 ticks: starts at 0, 1000, 2000.
    assert_eq!(starts, [0, 1_000, 2_000]);
    // The note 62 at tick 30 is longer than the loop: it ends at the loop end.
    assert!(events.contains(&(1_000, off(62))));
    assert!(events.contains(&(2_000, off(62))));
    // The third pass ends at tick 100 (sample 2500), before the note 62 at tick 110.
    let is_62 = |e: &MidiEvent| *e == on(62, 100) || *e == off(62);
    assert_eq!(events.iter().filter(|(_, e)| is_62(e)).count(), 4);
    assert!(player.is_quiet());
}

#[test]
fn stop_and_jump_end_notes() {
    let mut player = MidiPlayer::new(clip(&[(0.0, 960.0, 60)], 960.0, false), 0.0, f64::INFINITY);
    let mut t = transport();
    t.play();
    run(&mut player, &mut t, 100);
    t.stop();
    let events = run(&mut player, &mut t, 10);
    assert_eq!(events, [(0, off(60))]);
    t.play();
    let events = run(&mut player, &mut t, 10);
    // The note started before the new position: it does not start again.
    assert!(events.is_empty());
    t.locate(0.0);
    let events = run(&mut player, &mut t, 10);
    assert_eq!(events, [(0, on(60, 100))]);
}

#[test]
fn release_ends_notes_and_silences() {
    let mut player = MidiPlayer::new(
        clip(&[(0.0, 960.0, 60), (10.0, 10.0, 64)], 960.0, true),
        0.0,
        f64::INFINITY,
    );
    let mut t = transport();
    t.play();
    run(&mut player, &mut t, 10);
    player.release();
    let events = run(&mut player, &mut t, 1_000);
    assert_eq!(events, [(0, off(60))]);
    assert!(player.is_quiet());
}

#[test]
fn one_shot_ends_after_content() {
    let player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 100.0, f64::INFINITY);
    assert!(!player.has_ended(500.0));
    assert!(player.has_ended(1_060.0));
}

#[test]
fn note_chance_skips_some_passes() {
    let note = Note {
        start: 0.0,
        length: 2.0,
        pitch: 60,
        velocity: 100,
        chance: 50,
        ..Default::default()
    };
    let clip = Arc::new(MidiClip::new(vec![note], 4.0, true));
    let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
    let mut t = transport();
    t.play();
    // 200 passes of 4 ticks (100 samples each).
    let events = run(&mut player, &mut t, 20_000);
    let starts = events.iter().filter(|(_, e)| *e == on(60, 100)).count();
    let ends = events.iter().filter(|(_, e)| *e == off(60)).count();
    assert!((60..=140).contains(&starts), "{starts}");
    assert!(ends + 1 >= starts, "each played note ends");
}

#[test]
fn chance_is_the_same_for_the_same_play() {
    let note = Note {
        length: 2.0,
        chance: 50,
        ..Note::new(0.0, 2.0, 60, 100)
    };
    let clip = Arc::new(MidiClip::new(vec![note], 4.0, true));
    let play = || {
        let mut player = MidiPlayer::new(Arc::clone(&clip), 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 5_000)
    };
    assert_eq!(play(), play(), "a render gives the same notes each time");
}

#[test]
fn muted_notes_do_not_play() {
    let muted = Note {
        muted: true,
        ..Note::new(0.0, 4.0, 60, 100)
    };
    let clip = Arc::new(MidiClip::new(
        vec![muted, Note::new(8.0, 4.0, 62, 90)],
        960.0,
        false,
    ));
    let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
    let mut t = transport();
    t.play();
    let events = run(&mut player, &mut t, 1_000);
    assert_eq!(events, [(200, on(62, 90)), (300, off(62))]);
}

#[test]
fn velocity_range_gives_velocities_in_the_range() {
    let note = Note {
        velocity_range: -40,
        ..Note::new(0.0, 2.0, 60, 100)
    };
    let clip = Arc::new(MidiClip::new(vec![note], 4.0, true));
    let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
    let mut t = transport();
    t.play();
    let velocities: Vec<u8> = run(&mut player, &mut t, 10_000)
        .into_iter()
        .filter_map(|(_, e)| match e {
            MidiEvent::NoteOn { velocity, .. } => Some(velocity),
            _ => None,
        })
        .collect();
    assert_eq!(velocities.len(), 100);
    assert!(velocities.iter().all(|v| (60..=100).contains(v)));
    assert!(velocities.iter().any(|v| *v < 80), "the range is used");
}

#[test]
fn looped_clip_repeats_from_loop_start() {
    // Notes at 0 and 4, clip of 8 ticks, loop from 4: 60 plays one time,
    // then 64 repeats each 4 ticks (100 samples).
    let base = MidiClip::new(
        vec![Note::new(0.0, 2.0, 60, 100), Note::new(4.0, 2.0, 64, 100)],
        8.0,
        true,
    );
    let clip = Arc::new(base.with_loop(4.0, 8.0));
    assert_eq!(clip.loop_start(), 4.0);
    let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
    let mut t = transport();
    t.play();
    let starts: Vec<(usize, MidiEvent)> = run(&mut player, &mut t, 500)
        .into_iter()
        .filter(|(_, e)| matches!(e, MidiEvent::NoteOn { .. }))
        .collect();
    assert_eq!(
        starts,
        [
            (0, on(60, 100)),
            (100, on(64, 100)),
            (200, on(64, 100)),
            (300, on(64, 100)),
            (400, on(64, 100))
        ]
    );
}

#[test]
fn same_pitch_again_ends_old_note_first() {
    let mut player = MidiPlayer::new(
        clip(&[(0.0, 100.0, 60), (10.0, 10.0, 60)], 960.0, false),
        0.0,
        f64::INFINITY,
    );
    let mut t = transport();
    t.play();
    let events = run(&mut player, &mut t, 300);
    assert_eq!(
        events[..3],
        [(0, on(60, 100)), (250, off(60)), (250, on(60, 100))]
    );
}

#[test]
fn controls_play_chase_and_rest() {
    let point = |tick: f64, value: u16| ControlPoint {
        tick,
        kind: ControlKind::PitchBend,
        value,
    };
    let data = Arc::new(
        MidiClip::new(Vec::new(), 960.0, false)
            .with_controls(vec![point(10.0, 9_000), point(20.0, 10_000)]),
    );
    let mut player = MidiPlayer::new(Arc::clone(&data), 0.0, f64::INFINITY);
    let mut t = transport();
    t.play();
    let events = run(&mut player, &mut t, 600);
    assert_eq!(events, [(250, bend(9_000)), (500, bend(10_000))]);
    // A stop puts the bend back to the center.
    t.stop();
    assert_eq!(run(&mut player, &mut t, 10), [(0, bend(8_192))]);
    // A jump between the values sends the last value before the position.
    t.locate(15.0);
    t.play();
    assert_eq!(run(&mut player, &mut t, 10), [(0, bend(9_000))]);
}

#[test]
fn edited_clip_continues_from_old_position() {
    let mut old = MidiPlayer::new(
        clip(&[(0.0, 100.0, 60), (10.0, 10.0, 62)], 960.0, true),
        0.0,
        f64::INFINITY,
    );
    let mut t = transport();
    t.play();
    run(&mut old, &mut t, 300);
    let mut new = MidiPlayer::new(
        clip(
            &[(0.0, 100.0, 60), (5.0, 10.0, 64), (20.0, 10.0, 65)],
            960.0,
            true,
        ),
        100.0,
        f64::INFINITY,
    );
    new.take_edited_state_from(&old);
    let events = run(&mut new, &mut t, 2_500);
    // Note 64 at tick 5 is in the past: only note 65 starts. The notes
    // of the old clip continue and end at their old ends.
    assert_eq!(
        events,
        [
            (200, off(62)),
            (200, on(65, 100)),
            (450, off(65)),
            (2_200, off(60))
        ]
    );
}

#[test]
fn state_moves_to_player_with_same_clip() {
    let data = clip(&[(0.0, 960.0, 60)], 960.0, false);
    let mut old = MidiPlayer::new(Arc::clone(&data), 0.0, f64::INFINITY);
    let mut t = transport();
    t.play();
    run(&mut old, &mut t, 10);
    let mut new = MidiPlayer::new(Arc::clone(&data), 0.0, f64::INFINITY);
    assert!(new.take_state_from(&old));
    assert!(!new.is_quiet());
    let mut other = MidiPlayer::new(clip(&[], 960.0, false), 0.0, f64::INFINITY);
    assert!(!other.take_state_from(&old), "the notes of `old` must end");
}
