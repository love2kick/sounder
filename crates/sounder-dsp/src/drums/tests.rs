use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn machine() -> DrumMachine {
    DrumMachine::new(RATE, &defaults(params()), Default::default())
}

fn peak(machine: &mut DrumMachine, frames: usize) -> f32 {
    (0..frames)
        .map(|_| machine.next_frame().0.abs())
        .fold(0.0, f32::max)
}

fn note(pad: usize) -> u8 {
    FIRST_NOTE + pad as u8
}

#[test]
fn params_have_pad_names_and_default_map() {
    let list = params();
    assert_eq!(list.len(), PARAM_COUNT);
    assert_eq!(list[pad_param(2, TUNE)].name, "Pad 3 Tune");
    assert_eq!(list[VOLUME].name, "Volume");
    let machine = machine();
    assert_eq!(machine.pad_for_note(36), Some(0));
    assert_eq!(machine.pad_for_note(51), Some(15));
    assert_eq!(machine.pad_for_note(52), None);
}

/// D-2: a hit is a note that starts a voice. A silent pad, a pad without a
/// sample and a note of no pad give no hit.
#[test]
fn the_hits_are_the_pads_that_sound() {
    let mut machine = machine();
    machine.set_param(mute_param(1), 1.0);
    machine.set_param(pad_param(2, VOICE), Voice::Sample.value());
    for pad in 0..4 {
        machine.note_on(note(pad), 100);
    }
    machine.note_on(100, 100);
    assert_eq!(machine.take_pad_hits(), 0b1001);
    assert_eq!(machine.take_pad_hits(), 0, "each hit comes one time");
    machine.set_param(solo_param(3), 1.0);
    machine.note_on(note(0), 100);
    assert_eq!(machine.take_pad_hits(), 0, "another pad has a solo");
    machine.test_note_on(note(1), 100, NoteOffsets::default());
    assert_eq!(machine.take_pad_hits(), 0b10, "a click plays a muted pad");
    // The closed hat stops the open hat: only the closed hat is a new hit.
    machine.set_param(solo_param(3), 0.0);
    machine.note_on(note(10), 100);
    machine.take_pad_hits();
    machine.note_on(note(6), 100);
    assert_eq!(machine.take_pad_hits(), 1 << 6);
}

#[test]
fn each_synthesized_voice_makes_sound_and_ends() {
    for voice in Voice::ALL.into_iter().skip(1) {
        let mut machine = machine();
        machine.set_param(pad_param(0, VOICE), voice.value());
        machine.note_on(36, 127);
        let level = peak(&mut machine, 4_800);
        assert!(level > 0.05 && level < 2.0, "{voice:?}: {level}");
        assert!(
            (0..RATE as usize * 8).all(|_| machine.next_frame().0.is_finite()),
            "{voice:?}"
        );
        assert_eq!(machine.active_voices(), 0, "{voice:?} ended");
    }
}

/// A tone of 440 Hz for `seconds` on pad 1, held at full level by the sustain.
fn tone_machine(seconds: f32) -> DrumMachine {
    let frames = (seconds * RATE) as usize;
    let tone = (0..frames)
        .map(|n| 0.5 * (std::f32::consts::TAU * 440.0 * n as f32 / RATE).sin())
        .collect();
    let sample = AudioBuffer::new(RATE as u32, vec![tone]);
    let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
    samples[0] = Some(Arc::new(sample));
    let mut values = defaults(params());
    values[pad_param(0, VOICE)] = Voice::Sample.value();
    DrumMachine::new(RATE, &values, samples)
}

fn render(machine: &mut DrumMachine, frames: usize) -> (Vec<f32>, Vec<f32>) {
    (0..frames).map(|_| machine.next_frame()).unzip()
}

