use super::*;
use crate::controller::offline_controller;

/// Acceptance test 4 (LS-29).
#[test]
fn the_reference_gets_the_loudness_of_the_mix_and_no_boost() {
    assert!((reference_gain(Some(-13.4), Some(-8.1), true) + 5.3).abs() < 1e-5);
    // Before a mix played: -14 LUFS.
    assert_eq!(reference_gain(None, Some(-8.0), true), -6.0);
    assert_eq!(reference_gain(Some(-6.0), Some(-9.0), true), 0.0);
    assert_eq!(reference_gain(Some(-20.0), Some(-8.0), false), 0.0);
    assert_eq!(reference_gain(Some(-20.0), None, true), 0.0);
    // A song that ends or did not start keeps the last loudness.
    let mut monitor = MonitorControl::default();
    let mut report = |momentary, short_term| {
        monitor.note_mix(&Loudness {
            momentary,
            short_term,
            ..Loudness::default()
        });
        monitor.mix
    };
    assert_eq!(report(f32::NEG_INFINITY, f32::NEG_INFINITY), None);
    assert_eq!(report(-12.0, -13.0), Some(-13.0));
    assert_eq!(report(-90.0, -24.0), Some(-13.0));
    assert_eq!(report(-12.0, f32::NEG_INFINITY), Some(-13.0));
    assert_eq!(report(-20.0, -19.0), Some(-19.0));
}

/// Acceptance test 6 (LS-30), with a test clock.
#[test]
fn the_listening_time_counts_sound_and_ends_with_a_break() {
    let mut c = offline_controller();
    let start = SystemTime::now() - Duration::from_secs(20_000);
    let at = |seconds: u64| start + Duration::from_secs(seconds);
    let sound = MonitorStatus {
        peak: 0.1,
        reference_frame: None,
    };
    let silent = MonitorStatus::default();
    for second in (0..=61 * 60).step_by(2) {
        c.monitor.note_output(sound, at(second));
    }
    assert_eq!(c.monitor.listening.minutes(at(3_660)), 61);
    // A silence of 4 minutes counts not as sound and not as a break.
    for second in (3_662..3_900).step_by(2) {
        c.monitor.note_output(silent, at(second));
    }
    c.monitor.note_output(sound, at(3_900));
    assert_eq!(c.monitor.listening.minutes(at(3_900)), 61);
    // 5 minutes: the time starts again, also without a report (a sleep).
    assert_eq!(c.monitor.listening.minutes(at(4_199)), 61);
    assert_eq!(c.monitor.listening.minutes(at(4_200)), 0);
    c.monitor.note_output(sound, at(4_200));
    c.monitor.note_output(sound, at(4_205));
    assert_eq!(c.monitor.listening.total, Duration::from_secs(5));
    // A clock that goes back does no harm.
    c.monitor.note_output(sound, at(100));
    assert_eq!(c.monitor.listening.total, Duration::from_secs(5));

    c.listen_for(61);
    assert_eq!(c.listening_text(Some(60)).as_deref(), Some("1:01"));
    assert_eq!(c.listening_text(Some(90)), None);
    assert_eq!(c.listening_text(None), None);
    c.listen_for(59);
    assert_eq!(c.listening_text(Some(60)), None);
    assert_eq!(c.listening_text(Some(45)).as_deref(), Some("0:59"));
}

fn demo(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("demo/audio")
        .join(name)
}

