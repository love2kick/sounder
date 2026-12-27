use super::theme::{contrast, luminance};
use super::*;
use eframe::egui::Rgba;

const BEAT: f64 = 960.0;

fn state(tempo: f64, signature: (u32, u32)) -> TempoState {
    let (numerator, denominator) = signature;
    let signature = TimeSignature::new(
        numerator.try_into().unwrap(),
        denominator.try_into().unwrap(),
    );
    TempoState::start(tempo, signature.unwrap())
}

fn heard(ticks: f64, state: TempoState) -> Heard {
    Heard {
        ticks,
        speed: state.tempo * BEAT / 60.0,
        state,
        loop_range: None,
    }
}

fn light(mode: LightMode, speed: LightSpeed) -> settings::LineLight {
    settings::LineLight {
        mode,
        speed,
        strength: 1.0,
        strobe_allowed: true,
        ..settings::LineLight::default()
    }
}

/// The starts of the flashes of two bars in ticks.
fn starts(tempo: f64, signature: (u32, u32), step: LightSpeed) -> Vec<f64> {
    let state = state(tempo, signature);
    let mut list: Vec<f64> = (0..f64::from(2 * state.signature.ticks_per_bar()) as u32)
        .step_by(30)
        .map(|tick| flash_at(f64::from(tick), tempo * BEAT / 60.0, &state, step).start)
        .collect();
    list.dedup();
    list
}

#[test]
fn the_flashes_are_on_the_beats_of_each_time_signature() {
    use LightSpeed::{Beat, HalfBar, HalfBeat};
    let bar =
        |step: f64, count: u32| -> Vec<f64> { (0..count).map(|i| f64::from(i) * step).collect() };
    assert_eq!(starts(120.0, (4, 4), Beat), bar(BEAT, 8));
    assert_eq!(starts(120.0, (4, 4), HalfBar), bar(2.0 * BEAT, 4));
    assert_eq!(starts(80.0, (4, 4), HalfBeat), bar(BEAT / 2.0, 16));
    // A bar of 3/4 has no half: one flash in each bar.
    assert_eq!(starts(120.0, (3, 4), Beat), bar(BEAT, 6));
    assert_eq!(starts(120.0, (3, 4), HalfBar), bar(3.0 * BEAT, 2));
    // 6/8 has two beats of three eighths.
    assert_eq!(starts(120.0, (6, 8), Beat), bar(1.5 * BEAT, 4));
    // 7/8: eighths at a slow tempo, 2 + 2 + 3 at a fast one.
    assert_eq!(starts(60.0, (7, 8), Beat), bar(BEAT / 2.0, 14));
    let groups = [0.0, 960.0, 1920.0, 3360.0, 4320.0, 5280.0];
    assert_eq!(starts(120.0, (7, 8), Beat), groups);
    // Too fast for three in a second: beats, then every second beat, then bars.
    assert_eq!(starts(140.0, (4, 4), HalfBeat), bar(BEAT, 8));
    assert_eq!(starts(180.0, (4, 4), Beat), bar(BEAT, 8), "3 in a second");
    assert_eq!(starts(300.0, (4, 4), HalfBeat), bar(2.0 * BEAT, 4));
    assert_eq!(starts(300.0, (3, 4), Beat), bar(3.0 * BEAT, 2));
    assert_eq!(starts(999.0, (2, 4), Beat), [0.0], "one in two bars");
    // The first beat of a bar is the strongest, and a count-in has beats too.
    let four = state(120.0, (4, 4));
    let gain = |ticks| flash_at(ticks, 1920.0, &four, Beat).gain;
    assert!(gain(0.0) > gain(BEAT));
    assert_eq!(gain(-4.0 * BEAT), 1.0);
    assert_eq!(flash_at(-10.0, 1920.0, &four, Beat).start, -BEAT);
    // The bars count from the last change of the time signature.
    let later = TempoState {
        bar_origin: 5_000.0,
        ..four
    };
    assert_eq!(flash_at(6_000.0, 1920.0, &later, Beat).start, 5_960.0);
}

