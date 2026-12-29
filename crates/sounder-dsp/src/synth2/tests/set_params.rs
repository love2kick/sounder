//! One call for all values gives the same samples as a call for each value.

use super::*;

/// Set the `values` that are not there yet one by one: each value of an envelope sets all
/// envelopes, and each value of the matrix builds the matrix.
fn set_one_by_one(synth: &mut Synth2, values: &[f32]) {
    for (index, value) in values.iter().enumerate() {
        if synth.ramps.has_target(index, *value) {
            continue;
        }
        synth.set_param(index, *value);
        if (AMP_ENV..MOD_ENV + ENV_PARAMS).contains(&index) {
            synth.update_envelopes();
        }
        if (MATRIX..VOICE_MODE).contains(&index) || (SLOT_ON1..FX_SLOT1).contains(&index) {
            synth.build_matrix();
        }
    }
}

/// Give values with a matrix that moves the filter and the unison, and with effects that hold
/// sound.
fn moving_values() -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    let target = |index: usize| target_step(index).unwrap() as f32;
    for (slot, (source, index, amount)) in [
        (1.0, FILTER1 + CUTOFF, 0.4),
        (2.0, UNISON_SPREAD, 0.3),
        (4.0, FILTER1 + RESONANCE, 0.5),
    ]
    .into_iter()
    .enumerate()
    {
        values[slot_param(slot, SOURCE)] = source;
        values[slot_param(slot, TARGET)] = target(index);
        values[slot_param(slot, AMOUNT)] = amount;
    }
    for fx in [Fx::Chorus, Fx::Delay, Fx::Reverb] {
        values[fx.on_param()] = 1.0;
    }
    values
}

#[test]
fn one_call_for_all_values_gives_the_same_samples_as_one_for_each() {
    let start = moving_values();
    let mut other = start.clone();
    other[FILTER1 + CUTOFF] = 900.0;
    other[AMP_ENV + RELEASE] = 0.7;
    other[slot_param(0, AMOUNT)] = -0.2;
    other[slot_param(2, AMOUNT)] = 0.0;
    other[Fx::Delay.on_param()] = 0.0;
    other[Fx::Phaser.on_param()] = 1.0;
    let plain = defaults(&PARAMS);
    // More notes than voices: a voice in its fast release is there at each change.
    // The routes move an effect and the time of an envelope.
    let mods = ModPatch {
        routes: vec![
            Route::new(Source::Lfo(0), CHORUS_MIX as u16, 0.5),
            Route::new(Source::Velocity, (AMP_ENV + DECAY) as u16, 0.3),
        ],
        ..ModPatch::default()
    };
    let mut synths = [(); 2].map(|()| Synth2::with_mods(RATE, &start, &mods));
    // A change to the same values, to others, in the middle of the ramps, and back.
    let steps = [&start, &other, &other, &start, &plain, &plain, &other];
    for (n, values) in steps.into_iter().enumerate() {
        let frames = if n % 2 == 0 { 4_800 } else { 100 };
        let [one, each] = &mut synths;
        for synth in [&mut *one, &mut *each] {
            for voice in 0..20 {
                synth.note_on(40 + ((n * 7 + voice) % 40) as u8, 90);
            }
        }
        assert_eq!(render(one, frames), render(each, frames), "before step {n}");
        one.set_params(values);
        set_one_by_one(each, values);
        assert_eq!(one.params(), each.params());
        let sound = render(one, 2_400);
        assert!(peak(&sound.0) > 0.001, "step {n} is silent");
        assert_eq!(sound, render(each, 2_400), "after step {n}");
    }
}

#[test]
fn an_effect_that_comes_on_again_starts_empty() {
    let mut values = plain(&[(DELAY_FEEDBACK, 0.9), (Fx::Delay.on_param(), 1.0)]);
    values[AMP_ENV + RELEASE] = 0.001;
    let mut synth = Synth2::new(RATE, &values);
    synth.note_on(60, 100);
    left(&mut synth, 24_000);
    synth.note_off(60);
    left(&mut synth, 4_800);
    synth.set_param(Fx::Delay.on_param(), 0.0);
    left(&mut synth, 4_800);
    synth.set_param(Fx::Delay.on_param(), 1.0);
    assert!(
        peak(&left(&mut synth, 48_000)) < 1e-4,
        "the old echo sounds"
    );
}

/// Give the sound of three voice modes with held notes and echoes. `again` runs in the middle.
fn held_sound(mode: f32, again: impl Fn(&mut Synth2, &[f32])) -> Vec<f32> {
    let mut values = moving_values();
    values[VOICE_MODE] = mode;
    let mut synth = Synth2::new(RATE, &values);
    // More notes than voices: some voices are in their fast release.
    for note in 0..40 {
        synth.note_on(30 + note, 90);
    }
    let mut sound = left(&mut synth, 60);
    again(&mut synth, &values);
    sound.extend(left(&mut synth, 24_000));
    for note in 0..40 {
        synth.note_off(30 + note);
    }
    sound.extend(left(&mut synth, 9_600));
    again(&mut synth, &values);
    sound.extend(left(&mut synth, 24_000));
    sound
}

#[test]
fn the_same_values_again_change_no_held_note_and_no_echo() {
    for mode in [0.0, 1.0, 2.0] {
        let steady = held_sound(mode, |_, _| {});
        assert!(peak(&steady[20_000..24_000]) > 0.01);
        assert!(peak(&steady[50_000..]) > 0.001, "the echoes sound");
        let again = held_sound(mode, |synth, values| synth.set_params(values));
        assert!(steady == again, "all values, mode {mode}");
        // Automation sets one value again and again.
        let switches = [VOICE_MODE, Fx::Delay.on_param(), Fx::Reverb.on_param()];
        let one = held_sound(mode, |synth, values| {
            for index in switches {
                synth.set_param(index, values[index]);
            }
        });
        assert!(steady == one, "one value, mode {mode}");
    }
}

#[test]
fn another_voice_mode_releases_the_held_notes() {
    let mut values = defaults(&PARAMS);
    values[AMP_ENV + RELEASE] = 0.01;
    let mut synth = Synth2::new(RATE, &values);
    synth.note_on(60, 100);
    assert!(peak(&left(&mut synth, 9_600)) > 0.01);
    values[VOICE_MODE] = 1.0;
    synth.set_params(&values);
    left(&mut synth, 4_800);
    assert!(peak(&left(&mut synth, 4_800)) < 1e-4, "the note sounds");
}