#[test]
fn only_a_machine_without_a_voice_skips_frames() {
    let (mut full, mut skipping) = (tone_machine(0.1), tone_machine(0.1));
    for machine in [&mut full, &mut skipping] {
        machine.note_on(36, 127);
        assert!(!machine.skip_silence_frames(64));
        render(machine, 48_000);
        // The volume moves in the silence.
        machine.set_param(VOLUME, -9.0);
    }
    render(&mut full, 64);
    assert!(skipping.skip_silence_frames(64));
    full.note_on(36, 127);
    skipping.note_on(36, 127);
    assert_eq!(render(&mut full, 2_000), render(&mut skipping, 2_000));
}

#[test]
fn a_pitch_offset_changes_the_pitch_of_its_hit() {
    for (pitch, expected) in [(0, 440.0), (12, 880.0), (-12, 220.0), (7, 659.3)] {
        let mut machine = tone_machine(2.0);
        let offsets = NoteOffsets {
            pitch,
            ..Default::default()
        };
        machine.note_on_offsets(36, 127, offsets);
        let (left, _) = render(&mut machine, 9_600);
        let found = crate::analysis::detect_pitch(&left[2_400..], RATE).unwrap();
        assert!((found / expected - 1.0).abs() < 0.01, "{pitch}: {found}");
    }
}

#[test]
fn pan_and_decay_offsets_add_to_the_pad() {
    let hit = |pan: i8, decay: i8| {
        let mut machine = tone_machine(4.0);
        machine.set_param(pad_param(0, PAN), 0.5);
        machine.set_param(pad_param(0, DECAY), 0.4);
        let offsets = NoteOffsets {
            pan,
            decay,
            ..Default::default()
        };
        machine.note_on_offsets(36, 127, offsets);
        let (left, right) = render(&mut machine, 48_000);
        let level = |s: &[f32]| crate::analysis::rms(&s[..4_800]);
        let end = left.iter().rposition(|s| s.abs() > 0.005).unwrap_or(0);
        (level(&left), level(&right), end)
    };
    let (left, right, _) = hit(-50, 0);
    assert!((left - right).abs() < 1e-6, "back in the middle");
    let (left, right, _) = hit(100, 0);
    assert!(left < 1e-6 && right > 0.1, "at most hard right");
    let (.., plain) = hit(0, 0);
    let (.., half) = hit(0, -50);
    let ratio = plain as f32 / half as f32;
    assert!((ratio - 2.0).abs() < 0.1, "half the decay: {ratio}");
}

#[test]
fn a_new_hit_keeps_the_changes_of_the_hits_that_sound() {
    // Pad 1 and pad 2 have the same tone. The second hit has other changes.
    let play = |second: Option<NoteOffsets>| {
        let mut machine = tone_machine(2.0);
        let first = NoteOffsets {
            pitch: 5,
            pan: -100,
            decay: 100,
        };
        machine.note_on_offsets(36, 127, first);
        let mut out = render(&mut machine, 1_000).0;
        if let Some(offsets) = second {
            // The second hit is on the right only: the left is the first hit alone.
            machine.set_param(pad_param(1, VOICE), Voice::Kick.value());
            machine.note_on_offsets(37, 127, offsets);
        }
        out.extend(render(&mut machine, 4_000).0);
        // An edit of the level reaches both hits and keeps their pans.
        machine.set_param(pad_param(0, LEVEL), -6.0);
        out.extend(render(&mut machine, 1_000).0);
        out
    };
    let alone = play(None);
    let both = play(Some(NoteOffsets {
        pitch: -7,
        pan: 100,
        decay: -100,
    }));
    let error = (alone.iter().zip(&both)).fold(0.0_f32, |e, (a, b)| e.max((a - b).abs()));
    assert!(error < 1e-6, "{error}");
}

