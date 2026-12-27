use std::sync::Arc;

use sounder_engine::{ChannelParam, ChannelTarget, InstrumentKind};
use sounder_model::{AutomationTarget, MidiClip, Note, SlotClip, SlotModel};

use super::*;
use crate::controller::{InstrumentChoice, NewTrack};

const BAR: f64 = 3_840.0;

fn slot(looped: bool) -> SlotModel {
    let clip = MidiClip::new(vec![Note::new(0.0, 960.0, 60, 100)], BAR, looped);
    SlotModel::new("clip", None, SlotClip::Midi(Arc::new(clip)))
}

/// Two MIDI tracks and three lines. Line 1 has a clip on each track, line 2
/// one that does not loop on the first track, line 3 is empty.
fn setup() -> (Controller, [TrackId; 2]) {
    let mut c = crate::controller::offline_controller();
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
    let tracks = [(); 2].map(|()| c.add_track(NewTrack::Midi(Some(synth.clone())), None));
    let [a, b] = tracks.map(Result::unwrap);
    for _ in 0..3 {
        c.add_scene("");
    }
    c.project.set_slot(a, 0, Some(slot(true))).unwrap();
    c.project.set_slot(b, 0, Some(slot(true))).unwrap();
    c.project.set_slot(a, 1, Some(slot(false))).unwrap();
    c.sent.clear();
    (c, [a, b])
}

fn plays(scene: Option<usize>, queued: Option<Queued>) -> LaneStatus {
    LaneStatus {
        playing: scene,
        queued,
        ..LaneStatus::default()
    }
}

fn sent(c: &mut Controller) -> Vec<String> {
    std::mem::take(&mut c.sent)
}

fn texts(c: &mut Controller) -> Vec<String> {
    c.take_notices().into_iter().map(|n| n.text).collect()
}

#[test]
fn the_grid_starts_the_selected_line_then_the_cells_that_played_last() {
    let (mut c, [a, b]) = setup();
    c.play_grid();
    assert_eq!(sent(&mut c), ["LaunchScene(0, 127)"]);

    // The line plays. Track B stops alone, then the transport stops.
    c.report_lane_for_tests(a, plays(Some(0), None));
    c.report_lane_for_tests(b, plays(Some(0), None));
    c.follow_line(Some(0));
    c.report_source_for_tests(Source::Grid, true, 0.0);
    assert_eq!(c.last_cells(), [(a, 0), (b, 0)]);
    c.report_lane_for_tests(b, plays(None, None));
    c.report_source_for_tests(Source::Grid, true, 960.0);
    assert_eq!(c.last_cells(), [(a, 0)]);
    c.report_lane_for_tests(b, plays(Some(0), None));
    // A stop of the transport stops all lanes: the set stays.
    c.report_lane_for_tests(a, plays(None, None));
    c.report_lane_for_tests(b, plays(None, None));
    c.report_source_for_tests(Source::Grid, false, 0.0);
    c.select_scene(1);
    sent(&mut c);
    c.play_last_source();
    assert_eq!(sent(&mut c), ["LaunchScene(0, 127)"], "the full line");
    assert_eq!(c.selected_scene(), 0, "a launch selects its line");

    // Other cells: they start together.
    c.report_lane_for_tests(a, plays(Some(1), None));
    c.report_lane_for_tests(b, plays(Some(0), None));
    c.report_lane_for_tests(a, plays(None, None));
    c.report_source_for_tests(Source::Grid, true, BAR);
    assert_eq!(c.last_cells(), [(a, 1), (b, 0)], "the end of a one-shot");
    c.report_lane_for_tests(b, plays(None, None));
    c.report_source_for_tests(Source::Grid, false, BAR);
    c.play_grid();
    let cells = [
        format!("PrepareSlot({a:?}, 1)"),
        format!("PrepareSlot({b:?}, 0)"),
        "StartGrid".into(),
    ];
    assert_eq!(sent(&mut c), cells);
}

#[test]
fn deleted_and_moved_cells_follow_the_project() {
    let (mut c, [a, b]) = setup();
    c.report_lane_for_tests(a, plays(Some(0), None));
    c.report_lane_for_tests(b, plays(Some(0), None));
    c.report_source_for_tests(Source::Grid, true, 0.0);
    c.report_lane_for_tests(a, plays(None, None));
    c.report_lane_for_tests(b, plays(None, None));
    c.report_source_for_tests(Source::Grid, false, 0.0);
    c.insert_scene(0).unwrap();
    assert_eq!(c.last_cells(), [(a, 1), (b, 1)], "the row moved");
    c.clear_slot(a, 1).unwrap();
    assert_eq!(c.last_cells(), [(b, 1)]);
    c.remove_scene(1).unwrap();
    assert_eq!(c.last_cells(), []);
    // No cell is left: the selected line plays.
    c.select_scene(1);
    sent(&mut c);
    c.play_grid();
    assert_eq!(sent(&mut c), ["LaunchScene(1, 127)"]);
}

