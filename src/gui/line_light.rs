//! The light of the lines: while the music plays, the lines between the parts
//! of the window move with it (Settings → Appearance).
//!
//! [`LightShow`] gives the brightness for the heard position ([`Heard`]). It
//! calculates it from the position, not from the frames, so a slow window
//! shows the same light with fewer pictures. [`set_color`] keeps the color of
//! the frame, and only the lines that ask for it move:
//!
//! - [`show_panel`] and [`show_sized_panel`]: the borders of the panels.
//! - [`separator`]: the lines between the parts of the bars.
//! - [`stroke`]: the lines that the views paint.
//!
//! All other parts keep the line color of the theme: frames of controls,
//! displays, timeline grids, menus, windows and the panels of the devices.
//!
//! # Safety for the eyes
//!
//! Flashes can cause seizures. "Pulse" and "Strobe" make at most three
//! flashes in one second ([`MIN_PERIOD`]): at a fast tempo they leave out
//! beats, and [`LightShow`] also stops flashes that come too early through
//! short loops, jumps and tempo changes. A color never goes to a saturated red.

use std::f32::consts::TAU;
use std::sync::Arc;

use eframe::egui::{self, Color32, InnerResponse, Response, Stroke, Ui};
use sounder_core::time::{TICKS_PER_QUARTER, TempoState, TimeSignature};

use super::theme::{self, Palette};
use crate::controller::Heard;
use crate::settings::{self, Accent, LightColor, LightMode, LightSpeed, Settings, Theme};

/// The shortest time between two flashes in seconds.
const MIN_PERIOD: f64 = 1.0 / 3.0;

/// The part of [`MIN_PERIOD`] that the measured time of two flashes can be too
/// short: the clock of the audio blocks is not exact.
const JITTER: f64 = 0.02;

/// The shortest wave of "Breathing" in seconds: faster ones take more bars.
const MIN_WAVE: f64 = 1.2;

/// The time that a pulse stays bright in seconds: each beat has a bright
/// picture also at 20 frames per second.
const HOLD: f32 = 0.05;

/// The longest pulse in seconds, with the hold.
const LONGEST_PULSE: f32 = 0.7;

/// The bright time and the full time of a flash of "Strobe" in seconds.
const STROBE: [f32; 2] = [0.06, 0.11];

/// The time to the color of the theme after a stop, in seconds.
const STOP_TIME: f32 = 0.3;

/// The difference to the expected position that is a jump, in seconds.
const JUMP: f64 = 0.15;

/// Two jumps or starts in this time are a scrub, in seconds: the light goes off until
/// the position runs for this time.
const SCRUB_TIME: f64 = 0.5;

/// The time to turn the light off and on around a scrub, in seconds.
const SCRUB_FADE: f32 = 0.2;

/// The fastest change of "Breathing" for each second: a jump gives no flash.
const WAVE_SPEED: f32 = 3.0;

/// The master levels in dB (RMS) for the lowest and the full light of
/// "Follow the loudness".
const LOUDNESS_DB: [f32; 2] = [-36.0, -12.0];

/// The part of the strength that a silent master leaves.
const QUIET: f32 = 0.1;

/// The times of the smoothing of the loudness in seconds: up and down.
const LOUDNESS_TIMES: [f32; 2] = [0.3, 0.8];

/// A pulse or a flash: its start and its strength.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flash {
    /// The start in ticks.
    start: f64,
    /// The ticks to the next flash.
    length: f64,
    /// The brightness at the start, from 0 to 1.
    gain: f32,
    /// The number of its bar.
    bar: i64,
}