#[test]
fn kick_pitch_follows_tune() {
    let crossings = |tune: f32| {
        let mut machine = machine();
        machine.set_param(pad_param(0, TUNE), tune);
        machine.set_param(pad_param(0, DECAY), 5.0);
        machine.note_on(36, 127);
        // Skip the pitch drop.
        peak(&mut machine, 9_600);
        let samples: Vec<f32> = (0..48_000).map(|_| machine.next_frame().0).collect();
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    };
    let base = crossings(0.0);
    let octave = crossings(12.0);
    assert!((48..=53).contains(&base), "{base}");
    assert!((96..=106).contains(&octave), "{octave}");
}

#[test]
fn sample_pad_plays_sample_forward_and_reverse() {
    let ramp: Vec<f32> = (0..1_000).map(|n| n as f32 / 1_000.0).collect();
    let buffer = Arc::new(AudioBuffer::new(48_000, vec![ramp]));
    let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
    samples[0] = Some(buffer);
    let mut values = defaults(params());
    values[pad_param(0, VOICE)] = Voice::Sample.value();
    values[pad_param(0, SUSTAIN)] = 1.0;
    values[pad_param(0, PAN)] = 0.0;
    let mut machine = DrumMachine::new(RATE, &values, samples.clone());
    machine.note_on(36, 127);
    let forward: Vec<f32> = (0..1_000).map(|_| machine.next_frame().0).collect();
    assert!(forward[500] > forward[100]);
    assert_eq!(machine.active_voices(), 0, "the sample ended");
    values[pad_param(0, REVERSE)] = 1.0;
    let mut machine = DrumMachine::new(RATE, &values, samples);
    machine.note_on(36, 127);
    let reverse: Vec<f32> = (0..1_000).map(|_| machine.next_frame().0).collect();
    assert!(reverse[100] > reverse[500]);
}

/// A new sample of pad 1 fades its hit out without a click, and pad 2 plays on.
#[test]
fn a_new_sample_ends_only_the_hits_of_its_pad() {
    let tone = |step: f32| {
        let wave = (0..48_000).map(|n| (n as f32 * step).sin() * 0.5);
        Arc::new(AudioBuffer::new(RATE as u32, vec![wave.collect()]))
    };
    let values = crate::param::defaults(params());
    let second = tone(0.02);
    let machine = |values: &[f32], first: Option<&Arc<AudioBuffer>>| {
        let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
        samples[0] = first.cloned();
        samples[1] = Some(Arc::clone(&second));
        DrumMachine::new(RATE, values, samples)
    };
    // Pad 1 has a sample, or a synthesized voice and then its first sample.
    for (voice, old) in [(Voice::Sample, Some(tone(0.03))), (Voice::Kick, None)] {
        let [before, after] = [voice, Voice::Sample].map(|voice| {
            let mut values = values.clone();
            values[pad_param(0, VOICE)] = voice.value();
            values[pad_param(1, VOICE)] = Voice::Sample.value();
            values[pad_param(0, SUSTAIN)] = 1.0;
            values[pad_param(1, SUSTAIN)] = 1.0;
            values
        });
        let mut running = machine(&before, old.as_ref());
        let mut alone = machine(&before, old.as_ref());
        running.note_on(note(0), 127);
        for m in [&mut running, &mut alone] {
            m.note_on(note(1), 127);
            render(m, 700);
        }
        let new = tone(0.05);
        running.take_samples_from(&mut machine(&after, Some(&new)));
        crate::device::load_params(&mut running, &after);
        let (left, _) = render(&mut running, 4_800);
        let (other, _) = render(&mut alone, 4_800);
        let hit: Vec<f32> = left.iter().zip(&other).map(|(a, b)| a - b).collect();
        let steps = hit.windows(2).map(|w| (w[1] - w[0]).abs());
        let step = steps.fold(0.0, f32::max);
        assert!(step < 0.05, "{voice:?}: a click of {step}");
        assert!(hit[0].abs() > 0.0, "{voice:?}: the old hit plays");
        let rest = hit[1_000..].iter().fold(0.0_f32, |p, x| p.max(x.abs()));
        assert!(rest < 1e-4, "{voice:?}: the old hit still plays: {rest}");
        // The next hit plays the new sample.
        running.note_on(note(0), 127);
        assert!(peak(&mut running, 480) > 0.2);
        assert_eq!(Arc::strong_count(&new), 2);
    }
}

