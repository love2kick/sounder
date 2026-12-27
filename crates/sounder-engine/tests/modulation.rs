//! Modulators move parameters in an offline render.
//!
//! An LFO moves the filter cutoff of a synth: the sound gets brighter and
//! darker in the rhythm of the LFO. An envelope follower with a side-chain
//! from a drum track lowers the volume of a bass track on each hit.

use std::convert::Infallible;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::modulator::{follower, lfo};
use sounder_dsp::param::defaults;
use sounder_engine::{ClipParams, ClipSource, EngineSettings, RenderSettings, device_params};
use sounder_model::{
    AudioTimelineClip, AutomationTarget, ChannelTarget, ClipModel, DeviceKind, InstrumentKind,
    InstrumentModel, MidiArrangementClip, MidiClip, Note, Project, Sidechain, Tap, TimelineContent,
    TrackId,
};

const RATE: u32 = 48_000;

/// Two bars at 4/4 and 120 BPM: 4 seconds.
const TWO_BARS: f64 = 960.0 * 8.0;

/// Render the two bars of `project`. Give the left channel.
fn render(project: &Project) -> Vec<f32> {
    let range = RenderSettings {
        sample_rate: RATE,
        start: 0.0,
        end: TWO_BARS,
        tail_seconds: 0.0,
        limiter: false,
        workers: 0,
    };
    let mut left = Vec::new();
    let Ok(_) = sounder_engine::render(
        project,
        &EngineSettings::default(),
        &range,
        |block| {
            left.extend(block.iter().step_by(2));
            Ok::<(), Infallible>(())
        },
        |_| {},
    );
    left
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// Give the brightness of a part: the level of the first difference over the level.
fn brightness(samples: &[f32]) -> f32 {
    let diff: Vec<f32> = samples.windows(2).map(|w| w[1] - w[0]).collect();
    rms(&diff) / rms(samples)
}

/// Give the samples of the window of 0.1 s around `seconds`.
fn around(samples: &[f32], seconds: f32) -> &[f32] {
    let center = (seconds * RATE as f32) as usize;
    let half = RATE as usize / 20;
    &samples[center - half..center + half]
}

/// A project with a classic synth that holds one saw note for two bars, and
/// an LFO (a square at 1 Hz) on the cutoff with `amount`.
fn synth_with_lfo(amount: f32) -> Project {
    let mut params = defaults(&sounder_dsp::synth::PARAMS);
    params[sounder_dsp::synth::WAVEFORM] = 1.0;
    params[sounder_dsp::synth::CUTOFF] = 800.0;
    let mut project = Project::new();
    let track = project.add_midi_track(
        "synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth,
            params,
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
        }),
    );
    let note = Note {
        start: 0.0,
        length: TWO_BARS,
        pitch: 45,
        velocity: 100,
        ..Note::default()
    };
    let clip = MidiClip::new(vec![note], TWO_BARS, false);
    project.add_clip(
        track,
        "note",
        None,
        TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::new(clip),
            start: 0.0,
            length: TWO_BARS,
            offset: 0.0,
        }),
    );
    let mut lfo_params = defaults(&lfo::PARAMS);
    lfo_params[lfo::SHAPE] = 4.0; // square: +1 in the first half of each cycle
    lfo_params[lfo::RATE] = 1.0;
    let lfo = project
        .add_device(ChannelTarget::Track(track), DeviceKind::Lfo, lfo_params)
        .expect("the test project is valid");
    project
        .set_modulation(
            lfo,
            AutomationTarget::Instrument(sounder_dsp::synth::CUTOFF),
            Some(amount),
        )
        .expect("the test project is valid");
    project
}

#[test]
fn an_lfo_moves_the_cutoff_of_a_synth() {
    let still = render(&synth_with_lfo(0.0));
    let moved = render(&synth_with_lfo(0.4));
    for cycle in 1..3 {
        let high = cycle as f32 + 0.25;
        let low = cycle as f32 + 0.75;
        let (a, b) = (
            brightness(around(&still, high)),
            brightness(around(&still, low)),
        );
        assert!((a / b - 1.0).abs() < 0.1, "no LFO: the same sound, {a} {b}");
        let (a, b) = (
            brightness(around(&moved, high)),
            brightness(around(&moved, low)),
        );
        assert!(
            a > 1.5 * b,
            "the LFO opens the filter in the first half: {a} {b}"
        );
    }
}