#[test]
fn each_mode_has_its_form() {
    let level = |light: settings::LineLight, ticks: f64| {
        let place = heard(ticks, state(120.0, (4, 4)));
        let glow = LightShow::default().update(0.0, Some(&place), 0.0, &light);
        glow.unwrap().level
    };
    let pulse = light(LightMode::Pulse, LightSpeed::Beat);
    assert_eq!(level(pulse, 0.0), 1.0, "at once on the beat");
    assert_eq!(level(pulse, 90.0), 1.0, "one picture at 20 fps");
    assert!((level(pulse, BEAT) - 0.6).abs() < 1e-6);
    let falls: Vec<f32> = (0..9).map(|i| level(pulse, f64::from(i) * 110.0)).collect();
    assert!(falls.windows(2).all(|w| w[1] <= w[0]), "{falls:?}");
    assert!(falls[4] < 0.4 && falls[8] < 0.01, "{falls:?}");

    let strobe = light(LightMode::Strobe, LightSpeed::Beat);
    assert_eq!(level(strobe, 0.0), 1.0);
    assert_eq!(level(strobe, 0.12 * 1920.0), 0.0, "short");

    let four = state(120.0, (4, 4));
    let wave = |two_bars, ticks| wave_at(ticks, 1920.0, &four, two_bars).0;
    assert!((wave(false, 0.0) - 1.0).abs() < 1e-6);
    assert!((wave(false, BEAT) - 0.5).abs() < 1e-6);
    assert!(wave(false, 2.0 * BEAT) < 1e-6);
    assert!(wave(true, 4.0 * BEAT) < 1e-6);
    assert!((wave(true, 8.0 * BEAT) - 1.0).abs() < 1e-6);
    let breath = light(LightMode::Breathing, LightSpeed::Beat);
    assert_eq!(level(breath, 0.0), 0.0, "a start goes up softly");

    let half = settings::LineLight {
        strength: 0.5,
        ..pulse
    };
    assert_eq!(level(half, 0.0), 0.5);
    let mut show = LightShow::default();
    let place = heard(0.0, state(120.0, (4, 4)));
    let off = light(LightMode::Off, LightSpeed::Beat);
    assert_eq!(show.update(0.0, Some(&place), 0.0, &off), None);
    assert!(!show.is_fading());
    assert_eq!(preview(1.0, &off), None);
    assert_eq!(preview(2.0, &half).unwrap().level, 0.5);
    assert_eq!(preview(1.4, &strobe).unwrap().level, 0.0);
}

/// G-1: the picture depends on the position, not on the number of frames.
#[test]
fn a_slow_window_shows_the_same_light() {
    for mode in [LightMode::Pulse, LightMode::Breathing, LightMode::Strobe] {
        let light = light(mode, LightSpeed::Beat);
        let state = state(130.0, (4, 4));
        let run = |fps: u32| -> Vec<f32> {
            let mut show = LightShow::default();
            (0..=10 * fps)
                .map(|i| {
                    let now = f64::from(i) / f64::from(fps);
                    let place = heard(now * state.tempo * BEAT / 60.0, state);
                    show.update(now, Some(&place), 0.0, &light).unwrap().level
                })
                .collect()
        };
        let fast = run(60);
        // "Breathing" goes up from 0 in the first half second.
        for (i, slow) in run(15).into_iter().enumerate().skip(10) {
            assert!((slow - fast[4 * i]).abs() < 1e-3, "{mode:?} frame {i}");
        }
    }
}