/// Two changes in one block: the hit fades with its own sample, and each old sample
/// leaves the machine at one of the next changes.
#[test]
fn old_samples_leave_the_machine() {
    let sample = || {
        let wave = vec![0.5; 48_000];
        Arc::new(AudioBuffer::new(RATE as u32, vec![wave]))
    };
    let mut values = crate::param::defaults(params());
    values[pad_param(0, VOICE)] = Voice::Sample.value();
    values[pad_param(0, SUSTAIN)] = 1.0;
    let make = |sample: &Arc<AudioBuffer>| {
        let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
        samples[0] = Some(Arc::clone(sample));
        DrumMachine::new(RATE, &values, samples)
    };
    let [a, b, c] = [sample(), sample(), sample()];
    let mut running = make(&a);
    running.note_on(note(0), 127);
    let level = render(&mut running, 500).0[499];
    running.take_samples_from(&mut make(&b));
    running.take_samples_from(&mut make(&c));
    assert_eq!(Arc::strong_count(&b), 1, "nobody heard it");
    let next = render(&mut running, 1).0[0];
    assert!((next - level).abs() < 0.06 * level, "{level} {next}");
    render(&mut running, 4_800);
    // A change of something else takes the last old sample along.
    running.take_samples_from(&mut make(&c));
    assert_eq!(Arc::strong_count(&a), 1);
    assert_eq!(Arc::strong_count(&c), 2);
}

#[test]
fn pad_without_sample_is_silent() {
    let mut machine = machine();
    machine.set_param(pad_param(0, VOICE), Voice::Sample.value());
    machine.note_on(36, 127);
    assert_eq!(machine.active_voices(), 0);
}

#[test]
fn closed_hat_chokes_open_hat() {
    let mut machine = machine();
    machine.note_on(note(10), 127);
    peak(&mut machine, 480);
    assert_eq!(machine.active_voices(), 1);
    machine.note_on(note(6), 127);
    peak(&mut machine, 480);
    assert_eq!(machine.active_voices(), 1, "the open hat stopped in 3 ms");
    assert_eq!(
        machine
            .voices
            .iter()
            .find(|v| !v.amp.is_idle())
            .unwrap()
            .pad,
        6
    );
}

#[test]
fn same_pad_again_replaces_its_voice() {
    let mut machine = machine();
    machine.note_on(36, 127);
    peak(&mut machine, 480);
    machine.note_on(36, 127);
    peak(&mut machine, 480);
    assert_eq!(machine.active_voices(), 1);
}

#[test]
fn gate_pad_stops_at_note_end_and_one_shot_does_not() {
    let mut machine = machine();
    for pad in [0, 1] {
        machine.set_param(pad_param(pad, VOICE), Voice::Noise.value());
        machine.set_param(pad_param(pad, SUSTAIN), 1.0);
        machine.set_param(pad_param(pad, RELEASE), 0.005);
    }
    machine.set_param(pad_param(1, MODE), 1.0);
    machine.note_on(note(0), 127);
    machine.note_on(note(1), 127);
    peak(&mut machine, 4_800);
    machine.note_off(note(0));
    machine.note_off(note(1));
    peak(&mut machine, 4_800);
    let pads: Vec<usize> = machine
        .voices
        .iter()
        .filter(|v| !v.amp.is_idle())
        .map(|v| v.pad)
        .collect();
    // The one-shot pad is in its release (one decay of 0.3 s after the note start).
    assert!(!pads.contains(&1), "{pads:?}");
}

