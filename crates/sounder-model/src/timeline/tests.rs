use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;

use super::*;
use crate::midi::{MidiClip, Note};

/// At 48 kHz and 120 BPM, one tick is 25 frames.
const RATE: u32 = 48_000;
const TEMPO: f64 = 120.0;

/// The tempo map without changes.
fn map() -> TempoTimeline {
    TempoTimeline::constant(f64::from(RATE), TEMPO, Default::default())
}

fn audio(frames: u64, start: f64, looped: Option<f64>) -> TimelineClip {
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![vec![0.0; frames as usize]]));
    let params = ClipParams {
        looped: looped.is_some(),
        loop_length: looped.unwrap_or(0.0),
        ..ClipParams::full(frames, start, RATE as f32)
    };
    TimelineClip {
        color: None,
        id: ClipId(1),
        name: "a".into(),
        file: None,
        content: TimelineContent::Audio(AudioTimelineClip::new(ClipModel {
            source: ClipSource::Memory(buffer),
            sample_rate: RATE,
            params,
        })),
        envelopes: Vec::new(),
    }
}

fn midi(length: f64, start: f64, looped: bool) -> TimelineClip {
    let note = Note {
        start: 0.0,
        length: 100.0,
        pitch: 60,
        velocity: 100,
        chance: crate::midi::FULL_CHANCE,
        ..Default::default()
    };
    TimelineClip {
        color: None,
        id: ClipId(2),
        name: "m".into(),
        file: None,
        content: TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::new(MidiClip::new(vec![note], 960.0, looped)),
            start,
            length,
            offset: 0.0,
        }),
        envelopes: Vec::new(),
    }
}

fn params(clip: &TimelineClip) -> ClipParams {
    match &clip.content {
        TimelineContent::Audio(audio) => audio.clip.params,
        TimelineContent::Midi(_) => panic!("not an audio clip"),
    }
}

#[test]
fn audio_length_follows_tempo_without_warp() {
    let clip = audio(48_000, 0.0, None);
    assert_eq!(clip.length(120.0), 1_920.0);
    assert_eq!(clip.length(60.0), 960.0);
}

#[test]
fn warped_audio_length_does_not_follow_tempo() {
    let mut clip = audio(48_000, 0.0, None);
    if let TimelineContent::Audio(audio) = &mut clip.content {
        audio.warp = Some(120.0);
    }
    assert_eq!(clip.length(60.0), 1_920.0);
    assert_eq!(clip.length(140.0), 1_920.0);
}

#[test]
fn trim_start_moves_content_start() {
    let mut clip = audio(48_000, 960.0, None);
    clip.trim_start(1_000.0, TEMPO);
    assert_eq!(clip.start(), 1_000.0);
    assert_eq!(params(&clip).source_start, 1_000);
    assert_eq!(clip.end(TEMPO), 960.0 + 1_920.0);
}

#[test]
fn trim_start_stops_at_content_start() {
    let mut clip = audio(48_000, 960.0, None);
    clip.trim_start(0.0, TEMPO);
    assert_eq!(clip.start(), 960.0);
    assert_eq!(params(&clip).source_start, 0);
}

#[test]
fn trim_end_of_looped_clip_changes_loop_length() {
    let mut clip = audio(48_000, 0.0, Some(3_840.0));
    clip.trim_end(5_000.0, TEMPO);
    assert_eq!(clip.length(TEMPO), 5_000.0);
    clip.trim_end(10.0, TEMPO);
    assert_eq!(clip.length(TEMPO), MIN_CLIP_TICKS);
}

#[test]
fn trim_end_stops_at_content_end() {
    let mut clip = audio(48_000, 0.0, None);
    clip.trim_end(5_000.0, TEMPO);
    assert_eq!(params(&clip).source_end, 48_000);
    clip.trim_end(960.0, TEMPO);
    assert_eq!(params(&clip).source_end, 24_000);
}

#[test]
fn split_audio_gives_contiguous_parts() {
    let clip = audio(48_000, 0.0, None);
    let (left, right) = clip.split(960.0, &map()).unwrap();
    assert_eq!(params(&left).source_end, 24_000);
    assert_eq!(params(&right).source_start, 24_000);
    assert_eq!(left.end(TEMPO), 960.0);
    assert_eq!(right.start(), 960.0);
    assert_eq!(right.end(TEMPO), 1_920.0);
}

#[test]
fn split_looped_audio_keeps_loop_phase() {
    // The content is 12000 frames (480 ticks). A split at tick 600 is 120 ticks
    // (3000 frames) into the second pass.
    let clip = audio(12_000, 0.0, Some(1_920.0));
    let (left, right) = clip.split(600.0, &map()).unwrap();
    assert_eq!(left.length(TEMPO), 600.0);
    assert_eq!(right.length(TEMPO), 1_320.0);
    assert_eq!(params(&right).loop_offset, 3_000);
}