#[test]
fn a_stop_goes_back_to_the_theme_in_the_stop_time() {
    let light = light(LightMode::Pulse, LightSpeed::Beat);
    let mut show = LightShow::default();
    let place = heard(0.0, state(120.0, (4, 4)));
    assert_eq!(
        show.update(1.0, Some(&place), 0.0, &light).unwrap().level,
        1.0
    );
    assert_eq!(show.update(1.1, None, 0.0, &light).unwrap().level, 1.0);
    assert!(show.is_fading());
    let half = show.update(1.25, None, 0.0, &light).unwrap().level;
    assert!((half - 0.5).abs() < 1e-3);
    assert_eq!(show.update(1.41, None, 0.0, &light), None);
    assert!(!show.is_fading(), "no more frames");
    assert_eq!(show.update(9.0, None, 0.0, &light), None);
    assert!(!show.is_fading());
}

/// Run `seconds` of `show` at 60 frames per second with the positions of
/// `place`, and give the levels.
fn film(
    light: &settings::LineLight,
    seconds: f64,
    mut place: impl FnMut(f64) -> Option<Heard>,
) -> Vec<f32> {
    let mut show = LightShow::default();
    (0..(seconds * 60.0) as u32)
        .map(|i| {
            let now = f64::from(i) / 60.0;
            let glow = show.update(now, place(now).as_ref(), 0.0, light);
            glow.map_or(0.0, |glow| glow.level)
        })
        .collect()
}

/// Check that the levels have at most three flashes in each second. A flash
/// is a rise of a tenth of the full light (the limit of WCAG 2.3.1).
fn assert_calm(levels: &[f32], what: &str) {
    let mut rises = Vec::new();
    let (mut low, mut high, mut rising) = (levels[0], levels[0], false);
    for (i, &level) in levels.iter().enumerate() {
        if rising {
            high = high.max(level);
            if level < high - 0.1 {
                (rising, low) = (false, level);
            }
        } else {
            low = low.min(level);
            if level >= low + 0.1 {
                (rising, high) = (true, level);
                rises.push(i);
            }
        }
    }
    for four in rises.windows(4) {
        // One frame and the inexact clock.
        assert!(four[3] - four[0] >= 57, "{what}: flashes at {four:?}");
    }
}

/// G-6: the limit of three flashes in one second, for all modes, speeds,
/// tempos and time signatures, and with loops, jumps and fast starts.
#[test]
fn no_mode_flashes_more_than_three_times_in_a_second() {
    for mode in [LightMode::Pulse, LightMode::Strobe, LightMode::Breathing] {
        for speed in [LightSpeed::HalfBar, LightSpeed::Beat, LightSpeed::HalfBeat] {
            let light = light(mode, speed);
            for tempo in [60.0, 90.0, 140.0, 179.0, 181.0, 240.0, 300.0, 999.0] {
                for signature in [(4, 4), (3, 4), (6, 8), (7, 8), (1, 4), (5, 16)] {
                    let what = format!("{mode:?} {speed:?} {tempo} {signature:?}");
                    let state = state(tempo, signature);
                    let rate = tempo * BEAT / 60.0;
                    let plain = film(&light, 12.0, |now| Some(heard(now * rate, state)));
                    assert_calm(&plain, &what);
                    assert!(plain.iter().any(|&level| level > 0.5), "{what}: dark");
                    for length in [0.25 * BEAT, 0.7 * BEAT, BEAT, 5.0 * BEAT] {
                        let looped = film(&light, 8.0, |now| {
                            Some(Heard {
                                loop_range: Some((0.0, length)),
                                ..heard((now * rate) % length, state)
                            })
                        });
                        assert_calm(&looped, &format!("{what} loop {length}"));
                    }
                    // A click into the ruler, again and again.
                    for period in [0.12, 0.3, 0.55] {
                        let jumps = film(&light, 8.0, |now| {
                            let count = (now / period).floor();
                            let start = (count * 7.0 % 5.0) * 4.0 * BEAT;
                            Some(heard(start + (now - count * period) * rate, state))
                        });
                        assert_calm(&jumps, &format!("{what} jumps {period}"));
                        let starts = film(&light, 8.0, |now| {
                            let time = now % period;
                            (time < 0.6 * period).then(|| heard(time * rate, state))
                        });
                        assert_calm(&starts, &format!("{what} starts {period}"));
                    }
                }
            }
        }
    }
}