#[test]
fn velocity_changes_level() {
    let level = |velocity: u8| {
        let mut machine = machine();
        machine.note_on(36, velocity);
        peak(&mut machine, 4_800)
    };
    assert!(level(30) < level(127) * 0.6);
}

#[test]
fn pad_chain_output_and_send_are_separate() {
    let mut machine = machine();
    machine.set_param(pad_param(0, OUTPUT), 1.0);
    machine.set_param(pad_param(2, SEND), 0.5);
    machine.set_param(pad_param(2, SEND_TO), 0.0);
    machine.note_on(note(0), 127);
    machine.note_on(note(2), 127);
    let mut peaks = [0.0_f32; 3];
    for _ in 0..4_800 {
        let mut aux = [(0.0, 0.0); 2];
        let mut pads = [(0.0, 0.0); PADS];
        let main = machine.next_frame_pads(&mut aux, &mut pads);
        peaks[0] = peaks[0].max(main.0.abs());
        peaks[1] = peaks[1].max(aux[0].0.abs());
        peaks[2] = peaks[2].max(pads[0].0.abs());
        assert_eq!(pads[2], (0.0, 0.0), "the snare plays to the main output");
    }
    assert!(peaks[0] > 0.05, "the snare plays to the main output");
    assert!(peaks[1] > 0.02, "the snare send");
    assert!(peaks[2] > 0.05, "the kick plays to its pad chain");
}

#[test]
fn all_pads_at_once_stay_finite() {
    let mut machine = machine();
    for pad in 0..PADS {
        machine.note_on(note(pad), 127);
    }
    let level = peak(&mut machine, 48_000);
    // Pads 7, 9 and 11 are in one choke group: only the last one plays.
    assert!(
        machine
            .voices
            .iter()
            .all(|v| v.amp.is_idle() || ![6, 8].contains(&v.pad))
    );
    assert!(level.is_finite() && level < 16.0, "{level}");
}

#[test]
fn mute_params_come_after_the_volume() {
    // The migration to project format 26 (`sounder-model`) uses these numbers.
    let list = params();
    assert_eq!(VOLUME, 368, "the older indices stay");
    assert_eq!(list[mute_param(0)].name, "Pad 1 Mute");
    assert_eq!(list[solo_param(15)].name, "Pad 16 Solo");
    assert_eq!(solo_param(15), 400, "the older indices stay");
    assert_eq!(list[mute_param(3)].format(1.0), "On");
    assert_eq!(pad_of_param(pad_param(4, TUNE)), Some(4));
    assert_eq!(pad_of_param(VOLUME), None);
    assert_eq!(pad_of_param(solo_param(4)), Some(4));
    assert_eq!(pad_of_param(PARAM_COUNT), None);
}

/// The migration to project format 31 (`sounder-model`) uses this order.
#[test]
fn the_newer_pad_params_come_after_the_solos() {
    let list = params();
    assert_eq!(list.len(), PARAM_COUNT);
    let names: Vec<&str> = list[401..405].iter().map(|info| info.name).collect();
    let expected = [
        "Pad 1 End",
        "Pad 1 Pitch envelope",
        "Pad 1 Pitch envelope time",
        "Pad 2 End",
    ];
    assert_eq!(names, expected);
    let defaults: Vec<f32> = list[401..404].iter().map(|info| info.default).collect();
    assert_eq!(
        defaults,
        [1.0, 0.0, 0.1],
        "the migration has the same values"
    );
    for (index, info) in list.iter().enumerate() {
        let pad = pad_of_param(index).map(|pad| format!("Pad {} ", pad + 1));
        assert_eq!(pad.is_none(), index == VOLUME);
        assert!(info.name.starts_with(pad.as_deref().unwrap_or("Volume")));
        if let Some((pad, param)) = split_pad_param(index) {
            assert_eq!(pad_param(pad, param), index);
        }
    }
    assert_eq!(split_pad_param(mute_param(2)), None);
    assert_eq!(split_pad_param(VOLUME), None);
    assert_eq!(split_pad_param(PARAM_COUNT), None);
}