/// The modulator of an old EQ moves the frequency in the old range: a full
/// upward movement of the low band stops at 1 kHz, and not at 20 kHz.
#[test]
fn a_modulator_moves_an_old_eq_in_its_old_range() {
    use sounder_dsp::effects::eq;
    let song = |old: bool, (freq, amount): (f32, f32)| {
        let mut project = synth_with_lfo(0.0);
        let mut params = defaults(&eq::PARAMS);
        (params[eq::POINT[0].freq], params[eq::POINT[0].gain]) = (freq, 18.0);
        let id = project
            .add_device(ChannelTarget::Master, DeviceKind::Eq, params)
            .unwrap();
        project.device_mut(id).unwrap().old_ranges = old;
        let mut square = defaults(&lfo::PARAMS);
        square[lfo::SHAPE] = 4.0;
        square[lfo::RATE] = 0.01; // the first half of a cycle: +1
        let lfo = project
            .add_device(ChannelTarget::Master, DeviceKind::Lfo, square)
            .unwrap();
        let target = AutomationTarget::Device(id, eq::POINT[0].freq);
        project.set_modulation(lfo, target, Some(amount)).unwrap();
        render(&project)
    };
    let last = |samples: Vec<f32>| rms(around(&samples, 3.0));
    let expected = last(song(false, (1_000.0, 0.0)));
    let old = last(song(true, (100.0, 1.0)));
    let new = last(song(false, (100.0, 1.0)));
    assert!((old / expected - 1.0).abs() < 0.01, "{old} {expected}");
    assert!(new > 1.05 * expected, "{new} {expected}");
}

/// The modulator of an old saturator moves the curve in the old range: a full
/// movement up from the first curve is the fourth one, and not the eighth one.
#[test]
fn a_modulator_moves_the_curve_of_an_old_saturator_in_its_old_range() {
    use sounder_dsp::effects::saturator;
    let song = |old: bool, curve: f32, amount: f32| {
        let mut project = synth_with_lfo(0.0);
        let mut params = defaults(&saturator::PARAMS);
        params[saturator::CURVE] = curve;
        // The free curve is silent here.
        params[saturator::POINT..].fill(0.0);
        let id = project
            .add_device(ChannelTarget::Master, DeviceKind::Saturator, params)
            .unwrap();
        project.device_mut(id).unwrap().old_ranges = old;
        let mut square = defaults(&lfo::PARAMS);
        square[lfo::SHAPE] = 4.0;
        square[lfo::RATE] = 0.01; // the first half of a cycle: +1
        let lfo = project
            .add_device(ChannelTarget::Master, DeviceKind::Lfo, square)
            .unwrap();
        let target = AutomationTarget::Device(id, saturator::CURVE);
        project.set_modulation(lfo, target, Some(amount)).unwrap();
        render(&project)
    };
    let last = |samples: &[f32]| rms(around(samples, 3.0));
    let fold = last(&song(false, 3.0, 0.0));
    let free = last(&song(false, 7.0, 0.0));
    let (old, new) = (last(&song(true, 0.0, 1.0)), last(&song(false, 0.0, 1.0)));
    assert!(fold > 0.05 && free < 1e-4, "{fold} {free}");
    assert!((old / fold - 1.0).abs() < 0.01, "{old} {fold}");
    assert!(new < 1e-4, "{new}");
}

