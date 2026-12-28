use super::*;

fn note(on: f32, off: Option<f32>) -> VoiceTime {
    VoiceTime { pitch: 60, on, off }
}

#[test]
fn a_voice_walks_through_the_envelope_segments() {
    let times = [0.1, 0.2, 0.5];
    assert_eq!(envelope_place(times, note(0.05, None)), Some((0, 0.5)));
    let (segment, part) = envelope_place(times, note(0.2, None)).unwrap();
    assert_eq!(segment, 1);
    assert!((part - 0.5).abs() < 1e-5);
    assert_eq!(envelope_place(times, note(5.0, None)), Some((2, 1.0)));
    assert_eq!(envelope_place(times, note(5.0, Some(0.25))), Some((3, 0.5)));
    // After the release the voice is silent: no dot.
    assert_eq!(envelope_place(times, note(5.0, Some(0.6))), None);
}

#[test]
fn the_newest_voice_gives_the_envelope_level() {
    let voices = Voices {
        notes: vec![note(5.0, Some(0.25)), note(0.05, None)],
        time: 0.0,
        playing: false,
        tempo: 120.0,
    };
    let level = voices.newest_level([0.1, 0.2, 0.5], 0.6).unwrap();
    assert!((level - 0.5).abs() < 1e-5);
    assert_eq!(voices.envelope_places([0.1, 0.2, 0.5]).len(), 2);
    // A free LFO has one dot while a note is held, a retriggered LFO one for each held note.
    assert_eq!(voices.lfo_phases(2.0, false).len(), 1);
    assert_eq!(voices.lfo_phases(2.0, true), vec![0.1]);
    let quiet = Voices {
        notes: Vec::new(),
        time: 0.0,
        playing: false,
        tempo: 120.0,
    };
    assert!(quiet.lfo_phases(2.0, false).is_empty());
    assert!(quiet.newest_level([0.1, 0.2, 0.5], 0.6).is_none());
}