/// Render a hit of pad 1 with a ramp of 48000 frames from 0.2 to 0.7 as
/// its sample, so a level tells the place in the sample.
fn ramp_hit(changes: &[(usize, f32)]) -> Vec<f32> {
    let ramp = (0..48_000).map(|n| 0.2 + n as f32 / 96_000.0).collect();
    let mut samples: [Option<Arc<AudioBuffer>>; PADS] = Default::default();
    samples[0] = Some(Arc::new(AudioBuffer::new(48_000, vec![ramp])));
    let mut values = defaults(params());
    for (param, value) in [(VOICE, Voice::Sample.value()), (SUSTAIN, 1.0)]
        .iter()
        .chain(changes)
    {
        values[pad_param(0, *param)] = *value;
    }
    let mut machine = DrumMachine::new(RATE, &values, samples);
    machine.note_on(36, 127);
    let mut out = Vec::new();
    while machine.active_voices() > 0 && out.len() < 100_000 {
        out.push(machine.next_frame().0);
    }
    out
}

#[test]
fn a_pad_plays_the_part_between_the_start_and_the_end() {
    let full = ramp_hit(&[]);
    let part = ramp_hit(&[(START, 0.25), (END, 0.5)]);
    assert!((part.len() as i32 - 12_000).abs() <= 1, "{}", part.len());
    for at in [2_000, 6_000, 11_000] {
        assert!((part[at] - full[12_000 + at]).abs() < 1e-5, "{at}");
    }
    // The start is the first sound, also in reverse.
    let back = ramp_hit(&[(REVERSE, 1.0), (START, 0.25), (END, 0.5)]);
    assert!((back.len() as i32 - 12_000).abs() <= 1, "{}", back.len());
    let full_back = ramp_hit(&[(REVERSE, 1.0)]);
    for at in [2_000, 6_000, 11_000] {
        assert!((back[at] - full_back[12_000 + at]).abs() < 1e-5, "{at}");
    }
    // The order of the two does not matter, and an empty part is silent.
    for reverse in [0.0, 1.0] {
        let swapped = ramp_hit(&[(REVERSE, reverse), (START, 0.5), (END, 0.25)]);
        assert_eq!(swapped, if reverse > 0.0 { &back } else { &part }.clone());
        for place in [0.0, 0.4, 1.0] {
            let empty = ramp_hit(&[(REVERSE, reverse), (START, place), (END, place)]);
            assert!(empty.iter().all(|x| *x == 0.0), "{place}");
        }
    }
}

#[test]
fn the_end_of_the_part_has_no_click() {
    for changes in [
        vec![(END, 0.3)],
        vec![(END, 0.3), (REVERSE, 1.0)],
        vec![(END, 0.3), (TUNE, 12.0)],
        vec![(END, 0.3), (PITCH_AMOUNT, -12.0), (PITCH_TIME, 1.0)],
    ] {
        let out = ramp_hit(&changes);
        let last = out[out.len() - 2_000..].windows(2);
        let step = last.map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        // The fade of 96 frames makes the steps small.
        assert!(step < 0.02, "{changes:?}: {step}");
        assert!(out[out.len() - 2].abs() < 0.02, "{changes:?}");
    }
}

/// A change of the start, the end or the pitch envelope acts on the next hit.
#[test]
fn a_hit_that_sounds_keeps_its_part() {
    let play = |change: bool| {
        let mut machine = tone_machine(1.0);
        machine.note_on(36, 127);
        let mut out = render(&mut machine, 4_800).0;
        if change {
            for (param, value) in [(START, 0.8), (END, 0.01), (PITCH_AMOUNT, 24.0)] {
                machine.set_param(pad_param(0, param), value);
            }
        }
        out.extend(render(&mut machine, 48_000).0);
        out
    };
    assert_eq!(play(false), play(true));
}