/// Run ticks until no reference loads.
fn wait(c: &mut Controller) {
    let start = std::time::Instant::now();
    while c.reference_loads() {
        assert!(start.elapsed().as_secs() < 60, "the load hangs");
        c.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// LS-28: the file loads in the background, "Ref" waits for it, and the last files stay.
#[test]
fn a_reference_loads_and_plays_from_its_last_position() {
    let mut c = offline_controller();
    assert!(c.hear_reference(true).unwrap_err().contains("right-click"));
    assert!(!c.hears_reference());
    let path = demo("vocal_word_up.wav");
    c.set_monitor_choices(MonitorChoices {
        files: vec![path.clone()],
        ..MonitorChoices::default()
    });
    c.sent.clear();
    c.hear_reference(true).unwrap();
    assert!(c.hears_reference() && c.reference_loads());
    assert_eq!(c.sent, ["HearReference(None)"], "the mix until then");
    wait(&mut c);
    assert!(c.sent[1].starts_with("SetReference(") && c.sent[1].contains("frame: 0"));
    assert!(c.sent[2].starts_with("HearReference(Some("), "{:?}", c.sent);
    let loaded = c.loaded_reference().unwrap();
    assert_eq!(loaded.path(), path);
    let seconds = loaded.seconds();
    assert!(loaded.facts.loudness.is_some() && loaded.peaks().blocks() > 10);
    // The mix has no value yet: -14 LUFS.
    let gain = reference_gain(None, loaded.facts.loudness, true);
    assert_eq!(c.monitor.gain_db, gain);
    assert!(c.reference_loudness_text().contains("mix     – LUFS"));
    c.set_reference_match(false);
    assert_eq!(c.sent.last().unwrap(), "HearReference(Some(1.0))");

    // The engine tells the position. A new device at the same rate goes on from there.
    c.monitor.note_output(
        MonitorStatus {
            peak: 0.2,
            reference_frame: Some(24_000),
        },
        SystemTime::now(),
    );
    assert_eq!(c.reference_position(), 0.5);
    c.set_dim(true);
    let state = c.monitor_state(48_000);
    assert!(state.hear_reference && (state.gain - 0.2512).abs() < 1e-4);
    assert_eq!(state.reference.unwrap().frame, 24_000);
    // Another rate: the file loads again, and the engine starts with the mix.
    let state = c.monitor_state(44_100);
    assert!(state.reference.is_none() && c.reference_loads());
    // This test has no device at that rate: the load runs again for 48 kHz.
    wait(&mut c);
    assert_eq!(c.reference_position(), 0.5);

    c.seek_reference(1.0e9);
    assert!((c.reference_position() - (seconds - 1.0)).abs() < 1e-9);
    c.seek_reference(-3.0);
    assert_eq!(c.reference_position(), 0.0);
    // The engine has no part of the old buffers here: they go away.
    c.monitor_tick();
    assert_eq!(c.monitor.buffers.len(), 1);
    assert_eq!(c.monitor_choices().files, [path]);
    assert_eq!(c.history_depth(), 0);
    c.stop_all_sound();
    assert!(!c.hears_reference());
    c.shutdown();
}

/// Edge case: a file that is gone gives one message, and "Ref" goes off.
#[test]
fn a_reference_that_is_gone_gives_one_message() {
    let mut c = offline_controller();
    let gone = PathBuf::from("/nowhere/song.wav");
    c.set_monitor_choices(MonitorChoices {
        files: vec![gone.clone()],
        ..MonitorChoices::default()
    });
    c.take_notices();
    c.hear_reference(true).unwrap();
    wait(&mut c);
    assert!(!c.hears_reference() && c.loaded_reference().is_none());
    let notices = c.take_notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].text.contains("/nowhere/song.wav"));
    // The disk of the file can come back: the list keeps it.
    assert_eq!(c.reference_file(), Some(gone.as_path()));
    // A bad file does not take a good reference away.
    c.choose_reference(demo("vocal_word_up.wav"));
    wait(&mut c);
    c.hear_reference(true).unwrap();
    c.choose_reference(demo("drums/kick.wav"));
    wait(&mut c);
    assert!(c.take_notices()[0].text.contains("shorter than 1 second"));
    assert!(c.hears_reference());
    assert_eq!(
        c.reference_file(),
        Some(demo("vocal_word_up.wav").as_path())
    );
    c.shutdown();
}

/// A try and a recording need the song: "Ref" goes off with a message. A preview does not.
#[test]
fn what_needs_the_song_turns_the_reference_off() {
    use crate::browser::BrowserItem;
    use crate::controller::{NewTrack, Place, TryRequest, TrySound, TryView};
    let mut c = offline_controller();
    let track = c.add_track(NewTrack::Midi(None), None).unwrap();
    c.choose_reference(demo("vocal_word_up.wav"));
    wait(&mut c);
    c.take_notices();
    c.hear_reference(true).unwrap();
    c.preview(&BrowserItem::Sample(demo("drums/kick.wav")))
        .unwrap();
    assert!(c.hears_reference());
    c.try_sound(TryRequest {
        sound: TrySound::Default,
        name: "Synth".into(),
        place: Place::NewTrack,
        view: TryView::Browser,
        chord: false,
    })
    .unwrap();
    assert!(!c.hears_reference());
    assert!(c.take_notices().iter().any(|n| n.text.contains("a try")));
    c.drop_try();
    c.hear_reference(true).unwrap();
    c.insert_scene(0).unwrap();
    c.record_slot(track, 0).unwrap();
    assert!(!c.hears_reference());
    let notices = c.take_notices();
    assert!(notices.iter().any(|n| n.text.contains("a recording")));
    assert_eq!(
        c.sent
            .iter()
            .filter(|s| *s == "HearReference(None)")
            .count(),
        3,
        "the load, the try and the recording"
    );
    c.shutdown();
}

#[test]
fn the_choices_are_safe() {
    for (db, safe) in [
        (-6.0, -6.0),
        (12.0, -1.0),
        (-90.0, -40.0),
        (f32::NAN, -12.0),
    ] {
        let choices = MonitorChoices {
            dim_db: db,
            files: vec![PathBuf::from("a"); 9],
            ..MonitorChoices::default()
        };
        let choices = choices.checked();
        assert_eq!(
            (choices.dim_db, choices.files.len()),
            (safe, MAX_REFERENCES)
        );
    }
}