#[test]
fn split_near_edge_is_rejected() {
    let clip = audio(48_000, 0.0, None);
    assert!(clip.split(10.0, &map()).is_none());
    assert!(clip.split(1_915.0, &map()).is_none());
    assert!(clip.split(5_000.0, &map()).is_none());
}

#[test]
fn midi_trim_and_split() {
    let mut clip = midi(3_840.0, 0.0, true);
    let (left, right) = clip.split(1_200.0, &map()).unwrap();
    assert_eq!(left.length(TEMPO), 1_200.0);
    let TimelineContent::Midi(right_midi) = &right.content else {
        panic!()
    };
    assert_eq!(right_midi.offset, 240.0);
    assert_eq!(right.end(TEMPO), 3_840.0);

    clip.trim_start(-100.0, TEMPO);
    assert_eq!(clip.start(), 0.0);
    let one_time = midi(3_840.0, 0.0, false);
    assert_eq!(one_time.length(TEMPO), 960.0);
}

/// Give the content of a MIDI clip.
fn midi_of(clip: &TimelineClip) -> &MidiArrangementClip {
    let TimelineContent::Midi(midi) = &clip.content else {
        panic!("a MIDI clip")
    };
    midi
}

#[test]
fn a_midi_clip_gets_empty_room_and_keeps_its_notes() {
    let mut clip = midi(960.0, 0.0, false);
    let notes = midi_of(&clip).clip.notes().to_vec();
    clip.trim_end(5_000.0, TEMPO);
    assert_eq!(clip.end(TEMPO), 5_000.0);
    assert_eq!(midi_of(&clip).clip.length(), 5_000.0);
    assert_eq!(midi_of(&clip).clip.notes(), notes);
    // The empty room goes away again, and a later loop repeats what shows.
    clip.trim_end(1_920.0, TEMPO);
    assert_eq!(midi_of(&clip).clip.length(), 1_920.0);

    // A note and a part of a note after the end stay in the content.
    let content = Arc::new(MidiClip::new(
        vec![
            Note::new(0.0, 960.0, 60, 100),
            Note::new(3_000.0, 480.0, 62, 100),
        ],
        3_840.0,
        false,
    ));
    let mut clip = midi(3_840.0, 960.0, false);
    clip.content = TimelineContent::Midi(MidiArrangementClip {
        clip: Arc::clone(&content),
        start: 960.0,
        length: 3_840.0,
        offset: 0.0,
    });
    for end in [960.0 + 3_100.0, 960.0 + 480.0] {
        clip.trim_end(end, TEMPO);
        assert_eq!(clip.end(TEMPO), end);
        assert_eq!(midi_of(&clip).clip, content);
    }
    // Longer than before, also after a trim of the start.
    clip.trim_start(960.0 + 240.0, TEMPO);
    clip.trim_end(960.0 + 7_680.0, TEMPO);
    assert_eq!(clip.end(TEMPO), 960.0 + 7_680.0);
    assert_eq!(midi_of(&clip).offset, 240.0);
    assert_eq!(midi_of(&clip).clip.length(), 7_680.0);
    assert_eq!(midi_of(&clip).clip.notes(), content.notes());
}

#[test]
fn a_trim_does_not_change_the_loop_of_a_midi_clip() {
    let mut clip = midi(3_840.0, 0.0, true);
    let content = Arc::clone(&midi_of(&clip).clip);
    for end in [9_600.0, 480.0] {
        clip.trim_end(end, TEMPO);
        assert_eq!(clip.length(TEMPO), end);
        assert_eq!(midi_of(&clip).clip, content);
    }
    // The loop start of a clip with "Loop" off stays for a later loop.
    let mut looped = MidiClip::new(Vec::new(), 3_840.0, true).with_loop(1_920.0, 3_840.0);
    looped.looped = false;
    let looped = Arc::new(looped);
    let mut clip = midi(3_840.0, 0.0, false);
    clip.content = TimelineContent::Midi(MidiArrangementClip {
        clip: Arc::clone(&looped),
        start: 0.0,
        length: 3_840.0,
        offset: 0.0,
    });
    clip.trim_end(960.0, TEMPO);
    assert_eq!(midi_of(&clip).clip, looped);
}