#[test]
fn the_pitch_envelope_starts_at_its_amount_and_ends_at_the_tune() {
    for amount in [12.0, -12.0] {
        let mut machine = tone_machine(2.0);
        machine.set_param(pad_param(0, SUSTAIN), 1.0);
        machine.set_param(pad_param(0, PITCH_AMOUNT), amount);
        machine.set_param(pad_param(0, PITCH_TIME), 2.0);
        machine.note_on(36, 127);
        let start = render(&mut machine, 1_440).0;
        let pitch = crate::analysis::detect_pitch(&start, RATE).unwrap();
        let expected = 440.0 * (amount / 12.0).exp2();
        assert!((pitch / expected).log2().abs() < 0.12, "{amount}: {pitch}");

        let mut machine = tone_machine(2.0);
        machine.set_param(pad_param(0, PITCH_AMOUNT), amount);
        machine.set_param(pad_param(0, PITCH_TIME), 0.05);
        machine.note_on(36, 127);
        render(&mut machine, 4_800);
        assert_eq!(
            machine.voices[0].bend, 0.0,
            "it costs nothing after its end"
        );
        let end = render(&mut machine, 9_600).0;
        let pitch = crate::analysis::detect_pitch(&end, RATE).unwrap();
        assert!((pitch / 440.0 - 1.0).abs() < 0.01, "{amount}: {pitch}");
    }
}

/// The synthesized voices follow the pitch envelope, and the highest
/// values stay finite.
#[test]
fn each_synthesized_voice_follows_the_pitch_envelope() {
    for voice in Voice::ALL.into_iter().skip(1) {
        let play = |amount: f32, tune: f32| {
            let mut machine = machine();
            machine.set_param(pad_param(0, VOICE), voice.value());
            machine.set_param(pad_param(0, TUNE), tune);
            machine.set_param(pad_param(0, PITCH_AMOUNT), amount);
            machine.note_on(36, 127);
            render(&mut machine, 9_600).0
        };
        let same = play(24.0, 0.0) == play(0.0, 0.0);
        assert_eq!(same, voice == Voice::Noise, "{voice:?}");
        let loudest = play(48.0, 24.0).iter().fold(0.0_f32, |m, x| m.max(x.abs()));
        assert!(loudest.is_finite() && loudest < 4.0, "{voice:?}: {loudest}");
    }
}

#[test]
fn a_solo_silences_the_pads_without_a_solo_and_a_mute_wins() {
    let mut values = defaults(params());
    assert!(!PadMutes::of(&values).any());
    assert!(!PadMutes::of(&values[..=VOLUME]).any(), "an old project");
    values[solo_param(2)] = 1.0;
    values[solo_param(5)] = 1.0;
    values[mute_param(5)] = 1.0;
    let mutes = PadMutes::of(&values);
    assert!(mutes.any());
    let heard: Vec<usize> = (0..PADS).filter(|&pad| !mutes.silent()[pad]).collect();
    assert_eq!(heard, [2]);
}

#[test]
fn a_silent_pad_gets_no_new_hit_and_starts_again_with_the_next_one() {
    let mut machine = machine();
    machine.set_param(mute_param(0), 1.0);
    machine.note_on(note(0), 127);
    assert_eq!(peak(&mut machine, 4_800), 0.0);
    machine.set_param(mute_param(0), 0.0);
    assert_eq!(peak(&mut machine, 4_800), 0.0, "only the next hit sounds");
    machine.note_on(note(0), 127);
    assert!(peak(&mut machine, 4_800) > 0.05);
    // Two solos: these pads play, the others do not.
    machine.set_param(solo_param(2), 1.0);
    machine.set_param(solo_param(3), 1.0);
    for (pad, plays) in [(0, false), (2, true), (3, true), (4, false)] {
        peak(&mut machine, 48_000);
        machine.note_on(note(pad), 127);
        assert_eq!(peak(&mut machine, 4_800) > 0.02, plays, "pad {pad}");
    }
}