/// Give the last flash at `ticks`. `speed` is the ticks in each second.
///
/// The flashes are on the beats of the bar, and the first one of a bar is the
/// strongest. The beat of 6/8, 9/8 and 12/8 has three eighths. Steps that are
/// shorter than [`MIN_PERIOD`] become longer: first beats, then more beats, then
/// bars. The last step of a bar is never shorter than the others, so 7/8 with
/// steps of two eighths has the groups 2 + 2 + 3.
fn flash_at(ticks: f64, speed: f64, state: &TempoState, step: LightSpeed) -> Flash {
    let signature = state.signature;
    let bar = f64::from(signature.ticks_per_bar());
    let note = f64::from(signature.ticks_per_beat());
    let count = signature.numerator();
    let compound = signature.denominator() >= 8 && count >= 6 && count.is_multiple_of(3);
    let (beat, part) = if compound {
        (3.0 * note, note)
    } else {
        (note, note / 2.0)
    };
    let beats = (bar / beat).round();
    let shortest = (MIN_PERIOD - 1e-6) * speed;
    let mut length = match step {
        LightSpeed::HalfBeat => part,
        LightSpeed::Beat => beat,
        LightSpeed::HalfBar if beats % 2.0 == 0.0 => bar / 2.0,
        LightSpeed::HalfBar => bar,
    };
    while length < shortest && length < bar {
        length = if length < beat { beat } else { 2.0 * length };
    }
    // The position of an exact beat can be a little smaller than the beat.
    let place = ticks - state.bar_origin + 1e-3;
    let index = (place / bar).floor();
    let number = |index: f64| state.first_bar as i64 + index as i64;
    if length >= bar {
        let mut bars = 1.0;
        while bars * bar < shortest {
            bars *= 2.0;
        }
        let first = (index / bars).floor() * bars;
        return Flash {
            start: state.bar_origin + first * bar,
            length: bars * bar,
            gain: 1.0,
            bar: number(first),
        };
    }
    let start = index * bar;
    let steps = (bar / length + 1e-6).floor();
    let step = ((place - start) / length).floor().min(steps - 1.0);
    let offset = step * length;
    let gain = if step == 0.0 {
        1.0
    } else if (offset / beat).fract() < 1e-6 {
        0.6
    } else {
        0.35
    };
    Flash {
        start: state.bar_origin + start + offset,
        length: if step == steps - 1.0 {
            bar - offset
        } else {
            length
        },
        gain,
        bar: number(index),
    }
}

/// Give the brightness of a flash `since` seconds after its start. `length` is
/// the time to the next flash in seconds.
fn flash_level(mode: LightMode, since: f32, length: f32) -> f32 {
    if mode == LightMode::Strobe {
        let [bright, full] = STROBE;
        return egui::remap_clamp(since, bright..=full, 1.0..=0.0);
    }
    let end = (0.9 * length).min(LONGEST_PULSE);
    egui::remap_clamp(since, HOLD..=end.max(2.0 * HOLD), 1.0..=0.0).powi(2)
}

/// Give the brightness of the wave of "Breathing" at `ticks` and the number of
/// the bar in its middle. The peak is at the start of a bar.
fn wave_at(ticks: f64, speed: f64, state: &TempoState, two_bars: bool) -> (f32, i64) {
    let bar = f64::from(state.signature.ticks_per_bar());
    let mut bars = if two_bars { 2.0 } else { 1.0 };
    while bars * bar < MIN_WAVE * speed {
        bars *= 2.0;
    }
    let place = (ticks - state.bar_origin) / (bars * bar);
    let middle = place.round();
    let level = 0.5 + 0.5 * ((place - middle) as f32 * TAU).cos();
    (level, state.first_bar as i64 + (middle * bars) as i64)
}

/// The light of the lines in a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glow {
    /// The brightness, from 0 to 1.
    pub level: f32,
    /// The number of the bar that gives the color with [`LightColor::EachBar`].
    pub bar: i64,
}

/// The state of the moving lines.
#[derive(Debug, Default)]
pub struct LightShow {
    /// The light of the last frame.
    glow: Option<Glow>,
    /// The time and the position of the last frame that heard music.
    last: Option<(f64, f64)>,
    /// The flash that shows, and its time.
    flash: Option<(Flash, f64)>,
    /// The start of the last flash that came too early.
    skipped: Option<f64>,
    /// The times of the last three flashes, the newest first.
    times: [Option<f64>; 3],
    /// The time of the last jump of the position or the last start.
    jump: Option<f64>,
    /// The end of the dark time after a scrub.
    dark_until: Option<f64>,
    /// The part of the light that a scrub leaves, from 0 to 1.
    gate: f32,
    /// The wave of the last frame.
    wave: f32,
    /// The smoothed loudness, from 0 to 1.
    loudness: f32,
    /// The time and the brightness at the stop.
    stop: Option<(f64, f32)>,
}

impl LightShow {
    /// Move the light to the time `now` in seconds and give it, or `None` for
    /// the color of the theme.
    ///
    /// `heard` is the place in the music, or `None` while nothing plays.
    /// `level_db` is the RMS level of the master.
    pub fn update(
        &mut self,
        now: f64,
        heard: Option<&Heard>,
        level_db: f32,
        light: &settings::LineLight,
    ) -> Option<Glow> {
        self.glow = match heard.filter(|_| light.mode != LightMode::Off) {
            Some(heard) => Some(self.play(now, heard, level_db, light)),
            None => self.fade(now),
        };
        self.glow
    }

    /// Tell if the light fades after a stop: it needs the next frame.
    pub fn is_fading(&self) -> bool {
        self.stop.is_some()
    }

    /// Give the light after a stop: it goes to the color of the theme.
    fn fade(&mut self, now: f64) -> Option<Glow> {
        self.last = None;
        self.flash = None;
        let glow = self.glow.filter(|glow| glow.level > 0.0);
        let Some(glow) = glow else {
            self.stop = None;
            return None;
        };
        let (start, level) = *self.stop.get_or_insert((now, glow.level));
        let part = (now - start) as f32 / STOP_TIME;
        if part >= 1.0 {
            self.stop = None;
            return None;
        }
        let level = level * (1.0 - part);
        Some(Glow { level, ..glow })
    }