#[test]
fn playback_uses_stretched_audio_with_scaled_frames() {
    let mut clip = audio(48_000, 0.0, None);
    let TimelineContent::Audio(audio_clip) = &mut clip.content else {
        panic!()
    };
    audio_clip.clip.params.source_start = 4_800;
    audio_clip.warp = Some(120.0);
    assert_eq!(audio_clip.playback().params.source_start, 4_800);
    let stretched = Arc::new(AudioBuffer::new(RATE, vec![vec![0.0; 96_000]]));
    audio_clip.stretched = Some(Stretched {
        tempo: ClipTempo::constant(60.0),
        key: audio_clip.render_key(),
        source: ClipSource::Memory(stretched),
    });
    let played = audio_clip.playback();
    assert_eq!(played.params.source_start, 9_600);
    assert_eq!(played.params.source_end, 96_000);
    assert_eq!(played.source.frames(), 96_000);
    // A render of other settings does not play.
    audio_clip.transpose = 3.0;
    assert_eq!(audio_clip.playback().source.frames(), 48_000);
    assert!(!audio_clip.is_rendered(&ClipTempo::constant(60.0)));
}

#[test]
fn a_split_keeps_the_clip_envelopes_on_the_timeline() {
    use crate::automation::{AutomationLane, AutomationPoint, AutomationTarget};
    let mut clip = midi(3_840.0, 960.0, true);
    let mut lane = AutomationLane::new(AutomationTarget::Volume);
    lane.envelope.insert(AutomationPoint::new(0.0, 0.0));
    lane.envelope.insert(AutomationPoint::new(3_840.0, 1.0));
    clip.envelopes = vec![lane];
    let (left, right) = clip.split(2_880.0, &map()).unwrap();
    assert_eq!(left.envelopes, clip.envelopes);
    // The right part starts 1920 ticks later: the value there was 0.5.
    let envelope = &right.envelopes[0].envelope;
    assert_eq!(envelope.value_at(0.0, false), Some(0.5));
    assert_eq!(envelope.value_at(1_920.0, false), Some(1.0));
}

fn warped(clip: &mut TimelineClip) -> &mut AudioTimelineClip {
    let TimelineContent::Audio(audio) = &mut clip.content else {
        panic!()
    };
    audio.warp = Some(120.0);
    audio
}

#[test]
fn markers_change_length_and_map() {
    // 48000 frames at 120 BPM are 1920 ticks. A marker puts the middle
    // frame at tick 480: the first half plays fast, the second half slow.
    let mut clip = audio(48_000, 0.0, None);
    let audio = warped(&mut clip);
    audio.markers = vec![WarpMarker {
        frame: 24_000,
        tick: 480.0,
    }];
    assert_eq!(audio.tick_of(12_000.0, TEMPO), 240.0);
    assert_eq!(audio.tick_of(36_000.0, TEMPO), 960.0);
    assert_eq!(audio.frame_of(960.0, TEMPO), 36_000.0);
    assert_eq!(clip.length(90.0), 1_440.0);
    clip.trim_start(240.0, 90.0);
    assert_eq!(params(&clip).source_start, 12_000);
    clip.trim_end(720.0, 90.0);
    assert_eq!(params(&clip).source_end, 30_000);
}

#[test]
fn render_plan_maps_markers_to_output_frames() {
    let mut clip = audio(48_000, 0.0, None);
    let audio = warped(&mut clip);
    audio.markers = vec![WarpMarker {
        frame: 24_000,
        tick: 480.0,
    }];
    // At 60 BPM one tick is 50 output frames.
    let plan = audio.render_plan(&ClipTempo::constant(60.0));
    assert_eq!(plan.points, vec![(0.0, 0.0), (24_000.0, 24_000.0)]);
    assert_eq!(plan.end_slope, 0.5);
    assert_eq!(plan.frames, 72_000);
    audio.warp = None;
    audio.transpose = 2.0;
    let plan = audio.render_plan(&ClipTempo::constant(60.0));
    assert_eq!((plan.frames, plan.end_slope), (48_000, 1.0));
}

/// 120 BPM, and 240 BPM from tick 960.
fn fast_later() -> TempoTimeline {
    let song = crate::song::SongModel {
        tempo: vec![crate::song::TempoPoint {
            tick: 960.0,
            tempo: 240.0,
            ramp: false,
        }],
        ..Default::default()
    };
    song.timeline(f64::from(RATE), TEMPO, Default::default())
}