#[test]
fn a_mute_fades_the_hit_that_sounds_without_a_click() {
    for param in [mute_param(0), solo_param(9)] {
        let mut machine = tone_machine(2.0);
        machine.set_param(pad_param(0, SUSTAIN), 1.0);
        machine.note_on(note(0), 127);
        let before = render(&mut machine, 4_801).0;
        let step = |s: &[f32]| {
            s.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        let normal = step(&before[2_400..]);
        machine.set_param(param, 1.0);
        let after = render(&mut machine, 4_800).0;
        let joined = [&before[4_800..], &after[..]].concat();
        assert!(after[..48].iter().any(|s| s.abs() > 0.02), "a fade");
        assert!(step(&joined) < normal * 1.5, "no click");
        assert!(after[240..].iter().all(|s| s.abs() < 1e-3), "5 ms");
        assert_eq!(machine.active_voices(), 0);
    }
}

#[test]
fn a_silent_pad_does_not_choke() {
    let mut machine = machine();
    machine.set_param(mute_param(6), 1.0);
    let playing = |machine: &DrumMachine, pad: usize| {
        machine
            .voices
            .iter()
            .any(|v| v.pad == pad && !v.amp.is_idle())
    };
    machine.note_on(note(10), 127);
    peak(&mut machine, 480);
    machine.note_on(note(6), 127);
    peak(&mut machine, 480);
    assert!(playing(&machine, 10) && !playing(&machine, 6));
    // The test note sounds and does not choke.
    machine.test_note_on(note(6), 127, NoteOffsets::default());
    peak(&mut machine, 480);
    assert!(playing(&machine, 10) && playing(&machine, 6));
    // Without the mute, the closed hat chokes again.
    machine.set_param(mute_param(6), 0.0);
    machine.note_on(note(6), 127);
    peak(&mut machine, 480);
    assert!(!playing(&machine, 10));
}

#[test]
fn a_test_note_plays_a_silent_pad_and_other_mutes_do_not_stop_it() {
    let mut machine = machine();
    machine.set_param(mute_param(0), 1.0);
    machine.test_note_on(note(0), 127, NoteOffsets::default());
    machine.set_param(mute_param(1), 1.0);
    machine.set_param(solo_param(2), 1.0);
    assert!(peak(&mut machine, 4_800) > 0.05);
}

#[test]
fn a_mute_stops_the_pad_chain_output_and_the_send() {
    let mut machine = machine();
    machine.set_param(pad_param(0, OUTPUT), 1.0);
    machine.set_param(pad_param(0, SEND), 0.5);
    let level = |machine: &mut DrumMachine| {
        machine.note_on(note(0), 127);
        let mut peak = 0.0_f32;
        for _ in 0..4_800 {
            let mut aux = [(0.0, 0.0); 1];
            let mut pads = [(0.0, 0.0); PADS];
            machine.next_frame_pads(&mut aux, &mut pads);
            peak = peak.max(aux[0].0.abs()).max(pads[0].0.abs());
        }
        peak
    };
    assert!(level(&mut machine) > 0.05);
    machine.set_param(mute_param(0), 1.0);
    for _ in 0..480 {
        machine.next_frame();
    }
    assert_eq!(level(&mut machine), 0.0);
}

/// A new graph sets each value again: the hits that sound go on as without it.
#[test]
fn the_same_values_again_change_no_hit() {
    let mut machines = [(); 2].map(|()| machine());
    for call in 0..6 {
        for machine in &mut machines {
            for pad in 0..12 {
                machine.note_on(note((pad + call) % 16), 60 + pad as u8);
            }
        }
        let [first, second] = &mut machines;
        let values = first.params().to_vec();
        first.set_params(&values);
        assert_eq!(render(first, 1_000), render(second, 1_000));
    }
}