/// The modulator of an old filter moves the type in the old range: a full movement up from
/// the low-pass is the notch, and not the vowel.
#[test]
fn a_modulator_moves_the_type_of_an_old_filter_in_its_old_range() {
    use sounder_dsp::effects::{auto_filter, filter};
    for (kind, infos, cutoff) in [
        (DeviceKind::Filter, &filter::PARAMS[..], filter::CUTOFF),
        (
            DeviceKind::AutoFilter,
            &auto_filter::PARAMS[..],
            auto_filter::CUTOFF,
        ),
    ] {
        let song = |old: bool, step: f32, amount: f32| {
            let mut project = synth_with_lfo(0.0);
            let mut params = defaults(infos);
            (params[filter::TYPE], params[cutoff]) = (step, 60.0);
            let id = project
                .add_device(ChannelTarget::Master, kind, params)
                .unwrap();
            project.device_mut(id).unwrap().old_ranges = old;
            let mut square = defaults(&lfo::PARAMS);
            square[lfo::SHAPE] = 4.0;
            square[lfo::RATE] = 0.01; // the first half of a cycle: +1
            let lfo = project
                .add_device(ChannelTarget::Master, DeviceKind::Lfo, square)
                .unwrap();
            let target = AutomationTarget::Device(id, filter::TYPE);
            project.set_modulation(lfo, target, Some(amount)).unwrap();
            render(&project)
        };
        let last = |samples: &[f32]| rms(around(samples, 3.0));
        let (notch, vowel) = (last(&song(false, 3.0, 0.0)), last(&song(false, 6.0, 0.0)));
        let (old, new) = (last(&song(true, 0.0, 1.0)), last(&song(false, 0.0, 1.0)));
        assert!((notch / vowel - 1.0).abs() > 0.1, "{notch} {vowel}");
        assert!((old / notch - 1.0).abs() < 0.01, "{old} {notch}");
        assert!((new / vowel - 1.0).abs() < 0.01, "{new} {vowel}");
    }
}

/// The automation of a point that an old project does not have works on its
/// short value list, and the point is silent without it.
#[test]
fn automation_moves_a_new_point_of_an_eq_with_an_old_value_list() {
    use sounder_dsp::effects::eq;
    use sounder_model::{AutomationLane, AutomationOwner, AutomationPoint};
    let mut project = synth_with_lfo(0.0);
    let old = defaults(&eq::PARAMS)[..11].to_vec();
    let id = project
        .add_device(ChannelTarget::Master, DeviceKind::Eq, old)
        .unwrap();
    let plain = render(&project);
    let mut lanes = Vec::new();
    for (index, value) in [
        (eq::POINT[6].state, eq::STATE_ON),
        (eq::POINT[6].gain, 12.0),
    ] {
        let mut lane = AutomationLane::new(AutomationTarget::Device(id, index));
        lane.envelope.insert(AutomationPoint::new(0.0, value));
        lanes.push(lane);
    }
    *project.lanes_mut(AutomationOwner::Master).unwrap() = lanes;
    let boosted = render(&project);
    let level = |samples: &[f32]| rms(around(samples, 2.0));
    assert!(level(&boosted) > 1.1 * level(&plain));
}

/// A clip of one channel with the samples `samples`.
fn audio_clip(project: &mut Project, track: TrackId, samples: Vec<f32>) {
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![samples]));
    let frames = buffer.frames() as u64;
    let clip = ClipModel {
        source: ClipSource::Memory(buffer),
        sample_rate: RATE,
        params: ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(frames, 0.0, RATE as f32)
        },
    };
    project.add_clip(
        track,
        "audio",
        None,
        TimelineContent::Audio(AudioTimelineClip::new(clip)),
    );
}

/// A project with a drum track (a burst each half second, silent in the
/// mix) and a bass track (a constant sine) with an envelope follower on the
/// drums that lowers the bass volume by `amount`.
fn ducking(amount: f32) -> Project {
    let mut project = Project::new();
    let drums = project.add_track("drums");
    let hits = (0..RATE as usize * 4)
        .map(|i| {
            let n = i % (RATE as usize / 2);
            if n < 2_400 {
                0.8 * ((n as f32) * 0.37).sin()
            } else {
                0.0
            }
        })
        .collect();
    audio_clip(&mut project, drums, hits);
    project
        .track_mut(drums)
        .expect("the test project is valid")
        .channel
        .volume = 0.0;
    let bass = project.add_track("bass");
    let sine = (0..RATE as usize * 4)
        .map(|i| 0.5 * (std::f32::consts::TAU * 110.0 * i as f32 / RATE as f32).sin())
        .collect();
    audio_clip(&mut project, bass, sine);
    let mut params = defaults(device_params(DeviceKind::EnvelopeFollower));
    params[follower::ATTACK] = 0.001;
    params[follower::RELEASE] = 0.05;
    let follower = project
        .add_device(
            ChannelTarget::Track(bass),
            DeviceKind::EnvelopeFollower,
            params,
        )
        .expect("the test project is valid");
    project
        .set_sidechain(
            follower,
            Some(Sidechain {
                track: drums,
                tap: Tap::PreFx,
            }),
        )
        .expect("the test project is valid");
    project
        .set_modulation(follower, AutomationTarget::Volume, Some(amount))
        .expect("the test project is valid");
    project
}