/// F8: no silent play.
#[test]
fn an_empty_grid_plays_the_arrangement_and_an_empty_line_gives_a_message() {
    let (mut c, [a, _]) = setup();
    texts(&mut c);
    c.select_scene(2);
    c.play_grid();
    assert_eq!(
        texts(&mut c),
        ["Line 3 has no clips. Click + in a cell."],
        "an empty line in a grid with clips"
    );
    c.launch_scene(2).unwrap();
    assert_eq!(texts(&mut c).len(), 1);
    assert_eq!(sent(&mut c), Vec::<String>::new());

    let mut c = crate::controller::offline_controller();
    c.play_grid();
    assert!(texts(&mut c)[0].starts_with("The Session grid has no lines."));
    c.add_track(NewTrack::Midi(None), None).unwrap();
    c.add_scene("");
    c.sent.clear();
    c.play_grid();
    assert_eq!(texts(&mut c), ["Line 1 has no clips. Click + in a cell."]);
    c.insert_timeline_midi_clip(a, 0.0, BAR).unwrap();
    c.sent.clear();
    c.play_grid();
    assert_eq!(sent(&mut c), ["Play"]);
    let text = "The Session grid has no clips. The arrangement plays.";
    assert_eq!(texts(&mut c), [text]);
}

/// F4, F5: the song keeps its position, tempo and time signature.
#[test]
fn the_song_keeps_its_values_while_the_grid_plays() {
    let (mut c, _) = setup();
    c.locate(BAR);
    let three = TimeSignature::new(3, 4).unwrap();
    c.follow_play_values(90.0, three);
    c.report_source_for_tests(Source::Grid, true, 5.0 * BAR);
    assert!(c.is_grid_playing());
    assert_eq!((c.play_tempo(), c.play_signature()), (90.0, three));
    assert_eq!(c.play_position(), 5.0 * BAR);
    assert_eq!((c.settings().tempo, c.settings().position), (120.0, BAR));
    assert_eq!(c.tempo_at_position(), 90.0);
    c.nudge(1);
    assert!(sent(&mut c).last().unwrap().starts_with("NudgeTempo(9"));
    // The user sets the tempo of both.
    c.set_tempo(100.0);
    assert_eq!((c.play_tempo(), c.settings().tempo), (100.0, 100.0));
    c.report_source_for_tests(Source::Arrangement, true, BAR);
    assert_eq!(c.play_signature(), TimeSignature::default());
    assert_eq!(c.play_position(), BAR);
}

/// F10: a move of a knob writes nothing into the song while the grid
/// plays, and it turns no lane off. A clip envelope still gets it.
#[test]
fn the_grid_writes_no_automation_into_the_song() {
    let (mut c, [a, b]) = setup();
    let volume = |id| (ChannelTarget::Track(id), ChannelParam::Volume(0.5));
    let owner = sounder_model::AutomationOwner::Track(b);
    c.add_automation_point(owner, AutomationTarget::Volume, 0.0, 0.8)
        .unwrap();
    c.report_lane_for_tests(a, plays(Some(0), None));
    c.report_source_for_tests(Source::Grid, true, 960.0);
    assert_eq!(c.automated_value(owner, AutomationTarget::Volume), None);
    for write in [false, true] {
        c.set_automation_write(write);
        for (target, param) in [volume(a), volume(b)] {
            c.set_channel(target, param).unwrap();
        }
        let master = ChannelTarget::Master;
        c.set_channel(master, ChannelParam::Volume(0.7)).unwrap();
    }
    let track = c.project().track(b).unwrap();
    assert_eq!(track.automation[0].envelope.points().len(), 1);
    assert!(!track.automation[0].overridden);
    assert!(c.project().track(a).unwrap().automation.is_empty());
    assert!(c.project().song().master_automation.is_empty());
    let envelopes = &c.project().slot(a, 0).unwrap().envelopes;
    assert_eq!(envelopes[0].envelope.points()[0].tick, 960.0);
}

