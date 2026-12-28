use sounder_dsp::effects::{clipper, limiter};
use sounder_model::{InstrumentKind, Note, SendModel};

use super::super::tests::{mix_frames, wait_render};

use sounder_engine::{ChannelTarget, DeviceKind, TrackId};
use sounder_model::TrackModel;

use super::{Controller, RangeBounce};

use crate::controller::{ClipRef, DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

const BAR: f64 = 3_840.0;

/// Make a synth track with notes in bars 1 to 4, the effects of `kinds`
/// and a send to a return track.
fn song(kinds: &[DeviceKind]) -> (Controller, TrackId) {
    let mut c = offline_controller();
    // A tempo that puts the bar lines between two frames.
    c.set_tempo(133.7);
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
    let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
    let clip = c.insert_timeline_midi_clip(track, 0.0, 4.0 * BAR).unwrap();
    let notes = (0..16)
        .map(|n| Note::new(f64::from(n) * 960.0, 700.0, 48 + (n % 5) as u8, 100))
        .collect();
    c.set_notes(ClipRef::Timeline(clip), notes, "Notes")
        .unwrap();
    for kind in kinds {
        c.insert_device(
            ChannelTarget::Track(track),
            None,
            &DeviceChoice::Builtin(*kind),
        )
        .unwrap();
    }
    let ret = c.add_return("FX");
    let model = c.project.track_mut(track).unwrap();
    model.channel.volume = 0.6;
    model.channel.pan = -0.3;
    model.sends = vec![SendModel {
        target: ret,
        level: 0.5,
        pre_fader: false,
    }];
    (c, track)
}

fn bounce(start: f64, end: f64, in_place: bool, tail: bool) -> RangeBounce {
    RangeBounce {
        start: start * BAR,
        end: end * BAR,
        in_place,
        tail,
    }
}

/// The largest difference of two renders, with its frame, and the peak of the first.
fn difference(a: &[f32], b: &[f32]) -> (f32, usize, f32) {
    let peak = a.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let length = a.len().min(b.len());
    assert!(length > 48_000, "{length}");
    let (at, error) = (0..length)
        .map(|n| (n, (a[n] - b[n]).abs()))
        .fold((0, 0.0), |m, e| if e.1 > m.1 { e } else { m });
    (error, at, peak)
}

/// B8: the song sounds the same after a bounce in place, with a device
/// that has latency, a delay with a tail, a fader, a pan and a send. One
/// undo brings all back.
#[test]
fn a_bounce_in_place_keeps_the_sound_with_latency_and_tail() {
    let (mut c, track) = song(&[DeviceKind::Delay]);
    let limiter = c
        .insert_device(
            ChannelTarget::Track(track),
            None,
            &DeviceChoice::Builtin(DeviceKind::Limiter),
        )
        .unwrap();
    // The limiter stays under its ceiling: only its latency acts.
    c.set_device_param(limiter, limiter::CEILING, 0.0).unwrap();
    let before = mix_frames(&mut c, "bounce-before");
    let count = c.project.tracks().len();
    for range in [bounce(1.0, 2.0, true, true), bounce(2.0, 3.5, true, true)] {
        assert_eq!(c.bounce_range(&[track], range), Ok(1));
        wait_render(&mut c);
    }
    let after = mix_frames(&mut c, "bounce-after");
    let (error, at, peak) = difference(&before, &after);
    assert!(peak > 0.05, "{peak}");
    // Only the end of the tail under the level of `find_tails` is not there.
    assert!(error < 5e-5, "{error} at {at}, peak {peak}");

    let tracks = c.project().tracks();
    let audio: Vec<&TrackModel> = tracks.iter().filter(|t| !t.is_midi()).collect();
    assert_eq!(audio.len(), 2, "the tails overlap: two audio tracks");
    assert!(
        audio
            .iter()
            .all(|t| t.devices.is_empty() && !t.channel.mute)
    );
    let source = c.project().track(track).unwrap();
    assert_eq!(source.devices.len(), 2, "the source keeps its devices");
    let map = c.tempo_timeline(48_000.0);
    let range = bounce(1.0, 3.5, true, true);
    assert!(source.clips.iter().all(|clip| !range.has(clip, &map)));

    c.undo().unwrap();
    c.undo().unwrap();
    assert_eq!(c.project().tracks().len(), count);
    assert_eq!(c.project().track(track).unwrap().clips.len(), 1);
    assert_eq!(mix_frames(&mut c, "bounce-undone"), before);
}

/// B8: the bounce to a new track is the live signal of the range after the
/// devices. The new track is muted and the source does not change.
#[test]
fn a_bounce_to_a_new_track_is_the_live_signal_and_starts_on_its_frame() {
    let (mut c, track) = song(&[DeviceKind::Clipper]);
    let device = c.project().track(track).unwrap().devices[0].id;
    c.set_device_param(device, clipper::GAIN, 18.0).unwrap();
    c.set_device_param(device, clipper::OVERSAMPLING, 1.0)
        .unwrap();
    let live = mix_frames(&mut c, "live");
    c.bounce_range(&[track], bounce(1.0, 3.0, false, false))
        .unwrap();
    wait_render(&mut c);
    let tracks = c.project().tracks();
    assert_eq!(tracks.len(), 2);
    let (source, audio) = (&tracks[0], &tracks[1]);
    assert_eq!(source.clips.len(), 1, "the source stays");
    assert!(audio.channel.mute && !audio.is_midi());
    assert_eq!(audio.name, format!("{} (bounce)", source.name));
    assert_eq!(audio.clips[0].start(), BAR);
    let end = audio.clips[0].end(c.settings.tempo);
    assert!((end - 3.0 * BAR).abs() < 1.0, "no tail: {end}");

    // Only the audio plays: it is the live signal in bars 2 and 3.
    let id = audio.id;
    assert_eq!(mix_frames(&mut c, "muted"), live, "the song is the same");
    c.project.track_mut(id).unwrap().channel.mute = false;
    c.project.track_mut(track).unwrap().channel.mute = true;
    let solo = mix_frames(&mut c, "solo");
    let map = c.tempo_timeline(48_000.0);
    let frame = |bar: f64| map.ticks_to_samples(bar * BAR) as usize;
    // The note of bar 1 rings into the range for less than half a second.
    let (from, to) = ((frame(1.0) + 24_000) * 2, (frame(3.0) - 480) * 2);
    let (error, at, peak) = difference(&live[from..to], &solo[from..to]);
    assert!(error < peak * 2e-3, "{error} at {at}, peak {peak}");
    assert!(solo[..(frame(1.0) - 2) * 2].iter().all(|s| *s == 0.0));
}

/// B8: a bounce in place never uses the devices two times, and it tells
/// why a track cannot take part.
#[test]
fn a_bounce_tells_why_it_does_not_work() {
    let (mut c, track) = song(&[]);
    let empty = c.bounce_range(&[track], bounce(8.0, 9.0, true, true));
    assert!(empty.unwrap_err().contains("nothing to render"));
    let short = c.bounce_range(&[track], bounce(1.0, 1.0, true, true));
    assert!(short.unwrap_err().contains("too short"));
    let group = c.group_tracks(&[track]).unwrap();
    let grouped = c.bounce_range(&[group], bounce(0.0, 1.0, true, true));
    assert!(grouped.unwrap_err().contains("is a group"));
    // The group renders its members to a new track.
    assert_eq!(
        c.bounce_range(&[group], bounce(0.0, 1.0, false, true)),
        Ok(1)
    );
    wait_render(&mut c);
    assert!(
        c.project()
            .tracks()
            .iter()
            .any(|t| t.name.ends_with("(bounce)"))
    );

    // A note over the range start does not play in the bounce: a notice tells it.
    c.take_notices();
    c.bounce_range(&[track], bounce(0.0625, 0.5, true, true))
        .unwrap();
    wait_render(&mut c);
    let texts: Vec<String> = c.take_notices().into_iter().map(|n| n.text).collect();
    assert!(
        texts.iter().any(|t| t.starts_with("1 notes start")),
        "{texts:?}"
    );
}

/// B8: a later bounce of the same track goes on the audio track of the
/// first one when it has room, and all bounces of a call are one undo step.
#[test]
fn bounces_share_the_audio_track_and_the_undo_step() {
    let (mut c, a) = song(&[]);
    let b = c.duplicate_track(a).unwrap();
    c.bounce_range(&[a, b], bounce(0.0, 1.0, true, false))
        .unwrap();
    wait_render(&mut c);
    assert_eq!(c.project().tracks().len(), 4);
    c.bounce_range(&[a, b], bounce(2.0, 3.0, true, false))
        .unwrap();
    wait_render(&mut c);
    let audio: Vec<usize> = c
        .project()
        .tracks()
        .iter()
        .filter(|t| !t.is_midi())
        .map(|t| t.clips.len())
        .collect();
    assert_eq!(audio, [2, 2]);
    c.undo().unwrap();
    c.undo().unwrap();
    assert_eq!(c.project().tracks().len(), 2);
    assert_eq!(c.project().track(a).unwrap().clips.len(), 1);
}

/// A freeze and a bounce keep a track over the ceiling as it is: the
/// output limiter of the mix is not in the render of a track.
#[test]
fn a_render_of_a_loud_track_has_no_limiter() {
    let (mut c, track) = song(&[DeviceKind::Utility]);
    let device = c.project().track(track).unwrap().devices[0].id;
    let gain = sounder_engine::device_params(DeviceKind::Utility)
        .iter()
        .position(|p| p.name == "Gain")
        .unwrap();
    c.set_device_param(device, gain, 24.0).unwrap();
    c.bounce_range(&[track], bounce(0.0, 1.0, false, false))
        .unwrap();
    wait_render(&mut c);
    let clip = &c.project().tracks()[1].clips[0];
    let sounder_model::TimelineContent::Audio(audio) = &clip.content else {
        panic!("an audio clip");
    };
    let sounder_model::ClipSource::Memory(buffer) = &audio.clip.source else {
        panic!("audio in memory");
    };
    let left = buffer.channel(0).unwrap();
    let peak = left.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    assert!(peak > 1.1, "{peak}");
}