#[test]
fn an_envelope_follower_on_the_drums_ducks_the_bass() {
    let still = render(&ducking(0.0));
    let ducked = render(&ducking(-0.6));
    // A hit starts at each half second and lasts 50 ms.
    let hit = |samples: &[f32], second: f32| {
        let start = ((second + 0.01) * RATE as f32) as usize;
        rms(&samples[start..start + 1_440])
    };
    let gap = |samples: &[f32], second: f32| {
        let start = ((second + 0.35) * RATE as f32) as usize;
        rms(&samples[start..start + 4_800])
    };
    for second in [1.0, 1.5, 2.0, 2.5] {
        let (a, b) = (hit(&still, second), gap(&still, second));
        assert!(
            (a / b - 1.0).abs() < 0.05,
            "no amount: the bass stays, {a} {b}"
        );
        let (a, b) = (hit(&ducked, second), gap(&ducked, second));
        assert!(a < 0.3 * b, "the bass is lower on each hit: {a} {b}");
        assert!(
            (b / gap(&still, second) - 1.0).abs() < 0.05,
            "the bass comes back"
        );
    }
}

#[test]
fn an_lfo_on_the_master_moves_the_master_volume() {
    let mut project = Project::new();
    let track = project.add_track("sine");
    let sine = (0..RATE as usize * 4)
        .map(|i| 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / RATE as f32).sin())
        .collect();
    audio_clip(&mut project, track, sine);
    let mut params = defaults(&lfo::PARAMS);
    params[lfo::SHAPE] = 4.0;
    let lfo = project
        .add_device(ChannelTarget::Master, DeviceKind::Lfo, params)
        .unwrap();
    // The square is +1 in the first half of each second: the volume goes to the bottom.
    project
        .set_modulation(lfo, AutomationTarget::Volume, Some(-1.0))
        .unwrap();
    let out = render(&project);
    for second in [1.0, 2.0] {
        assert!(
            rms(around(&out, second + 0.25)) < 1e-3,
            "silent in the first half"
        );
        assert!(
            rms(around(&out, second + 0.75)) > 0.3,
            "loud in the second half"
        );
    }
}

/// An auto pan, a chorus or a phaser with the mark of an old project keeps its old range and its
/// jumps: a full movement up from the first shape is the seventh one, and not the drawn one.
#[test]
fn a_modulator_moves_an_old_lfo_effect_as_before() {
    use sounder_dsp::effects::{auto_pan, ensemble, phaser};
    let song = |kind: DeviceKind, values: &[(usize, f32)], target: Option<usize>, old: bool| {
        let mut project = synth_with_lfo(0.0);
        let mut params = defaults(sounder_engine::device_params(kind));
        for (index, value) in values {
            params[*index] = *value;
        }
        let id = project
            .add_device(ChannelTarget::Master, kind, params)
            .unwrap();
        project.device_mut(id).unwrap().old_ranges = old;
        let mut square = defaults(&lfo::PARAMS);
        square[lfo::SHAPE] = 4.0;
        square[lfo::RATE] = 3.0;
        let lfo = project
            .add_device(ChannelTarget::Master, DeviceKind::Lfo, square)
            .unwrap();
        if let Some(index) = target {
            let target = AutomationTarget::Device(id, index);
            project.set_modulation(lfo, target, Some(1.0)).unwrap();
        }
        render(&project)
    };
    // The drawn shape is silent here. The LFO never goes down from the first shape.
    let silent = [
        (auto_pan::POINT_COUNT, 1.0),
        (auto_pan::FIRST_POINT + 1, 0.0),
    ];
    let last = |old: bool| {
        let samples = song(DeviceKind::AutoPan, &silent, Some(auto_pan::SHAPE), old);
        (samples.chunks(480))
            .map(rms)
            .filter(|level| *level < 1e-4)
            .count()
    };
    let (old, new) = (last(true), last(false));
    assert!(new > old + 100, "{new} {old}");
    for (kind, index) in [
        (DeviceKind::Chorus, ensemble::MODE),
        (DeviceKind::Phaser, phaser::MODE),
        (DeviceKind::Phaser, phaser::STAGES),
    ] {
        let play = |target, old| song(kind, &[], target, old);
        assert_eq!(play(None, false), play(None, true));
        // The fades of 10 ms are the difference.
        assert_ne!(play(Some(index), false), play(Some(index), true));
    }
}
