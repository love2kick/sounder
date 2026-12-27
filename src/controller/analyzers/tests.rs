//! Tests of the analyzers with sounds and reports as the engine gives them.

use std::f32::consts::TAU;

use sounder_dsp::loudness::LoudnessMeter;
use sounder_engine::{ChannelTarget, Loudness};

use super::tuner::Tuned;
use super::*;
use crate::controller::{DeviceChoice, offline_controller};

fn with(kind: DeviceKind) -> (Controller, DeviceId) {
    let mut c = offline_controller();
    let choice = DeviceChoice::Builtin(kind);
    let id = (c.insert_device(ChannelTarget::Master, None, &choice)).unwrap();
    (c, id)
}

fn sine(hz: f32, frames: usize) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|n| [0.4 * (TAU * (hz * n as f32 / 48_000.0).fract()).sin(); 2])
        .collect()
}

#[test]
fn the_analyzer_belongs_to_the_scope_and_takes_the_values_of_its_device() {
    let (mut c, id) = with(DeviceKind::Spectrum);
    c.report_scope(&sine(440.0, 4_096));
    assert!(c.analyzer(id).is_none());
    c.set_scope(Some(id));
    c.set_device_param(id, tools::RESOLUTION, 2.0).unwrap();
    c.set_device_param(id, tools::CHANNELS, 2.0).unwrap();
    c.report_scope(&sine(440.0, 16_384));
    let analyzer = c.analyzer(id).unwrap();
    let setup = analyzer.setup();
    assert_eq!((setup.size, setup.signals), (8_192, Signals::MidSide));
    let (hz, _) = analyzer.curves()[0].peak().unwrap();
    assert!((hz - 440.0).abs() < 1.0, "{hz}");
    // A picture that comes back goes on. Another device starts again.
    let lines = analyzer.line_count();
    c.set_scope(None);
    assert!(c.analyzer(id).is_none());
    c.set_scope(Some(id));
    assert_eq!(c.analyzer(id).unwrap().line_count(), lines);
    let choice = DeviceChoice::Builtin(DeviceKind::Spectrum);
    let other = (c.insert_device(ChannelTarget::Master, None, &choice)).unwrap();
    c.set_scope(Some(other));
    c.set_scope(Some(id));
    assert!(c.analyzer(id).is_none());
}

#[test]
fn a_kept_curve_stays_for_another_sound() {
    let (mut c, id) = with(DeviceKind::Spectrum);
    c.keep_curve(Some("Nothing".to_owned()));
    assert!(c.kept_curve().is_none());
    c.set_scope(Some(id));
    c.report_scope(&sine(440.0, 8_192));
    c.keep_curve(Some("Bass".to_owned()));
    c.report_scope(&sine(3_000.0, 96_000));
    let kept = c.kept_curve().unwrap();
    assert_eq!(kept.name, "Bass");
    assert!((kept.curve.peak().unwrap().0 - 440.0).abs() < 3.0);
    c.new_project();
    assert!(c.kept_curve().is_some());
    c.keep_curve(None);
    assert!(c.kept_curve().is_none());
}

#[test]
fn the_tuner_shows_the_note_and_keeps_it_for_a_short_time() {
    let (mut c, id) = with(DeviceKind::Tuner);
    c.set_scope(Some(id));
    for block in sine(82.0, 48_000).chunks(1_600) {
        c.report_scope(block);
    }
    let tuner = c.tuner(id).unwrap();
    let (hz, is_now) = tuner.shown_pitch().unwrap();
    assert!(is_now);
    let tuned = Tuned::of(hz, 440.0);
    // 82 Hz is 8.6 cents under E2.
    assert!(
        tuned.note == 40 && (tuned.cents + 8.6).abs() < 0.5,
        "{tuned:?}"
    );
    c.report_scope(&vec![[0.0; 2]; 12_000]);
    for _ in 0..30 {
        c.report_scope(&[[0.0; 2]; 1_600]);
    }
    let tuner = c.tuner(id).unwrap();
    assert!(tuner.shown_pitch().is_some_and(|(_, is_now)| !is_now));
    // The history has a limit, and then the picture stands still.
    for _ in 0..400 {
        c.report_scope(&[[0.0; 2]; 1_600]);
    }
    let tuner = c.tuner(id).unwrap();
    assert!(tuner.history().count() <= 334 && !tuner.moves());
    assert_eq!(tuner.shown_pitch(), None);
}