/// F7: the recording tells the engine its start and its end, and it
/// begins at the position of the transport.
#[test]
fn a_recording_of_the_grid_starts_at_the_play_position() {
    let (mut c, [a, _]) = setup();
    c.follow_play_values(90.0, TimeSignature::default());
    c.report_lane_for_tests(a, plays(Some(0), None));
    c.report_source_for_tests(Source::Grid, true, 2.0 * BAR);
    texts(&mut c);
    c.start_capture();
    assert!(sent(&mut c).contains(&"SetArrangementRecord(true)".into()));
    assert!(texts(&mut c).iter().any(|t| t.contains("90 BPM")));
    // The engine: the song position is the transport position now.
    c.settings.position = 3.0 * BAR;
    c.end_arrangement_recording();
    assert!(sent(&mut c).contains(&"SetArrangementRecord(false)".into()));
    let clip = &c.project().track(a).unwrap().clips[0];
    assert_eq!((clip.start(), clip.end(120.0)), (2.0 * BAR, 3.0 * BAR));
}

/// G-4: the light of the window follows the ear: the latency of the output,
/// a block that is not audible yet, a count-in and a stopped audio thread.
#[test]
fn the_heard_position_has_the_latency_and_the_count_in() {
    const MS: u64 = 1_000_000;
    // 120 BPM at 48 kHz: 25 samples in a tick, 1920 ticks in a second.
    let block = |ms: u64, playing, start_position, count_in| BlockStatus {
        time: ms * MS,
        playing,
        start_position,
        count_in,
        samples_per_tick: 25.0,
        ..BlockStatus::default()
    };
    let at = |timings: &[BlockStatus], ms: u64| {
        let timings: VecDeque<BlockStatus> = timings.iter().copied().collect();
        audible(&timings, 20 * MS, 48_000, 960.0, ms * MS).map(|(ticks, speed)| {
            assert!((speed - 1_920.0).abs() < 1e-9);
            (ticks * 1e6).round() / 1e6
        })
    };
    // An old play, a stop and a new play at 960.
    let play = [
        block(0, true, 5_000.0, 0),
        block(10, false, 5_019.2, 0),
        block(100, true, 960.0, 0),
        block(110, true, 979.2, 0),
    ];
    assert_eq!(at(&play, 10), None, "no block is audible");
    assert_eq!(at(&play, 25), Some(5_009.6));
    assert_eq!(at(&play, 115), None, "the new play is not audible yet");
    assert_eq!(at(&play, 120), Some(960.0));
    assert_eq!(at(&play, 135), Some(988.8));
    assert_eq!(at(&play, 5_000), Some(979.2 + 480.0), "250 ms at most");
    // The last two beats of a count-in, then the play.
    let count = [
        block(0, false, 0.0, 2),
        block(250, false, 0.0, 2),
        block(500, false, 0.0, 1),
        block(1_000, true, 0.0, 0),
    ];
    assert_eq!(at(&count, 20), Some(-1_920.0));
    assert_eq!(at(&count, 270), Some(-1_440.0));
    assert_eq!(at(&count, 520), Some(-960.0));
    assert_eq!(at(&count, 1_020), Some(0.0));
}

/// G-4: the bars count from the last change of the time signature in the
/// song. The grid has its own time signature from tick 0.
#[test]
fn the_heard_state_follows_the_song_and_the_grid() {
    let (mut c, _) = setup();
    assert_eq!(c.heard(), None, "nothing plays");
    c.set_loop_bars(1, 2).unwrap();
    c.report_source_for_tests(Source::Arrangement, true, 0.0);
    c.settings.position = 960.0;
    let heard = c.heard().unwrap();
    assert_eq!((heard.ticks, heard.speed), (960.0, 1_920.0));
    assert_eq!(heard.state.signature, TimeSignature::default());
    assert_eq!(heard.loop_range, Some((0.0, 2.0 * BAR)));
    let three = TimeSignature::new(3, 4).unwrap();
    c.follow_play_values(90.0, three);
    c.report_source_for_tests(Source::Grid, true, 2.0 * BAR);
    let heard = c.heard().unwrap();
    assert_eq!((heard.ticks, heard.speed), (2.0 * BAR, 1_440.0));
    assert_eq!(heard.state, TempoState::start(90.0, three));
    assert_eq!(heard.loop_range, None);
}

#[test]
fn another_project_starts_in_the_arrangement() {
    let (mut c, [a, _]) = setup();
    c.report_lane_for_tests(a, plays(Some(0), None));
    c.report_source_for_tests(Source::Grid, true, 0.0);
    c.clear_play_source();
    assert_eq!(sent(&mut c).last().unwrap(), "BackToArrangement");
    assert_eq!(c.source(), Source::Arrangement);
    assert_eq!(c.last_cells(), []);
}