#[test]
fn a_cut_of_audio_without_warp_follows_the_tempo_map() {
    // One second: 960 ticks in 0.5 s, then 1920 ticks in 0.5 s.
    let clip = audio(48_000, 0.0, None);
    let map = fast_later();
    assert!((clip.end_on(&map) - 2_880.0).abs() < 0.01);
    let (left, right) = clip.split(1_920.0, &map).unwrap();
    let params = |clip: &TimelineClip| match &clip.content {
        TimelineContent::Audio(audio) => audio.clip.params,
        TimelineContent::Midi(_) => panic!("an audio clip"),
    };
    // 0.5 s and 960 ticks at 240 BPM (0.25 s). The start tempo gave frame 48000.
    assert_eq!(params(&left).source_end, 36_000);
    assert_eq!(params(&right).source_start, 36_000);
    assert!((right.start() - 1_920.0).abs() < 0.01);
}

#[test]
fn a_reversed_clip_keeps_its_sound_at_a_cut() {
    let mut clip = audio(48_000, 0.0, None);
    if let TimelineContent::Audio(audio) = &mut clip.content {
        audio.clip.params.reverse = true;
    }
    let (left, right) = clip.split(480.0, &map()).unwrap();
    let range = |clip: &TimelineClip| match &clip.content {
        TimelineContent::Audio(audio) => {
            (audio.clip.params.source_start, audio.clip.params.source_end)
        }
        TimelineContent::Midi(_) => panic!("an audio clip"),
    };
    // The clip starts with the end of the source.
    assert_eq!(range(&left), (36_000, 48_000));
    assert_eq!(range(&right), (0, 36_000));
    assert!((right.start() - 480.0).abs() < 0.01);
}

#[test]
fn a_cut_edge_has_a_short_fade_and_the_old_edges_keep_theirs() {
    let mut clip = audio(48_000, 0.0, None);
    if let TimelineContent::Audio(audio) = &mut clip.content {
        audio.clip.params.fade_in = 9_000;
        audio.clip.params.fade_out = 8_000;
    }
    let (left, right) = clip.split(960.0, &map()).unwrap();
    let fades = |clip: &TimelineClip| match &clip.content {
        TimelineContent::Audio(audio) => (audio.clip.params.fade_in, audio.clip.params.fade_out),
        TimelineContent::Midi(_) => panic!("an audio clip"),
    };
    let short = ClipParams::default_fade(RATE as f32);
    assert_eq!(fades(&left), (9_000, short));
    assert_eq!(fades(&right), (short, 8_000));
}

#[test]
fn a_short_clip_inside_a_range_is_a_part_of_it() {
    let clip = midi(30.0, 100.0, false);
    let part = clip.part(0.0, 960.0, &map()).unwrap();
    assert_eq!((part.start(), part.length(TEMPO)), (100.0, 30.0));
    assert!(clip.part(110.0, 960.0, &map()).is_none());
}

#[test]
fn stretch_of_a_midi_clip_moves_notes_loop_and_envelopes() {
    let mut clip = midi(1_920.0, 960.0, true);
    clip.envelopes = vec![crate::automation::AutomationLane {
        overridden: false,
        target: crate::automation::AutomationTarget::Volume,
        envelope: crate::automation::Envelope::new(vec![crate::automation::AutomationPoint::new(
            480.0, 0.5,
        )]),
    }];
    let length = clip.length(TEMPO);
    clip.stretch(0.5, &map()).unwrap();
    assert_eq!((clip.start(), clip.length(TEMPO)), (960.0, length / 2.0));
    let TimelineContent::Midi(content) = &clip.content else {
        panic!("a MIDI clip");
    };
    assert_eq!(content.clip.length(), 480.0);
    assert_eq!(content.clip.notes()[0].length, 50.0);
    assert_eq!(clip.envelopes[0].envelope.points()[0].tick, 240.0);
    assert!(clip.stretch(0.001, &map()).is_err());
    assert!(clip.stretch(f64::NAN, &map()).is_err());
    assert!(clip.stretch(1e300, &map()).is_err());
    assert_eq!(clip.length(TEMPO), length / 2.0);
}

#[test]
fn stretch_of_an_audio_clip_turns_warp_on_with_its_length() {
    let mut clip = audio(48_000, 0.0, None);
    clip.stretch(1.5, &map()).unwrap();
    assert!((clip.length(TEMPO) - 2_880.0).abs() < 1e-6);
    let warp = |clip: &TimelineClip| match &clip.content {
        TimelineContent::Audio(audio) => audio.warp,
        TimelineContent::Midi(_) => None,
    };
    assert_eq!(warp(&clip), Some(180.0));
    clip.stretch(2.0 / 3.0, &map()).unwrap();
    assert!((warp(&clip).unwrap() - 120.0).abs() < 1e-9);
    assert!((clip.length(TEMPO) - 1_920.0).abs() < 1e-6);
    assert!(clip.stretch(20.0, &map()).unwrap_err().contains("BPM"));
}