    /// Give the light at the place `heard`.
    fn play(
        &mut self,
        now: f64,
        heard: &Heard,
        level_db: f32,
        light: &settings::LineLight,
    ) -> Glow {
        let started = self.last.is_none();
        let (last, position) = self
            .last
            .replace((now, heard.ticks))
            .unwrap_or((now, heard.ticks));
        self.stop = None;
        let seconds = (now - last) as f32;
        if started {
            self.wave = 0.0;
            self.note_jump(now);
        } else {
            self.watch_jumps(now, now - last, position, heard);
        }
        let dark = self.dark_until.is_some_and(|until| now < until);
        let step = seconds / SCRUB_FADE;
        self.gate = if started {
            f32::from(u8::from(!dark))
        } else {
            (self.gate + if dark { -step } else { step }).clamp(0.0, 1.0)
        };

        let [low, high] = LOUDNESS_DB;
        let loud = egui::remap_clamp(level_db, low..=high, QUIET..=1.0);
        let [up, down] = LOUDNESS_TIMES;
        let time = if loud > self.loudness { up } else { down };
        self.loudness = if started {
            loud
        } else {
            loud + (self.loudness - loud) * (-seconds / time).exp()
        };

        let (level, bar) = if light.mode == LightMode::Breathing {
            let (level, bar) = wave_at(heard.ticks, heard.speed, &heard.state, light.two_bars);
            // A loop that is shorter than a wave would flicker: half the light.
            let short = |(start, end): (f64, f64)| {
                heard.ticks < end && end - start < MIN_WAVE * heard.speed
            };
            let level = if heard.loop_range.is_some_and(short) {
                0.5
            } else {
                level
            };
            let far = WAVE_SPEED * seconds;
            self.wave = level.clamp(self.wave - far, self.wave + far);
            (self.wave, bar)
        } else {
            self.flashes(now, position, heard, light)
        };
        let loudness = if light.follow_loudness {
            self.loudness
        } else {
            1.0
        };
        Glow {
            level: level * self.gate * loudness * light.strength,
            bar,
        }
    }

    /// Find a jump of the position in the `seconds` after the frame at the
    /// position `before`, and the scrub of many jumps.
    fn watch_jumps(&mut self, now: f64, seconds: f64, before: f64, heard: &Heard) {
        // The position waits for the audio thread: it did not jump.
        if heard.ticks == before {
            return;
        }
        let back = before + seconds * heard.speed - heard.ticks;
        // The way back at the end of a loop is not a jump.
        let away = heard.loop_range.map_or(back, |(start, end)| {
            let rounds = (back / (end - start)).round().max(0.0);
            back - rounds * (end - start)
        });
        if away.abs() > JUMP * heard.speed {
            self.note_jump(now);
        }
    }

    /// Note a jump or a start at `now`. The second one in a short time is a scrub.
    fn note_jump(&mut self, now: f64) {
        if (self.jump.replace(now)).is_some_and(|jump| now - jump < SCRUB_TIME) {
            self.dark_until = Some(now + SCRUB_TIME);
        }
    }

    /// Give the brightness of "Pulse" and "Strobe", and the number of the bar.
    /// `before` is the position of the last frame.
    fn flashes(
        &mut self,
        now: f64,
        before: f64,
        heard: &Heard,
        light: &settings::LineLight,
    ) -> (f32, i64) {
        let next = flash_at(heard.ticks, heard.speed, &heard.state, light.speed);
        let since = (heard.ticks - next.start) / heard.speed;
        let time = now - since;
        // A loop of one beat comes back to the same flash.
        let back = heard.ticks < before - JITTER * heard.speed;
        if back {
            self.skipped = None;
        }
        let shows = !back
            && self
                .flash
                .is_some_and(|(flash, _)| flash.start == next.start);
        if !shows && self.skipped != Some(next.start) {
            let early =
                |old: Option<f64>, period: f64| old.is_some_and(|old| time - old < period - JITTER);
            // One pause can be a little short, three of them are one second.
            if early(self.times[0], MIN_PERIOD) || early(self.times[2], 3.0 * MIN_PERIOD) {
                self.skipped = Some(next.start);
            } else {
                self.skipped = None;
                self.times.rotate_right(1);
                self.times[0] = Some(time);
                self.flash = Some((next, time));
            }
        }
        let Some((flash, time)) = self.flash else {
            return (0.0, next.bar);
        };
        // The position gives the time. After a left out flash the old one falls on.
        let since = if flash.start == next.start && self.skipped.is_none() {
            since
        } else {
            now - time
        };
        let length = (flash.length / heard.speed) as f32;
        let level = flash_level(light.mode, since as f32, length);
        (flash.gain * level, flash.bar)
    }
}