fn values(steps: u32, lufs: f32) -> Loudness {
    Loudness {
        momentary: lufs,
        short_term: lufs - 1.0,
        steps,
        ..Loudness::default()
    }
}

#[test]
fn the_loudness_history_has_a_point_for_each_step_and_a_limit() {
    let (mut c, id) = with(DeviceKind::Loudness);
    let project = c.project.clone();
    let report = |c: &mut Controller, steps, lufs, is_playing| {
        (c.analyzers.loudness).report(&project, id, &values(steps, lufs), is_playing);
    };
    report(&mut c, 3, -20.0, true);
    // The same steps again bring nothing new.
    report(&mut c, 3, -20.0, true);
    let history = c.loudness_history(id).unwrap();
    assert_eq!(history.points(Some(30.0)).0.len(), 3);
    // The time of a stopped and silent song does not count, silence in a song does.
    report(&mut c, 10, f32::NEG_INFINITY, false);
    assert_eq!(c.loudness_history(id).unwrap().points(None).0.len(), 3);
    report(&mut c, 12, f32::NEG_INFINITY, true);
    let history = c.loudness_history(id).unwrap();
    assert!((history.seconds() - 0.5).abs() < 1e-3);
    assert_eq!(history.highest().short_term, -21.0);
    // Two hours: the memory has a limit, and the whole time stays.
    for n in 1..=72_000 {
        report(&mut c, 12 + n, if n == 100 { -5.0 } else { -20.0 }, true);
    }
    let history = c.loudness_history(id).unwrap();
    let (all, step) = history.points(None);
    assert!(all.len() <= 2_048);
    assert!((all.len() as f32 * step - 7_200.0).abs() < 10.0);
    assert!(all[..10].iter().any(|point| point.momentary == -5.0));
    assert_eq!(history.points(Some(600.0)).0.len(), 6_000);
    assert_eq!(history.highest().momentary, -5.0);
}

#[test]
fn a_reset_starts_the_history_again_and_a_late_report_does_not_count() {
    let (mut c, id) = with(DeviceKind::Loudness);
    let project = c.project.clone();
    let report = |c: &mut Controller, steps| {
        (c.analyzers.loudness).report(&project, id, &values(steps, -20.0), true);
    };
    report(&mut c, 40);
    c.reset_loudness(Some(id));
    let count = |c: &Controller| c.loudness_history(id).unwrap().points(None).0.len();
    assert_eq!(count(&c), 0);
    report(&mut c, 40);
    assert_eq!(count(&c), 0);
    report(&mut c, 2);
    assert_eq!(count(&c), 2);
    // A start of the song started the measurement in the engine again.
    report(&mut c, 1);
    assert_eq!(count(&c), 1);
    c.new_project();
    assert!(c.loudness_history(id).is_none());
}

/// Only a loudness meter has a history. The steps of the meter are the steps of the history.
#[test]
fn other_devices_have_no_history() {
    let (mut c, id) = with(DeviceKind::Utility);
    let project = c.project.clone();
    let mut meter = LoudnessMeter::new(48_000.0);
    for frame in sine(1_000.0, 48_000) {
        meter.process(frame[0], frame[1]);
    }
    let found = meter.loudness();
    assert_eq!(found.steps, 10);
    c.analyzers.loudness.report(&project, id, &found, true);
    assert!(c.loudness_history(id).is_none());
}