/// G-2: a scrub goes to the color of the theme, one jump and a loop do not.
#[test]
fn a_scrub_is_dark_and_a_loop_is_not_a_jump() {
    let light = light(LightMode::Pulse, LightSpeed::Beat);
    let state = state(120.0, (4, 4));
    let scrub = film(&light, 6.0, |now| {
        let place = if now < 3.0 {
            (now * 10.0).floor() * 3_000.0
        } else {
            (now - 3.0) * 1920.0
        };
        Some(heard(place, state))
    });
    let dark = &scrub[60..180];
    assert!(dark.iter().all(|&level| level < 0.01), "{dark:?}");
    assert!(scrub[240..].contains(&1.0), "the light comes back");
    let looped = film(&light, 6.0, |now| {
        Some(Heard {
            loop_range: Some((0.0, 4.0 * BEAT)),
            ..heard((now * 1920.0) % (4.0 * BEAT), state)
        })
    });
    // The first beat of each round, at 120 BPM each 2 seconds.
    for frame in [0, 121, 241] {
        assert!(looped[frame] > 0.99, "frame {frame}");
    }
    let jump = film(&light, 3.0, |now| {
        let place = if now < 1.4 { now } else { now + 6.6 };
        Some(heard(place * 1920.0, state))
    });
    assert!(jump[85] > 0.9, "a jump to a bar shows it at once");
}

#[test]
fn the_loudness_sets_the_strength_slowly() {
    let light = settings::LineLight {
        follow_loudness: true,
        ..light(LightMode::Pulse, LightSpeed::Beat)
    };
    let place = heard(0.0, state(120.0, (4, 4)));
    let mut show = LightShow::default();
    let mut level = |now, db| show.update(now, Some(&place), db, &light).unwrap().level;
    assert!((level(0.0, -6.0) - 1.0).abs() < 1e-6);
    let next = level(0.05, -48.0);
    assert!(next > 0.9, "{next}: no flicker");
    assert!(level(5.0, -48.0) < 0.12);
}

/// G-3, G-6: in each theme and with each accent, a lighter line has more
/// contrast than the line of the theme, and no line is a saturated red.
#[test]
fn the_colors_stay_clear_and_soft_in_all_themes() {
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        let mut lights = Vec::new();
        for accent in Accent::ALL {
            let visuals = theme::visuals(theme, accent);
            let base = visuals.widgets.noninteractive.bg_stroke.color;
            assert_eq!(line_color(theme, accent, 0.0), base, "the exact color");
            let mut last = contrast(base, visuals.panel_fill);
            for step in 1_u8..=20 {
                let color = line_color(theme, accent, f32::from(step) / 20.0);
                let now = contrast(color, visuals.panel_fill);
                assert!(now >= last - 0.02, "{theme:?} {accent:?} {step}");
                last = last.max(now);
                let rgb = Rgba::from(color);
                let red = rgb.r() / (rgb.r() + rgb.g() + rgb.b());
                assert!(red < 0.8, "{theme:?} {accent:?}: {red}");
            }
            lights.push(luminance(line_color(theme, accent, 1.0)));
        }
        let [low, high] = [f32::min, f32::max].map(|f| lights.iter().copied().reduce(f));
        assert!(high.unwrap() - low.unwrap() < 0.02, "{theme:?}: {lights:?}");
    }
    let mut saved = Settings::default();
    saved.line_light.color = LightColor::EachBar;
    let bar = |bar| color(Glow { level: 1.0, bar }, &saved);
    assert_ne!(bar(1), bar(2));
    assert_eq!(bar(-1), bar(5), "a count-in has colors too");
}
