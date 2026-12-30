//! Offline renders of a range: the range sounds like the same part of the song
//! (D242), and the end of the tail has no cut (D241).

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::convert::Infallible;
use std::sync::Arc;

use sounder_engine::{ChannelTarget, DeviceKind, EngineSettings, RenderSettings, render};
use sounder_model::{
    AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget, Envelope, InstrumentKind,
    InstrumentModel, MidiArrangementClip, MidiClip, Note, Project, TimelineContent, TrackId,
};

/// One bar in ticks. At 120 BPM it is 2 seconds.
const BAR: f64 = 3_840.0;
const RATE: u32 = 48_000;
/// The samples of one bar: two channels.
const BAR_SAMPLES: usize = 2 * 2 * RATE as usize;

/// Add a synth track with one clip of `bars` bars at bar 1 and `notes` as (start, length) in bars.
fn synth_track(project: &mut Project, bars: f64, notes: &[(f64, f64)]) -> TrackId {
    let instrument = InstrumentModel {
        kind: InstrumentKind::Synth,
        params: sounder_dsp::param::defaults(&sounder_dsp::synth::PARAMS),
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    };
    let track = project.add_midi_track("Synth", Some(instrument));
    let notes = notes
        .iter()
        .map(|&(start, length)| Note::new(start * BAR, length * BAR, 57, 100))
        .collect();
    let content = TimelineContent::Midi(MidiArrangementClip {
        clip: Arc::new(MidiClip::new(notes, bars * BAR, false)),
        start: 0.0,
        length: bars * BAR,
        offset: 0.0,
    });
    project.add_clip(track, "Clip", None, content).unwrap();
    track
}

/// Render the bars from `start` to `end` (0 is the song start) with a tail.
fn render_bars(project: &Project, start: f64, end: f64, tail_seconds: f64) -> Vec<f32> {
    let settings = RenderSettings {
        sample_rate: RATE,
        start: start * BAR,
        end: end * BAR,
        tail_seconds,
        limiter: false,
        workers: 0,
    };
    let mut out = Vec::new();
    render(
        project,
        &EngineSettings::default(),
        &settings,
        |block| {
            out.extend_from_slice(block);
            Ok::<(), Infallible>(())
        },
        |_| {},
    )
    .unwrap();
    out
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

/// Add automation of `target` with `points` as (bar, value) to `owner`.
fn automate(
    project: &mut Project,
    owner: AutomationOwner,
    target: AutomationTarget,
    points: &[(f64, f32)],
) {
    let mut lane = AutomationLane::new(target);
    let points = points
        .iter()
        .map(|&(bar, value)| AutomationPoint::new(bar * BAR, value));
    lane.envelope = Envelope::new(points.collect());
    project.lanes_mut(owner).unwrap().push(lane);
}

/// Add a reverb to the master whose Freeze goes on at bar `on` and off at bar `off`.
fn frozen_reverb(project: &mut Project, on: f64, off: Option<f64>) {
    let params = sounder_engine::device_params(DeviceKind::Reverb);
    let freeze = params.iter().position(|p| p.name == "Freeze").unwrap();
    let hall = sounder_dsp::effects::reverb::start_values();
    let device = project
        .add_device(ChannelTarget::Master, DeviceKind::Reverb, hall)
        .unwrap();
    let mut points = vec![(0.0, 0.0), (on, 1.0)];
    points.extend(off.map(|bar| (bar, 0.0)));
    let target = AutomationTarget::Device(device, freeze);
    automate(project, AutomationOwner::Master, target, &points);
}

#[test]
fn a_range_inside_a_long_note_sounds_like_this_part_of_the_song() {
    let mut project = Project::new();
    let track = synth_track(&mut project, 8.0, &[(0.0, 8.0)]);
    let owner = AutomationOwner::Track(track);
    let ramp = [(0.0, 0.2), (8.0, 1.0)];
    automate(&mut project, owner, AutomationTarget::Volume, &ramp);
    let song = render_bars(&project, 0.0, 8.0, 0.0);
    let part = render_bars(&project, 5.0, 6.0, 0.0);
    assert_eq!(part.len(), BAR_SAMPLES);
    assert!(peak(&part) > 0.01, "the note sounds: {}", peak(&part));
    let same = &song[5 * BAR_SAMPLES..6 * BAR_SAMPLES];
    assert!(part == same, "the same samples as in the song");
}

#[test]
fn a_range_starts_with_the_echoes_of_the_notes_before_it() {
    let mut project = Project::new();
    synth_track(&mut project, 8.0, &[(5.5, 0.25)]);
    let reverb = project.add_device(ChannelTarget::Master, DeviceKind::Reverb, Vec::new());
    assert!(reverb.is_some());
    let part = render_bars(&project, 6.0, 7.0, 0.0);
    assert!(peak(&part[..BAR_SAMPLES / 8]) > 1e-4, "{}", peak(&part));
}

#[test]
fn a_frozen_reverb_fades_out_at_the_end_of_the_tail() {
    let mut project = Project::new();
    synth_track(&mut project, 2.0, &[(0.0, 2.0)]);
    frozen_reverb(&mut project, 1.0, None);
    let out = render_bars(&project, 0.0, 2.0, 3.0);
    let tail = &out[2 * BAR_SAMPLES..];
    let second = 2 * RATE as usize;
    // The held sound plays on, then the last second goes down to silence.
    assert!(peak(&tail[second..2 * second]) > 0.003, "{}", peak(tail));
    let end = &tail[tail.len() - 2 * 48..];
    assert!(peak(end) < 1e-4, "a cut at {}", peak(end));
    // The largest step between two samples in the fade is not larger than before it.
    assert!(peak(&tail[tail.len() - second / 4..]) < peak(&tail[second..2 * second]));
}

#[test]
fn a_tail_that_ends_in_silence_and_a_render_without_a_tail_do_not_change() {
    let mut project = Project::new();
    synth_track(&mut project, 2.0, &[(0.0, 2.0)]);
    // The synth is silent long before the end of this tail: the longer tail starts the same.
    let short = render_bars(&project, 0.0, 2.0, 4.0);
    let long = render_bars(&project, 0.0, 2.0, 9.0);
    assert!(long[..short.len()] == short[..]);
    // Without a tail the range ends with the full sound: a loop has no fade.
    let cut = render_bars(&project, 0.0, 1.0, 0.0);
    assert!(cut[..] == long[..BAR_SAMPLES]);
}

#[test]
fn a_freeze_that_ends_before_the_tail_lets_the_reverb_decay() {
    let mut project = Project::new();
    synth_track(&mut project, 4.0, &[(0.0, 2.0)]);
    frozen_reverb(&mut project, 1.0, Some(2.5));
    let short = render_bars(&project, 0.0, 4.0, 10.0);
    let long = render_bars(&project, 0.0, 4.0, 20.0);
    assert!(long[..short.len()] == short[..], "no fade");
}