/// Give the light of the preview in the settings at `now` in seconds: a song
/// with 120 BPM in 4/4.
pub fn preview(now: f64, light: &settings::LineLight) -> Option<Glow> {
    let state = TempoState::start(120.0, TimeSignature::default());
    let speed = 2.0 * f64::from(TICKS_PER_QUARTER);
    let ticks = now * speed;
    let (level, bar) = match light.mode {
        LightMode::Off => return None,
        LightMode::Breathing => wave_at(ticks, speed, &state, light.two_bars),
        LightMode::Pulse | LightMode::Strobe => {
            let flash = flash_at(ticks, speed, &state, light.speed);
            let since = ((ticks - flash.start) / speed) as f32;
            let length = (flash.length / speed) as f32;
            let level = flash.gain * flash_level(light.mode, since, length);
            (level, flash.bar)
        }
    };
    let level = level * light.strength;
    Some(Glow { level, bar })
}

/// Give the color of the lines for `glow` with the settings `saved`.
pub fn color(glow: Glow, saved: &Settings) -> Color32 {
    let accent = match saved.line_light.color {
        LightColor::Accent => saved.accent,
        LightColor::EachBar => {
            let index = glow.bar.rem_euclid(Accent::ALL.len() as i64);
            Accent::ALL[index as usize]
        }
    };
    line_color(saved.theme, accent, glow.level)
}

/// Give the color of the lines of `theme` with the brightness `level`: from the
/// color of the theme (0) to the light of `accent` (1).
fn line_color(theme: Theme, accent: Accent, level: f32) -> Color32 {
    let visuals = theme::visuals(theme, accent);
    let base = visuals.widgets.noninteractive.bg_stroke.color;
    base.lerp_to_gamma(
        Palette::of(&visuals).line_light(accent),
        level.clamp(0.0, 1.0),
    )
}

fn color_id() -> egui::Id {
    egui::Id::unique("line light color")
}

/// Keep the color of the moving lines for this frame. `None` is the color of
/// the theme.
pub fn set_color(ctx: &egui::Context, color: Option<Color32>) {
    ctx.data_mut(|data| match color {
        Some(color) => {
            data.insert_temp(color_id(), color);
        }
        None => data.remove::<Color32>(color_id()),
    });
}

/// Give the color of the moving lines in this frame, or `None` for the color of the theme.
fn frame_color(ctx: &egui::Context) -> Option<Color32> {
    ctx.data(|data| data.get_temp(color_id()))
}

/// Give the line between two parts of the window in this frame: all lines that
/// the views paint between their parts use it.
pub fn stroke(ui: &Ui) -> Stroke {
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    match frame_color(ui.ctx()) {
        Some(color) => Stroke { color, ..stroke },
        None => stroke,
    }
}

/// Show a separator between two parts of the window, like [`Ui::separator`]
/// outside a grid.
pub fn separator(ui: &mut Ui) -> Response {
    let response = ui.separator();
    if frame_color(ui.ctx()).is_some() && ui.is_rect_visible(response.rect) {
        // Over the line of egui: a change of the style would copy it.
        let (rect, stroke) = (response.rect, stroke(ui));
        if !ui.layout().main_dir().is_horizontal() {
            ui.painter().hline(rect.x_range(), rect.center().y, stroke);
        } else {
            ui.painter().vline(rect.center().x, rect.y_range(), stroke);
        }
    }
    response
}

/// Show `panel` with a border that moves. The content keeps the line color of
/// the theme, because controls use it for their frames too.
pub fn show_panel<R>(
    panel: egui::Panel,
    ui: &mut Ui,
    contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let Some(color) = frame_color(ui.ctx()) else {
        return panel.show(ui, contents);
    };
    let style = Arc::clone(ui.style());
    let inner = Arc::clone(&style);
    ui.visuals_mut().widgets.noninteractive.bg_stroke.color = color;
    let shown = panel.show(ui, |ui| {
        ui.set_style(inner);
        contents(ui)
    });
    ui.set_style(style);
    shown
}

/// Show a resizable panel like [`show_panel`]. Only the user changes its size.
///
/// `egui` keeps the size of the content as the size of the panel. Content that is a
/// little too wide would make the panel wider in each frame, so it gets a child area.
pub fn show_sized_panel<R>(
    panel: egui::Panel,
    ui: &mut Ui,
    contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    show_panel(panel, ui, |ui| {
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, egui::Sense::hover());
        contents(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect)))
    })
}

#[cfg(test)]
mod tests {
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
        let bar = |step: f64, count: u32| -> Vec<f64> {
            (0..count).map(|i| f64::from(i) * step).collect()
        };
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
}
