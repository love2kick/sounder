//! The handles on the pictures of a drum pad (see [`super::pad_editor`]).
//!
//! The strip at the top has the whole sample: a handle at each end of the part
//! that plays. The waveform has the attack, the decay and the release, each in
//! a row of its own, so no handle covers another one. The spectrogram has the
//! line of the filter cutoff.
//!
//! During a drag the time axis stays: a [`Drag`] keeps its length. So the
//! handle stays under the pointer, also when the sound gets longer.

use eframe::egui::{
    self, Color32, CursorIcon, Id, Painter, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_dsp::drums::{
    ATTACK, CUTOFF, DECAY, END, FILTER, MODE, RELEASE, REVERSE, START, SUSTAIN, VOICE, Voice,
    pad_param,
};
use sounder_dsp::envelope::AdsrCurve;
use sounder_dsp::spectrogram::{hz_at, place_of};
use sounder_engine::{PAD_NOTE_SECONDS, TrackId};
use sounder_ui::handle::{self, GRIP, Grip, Tag};
use sounder_ui::snap;

use super::super::theme::Palette;
use super::super::{label_font, label_mono};
use super::pad_editor::{Plot, no_effect, paint_columns};
use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::{Action, InstrumentAction};
use crate::gui::info::Hint;
use crate::gui::learn;

/// The width of a handle of the strip in points.
const STRIP_GRIP: f32 = 9.0;

/// The space around a handle that takes the pointer, in points.
const REACH: f32 = 2.0;

/// The height in points of the line of the cutoff that takes the pointer.
const LINE_REACH: f32 = 14.0;

/// The smallest part of a sample between its two handles.
const SMALLEST_PART: f32 = 0.002;

/// The number of points of the envelope curve.
const CURVE_POINTS: usize = 120;

/// The look of a handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// A box with a letter on the waveform.
    Letter(&'static str),
    /// The left handle of the strip.
    Left,
    /// The right handle of the strip.
    Right,
    /// The line of the cutoff.
    Line,
}

/// A handle that changes one pad parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Handle {
    param: usize,
    look: Look,
    /// The place of the value on the axis: an x, or a y for [`Look::Line`].
    at: f32,
    /// The box of the handle.
    grip: Rect,
}

/// A drag of a handle. It lives in the egui memory from the start of the drag
/// to the release.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    pad: usize,
    param: usize,
    /// The place of the handle without the limits of the parameter.
    at: f32,
    /// The length of the time axis at the start in seconds.
    seconds: f64,
    /// The time in seconds from the end of the axis to the value at the
    /// start: a value outside the picture goes up from there.
    beyond: f64,
}

/// The things that the handles need: the values of the pad parameters and
/// their descriptions.
pub(super) struct Handles<'a> {
    pub id: Id,
    pub controller: &'a Controller,
    pub track: TrackId,
    pub pad: usize,
    pub infos: &'a [ParamInfo],
    pub values: &'a [f32],
}

/// Give the envelope of a pad.
fn curve(values: &[f32]) -> AdsrCurve {
    AdsrCurve {
        attack: values[ATTACK].into(),
        decay: values[DECAY].into(),
        sustain: values[SUSTAIN].into(),
        release: values[RELEASE].into(),
    }
}

/// Give the time where the release of the hit in the picture starts, or
/// `None` if the hit has no release.
fn release_start(values: &[f32]) -> Option<f64> {
    if no_effect(values, RELEASE).is_some() {
        None
    } else if values[MODE] >= 0.5 {
        Some(PAD_NOTE_SECONDS)
    } else {
        Some(curve(values).sustain_start())
    }
}

/// Give the time of an envelope handle after the start of the hit, or `None`
/// if the parameter does nothing now.
fn time_of(values: &[f32], param: usize) -> Option<f64> {
    if no_effect(values, param).is_some() {
        return None;
    }
    let curve = curve(values);
    match param {
        ATTACK => Some(curve.attack),
        DECAY => Some(curve.attack + curve.decay),
        RELEASE => release_start(values).map(|start| start + curve.release),
        _ => None,
    }
}

/// Give the time where the stage of an envelope handle starts.
fn stage_start(values: &[f32], param: usize) -> f64 {
    match param {
        DECAY => values[ATTACK].into(),
        RELEASE => release_start(values).unwrap_or_default(),
        _ => 0.0,
    }
}

/// Give the two parameters of the sample part: first the one with the lower
/// value. The left handle has this one.
fn part_params(values: &[f32]) -> [usize; 2] {
    if values[END] < values[START] {
        [END, START]
    } else {
        [START, END]
    }
}

/// Give the handles of a pad whose sound has `length` seconds. The handle
/// `active` of a drag stays.
fn handles(plot: &Plot, values: &[f32], length: f64, active: Option<usize>) -> Vec<Handle> {
    let mut list = Vec::new();
    if let Some(strip) = plot.strip {
        let [low, high] = part_params(values);
        for (param, look) in [(low, Look::Left), (high, Look::Right)] {
            let at = strip.left() + values[param].clamp(0.0, 1.0) * strip.width();
            // The box is outside the part: two near handles do not cover each other.
            let left = at - if look == Look::Left { STRIP_GRIP } else { 0.0 };
            let min = pos2(left, strip.top());
            let grip = Rect::from_min_size(min, vec2(STRIP_GRIP, strip.height()));
            list.push(Handle {
                param,
                look,
                at,
                grip,
            });
        }
    }
    let wave = plot.wave;
    for (row, param, letter) in [(0, ATTACK, "A"), (1, DECAY, "D"), (2, RELEASE, "R")] {
        // The note of the picture ends after the sound: the release does nothing here.
        if param == RELEASE
            && active != Some(param)
            && release_start(values).is_none_or(|start| start >= length)
        {
            continue;
        }
        let Some(time) = time_of(values, param) else {
            continue;
        };
        let at = plot.x(time);
        // A value outside the picture has its handle at the edge.
        let x = at.clamp(wave.left(), wave.right() - GRIP.x / 2.0);
        let height = wave.height() / 3.0;
        let y = wave.top() + height * (row as f32 + 0.5);
        let grip = Rect::from_center_size(pos2(x, y), GRIP.min(vec2(GRIP.x, height)));
        let look = Look::Letter(letter);
        list.push(Handle {
            param,
            look,
            at,
            grip,
        });
    }
    if values[FILTER] >= 0.5 {
        let area = plot.spectrogram;
        let up = place_of(values[CUTOFF].into()) as f32;
        let at = egui::lerp(area.bottom()..=area.top(), up.clamp(0.0, 1.0));
        let grip = Rect::from_x_y_ranges(area.x_range(), at - 1.0..=at + 1.0);
        list.push(Handle {
            param: CUTOFF,
            look: Look::Line,
            at,
            grip,
        });
    }
    list
}

/// Limit a new `value` of the start or of the end of the sample to its side of the other one.
/// Another `param` has no limit.
fn keep_part(values: &[f32], param: usize, value: f32) -> f32 {
    let [low, high] = part_params(values);
    match param {
        _ if param == low => value.min(values[high] - SMALLEST_PART),
        _ if param == high => value.max(values[low] + SMALLEST_PART),
        _ => value,
    }
}

/// Give the value of a parameter whose handle a drag moved.
fn value_at(plot: &Plot, values: &[f32], info: &ParamInfo, drag: &Drag) -> f32 {
    let value = match drag.param {
        START | END => {
            let strip = plot.strip.unwrap_or(plot.wave);
            let place = (drag.at - strip.left()) / strip.width();
            keep_part(values, drag.param, place)
        }
        CUTOFF => {
            let area = plot.spectrogram;
            hz_at(f64::from((area.bottom() - drag.at) / area.height())) as f32
        }
        param => {
            let mut time = plot.time(drag.at);
            if time > plot.seconds {
                time += drag.beyond;
            }
            (time - stage_start(values, param)) as f32
        }
    };
    info.clamp(value)
}

/// Give the text of the tooltip of a handle.
fn hint_of(param: usize) -> &'static str {
    match param {
        START => "The start of the part that plays. The dim part of the sample is silent.",
        END => "The end of the part that plays. The dim part of the sample is silent.",
        ATTACK => "The attack: the time until the full level.",
        DECAY => "The decay: the time until the sustain level.",
        RELEASE => "The release: the time from the end of the note to silence.",
        _ => "The cutoff of the filter.",
    }
}

impl Handles<'_> {
    /// Give the length of the time axis: the one of the drag that runs, or `seconds`.
    pub fn seconds(&self, ui: &Ui, seconds: f64) -> f64 {
        self.drag(ui).map_or(seconds, |drag| drag.seconds)
    }

    /// Give the drag of a handle of this pad.
    fn drag(&self, ui: &Ui) -> Option<Drag> {
        ui.data(|d| d.get_temp::<Drag>(self.id))
            .filter(|drag| drag.pad == self.pad)
    }

    /// Paint the strip with the whole sample: the part that does not play is dim.
    pub fn strip(&self, painter: &Painter, plot: &Plot, sample: &[(f32, f32)], palette: &Palette) {
        let Some(strip) = plot.strip else {
            return;
        };
        let reverse = self.values[REVERSE] >= 0.5;
        let [low, high] = part_params(self.values).map(|param| self.values[param].clamp(0.0, 1.0));
        let part = Rect::from_x_y_ranges(
            strip.left() + low * strip.width()..=strip.left() + high * strip.width(),
            strip.y_range(),
        );
        let room = strip.expand2(vec2(STRIP_GRIP, 0.0));
        painter.rect_filled(room, 0.0, palette.lane.gamma_multiply(0.45));
        painter.rect_filled(part, 0.0, palette.lane);
        let peak = (sample.iter()).fold(0.0_f32, |peak, wave| peak.max(-wave.0).max(wave.1));
        let zoom = if peak > 0.0 { 1.0 / peak } else { 1.0 };
        let dim = palette.note.gamma_multiply(0.35);
        paint_columns(painter, strip, sample, (zoom, reverse), dim);
        let inside = painter.with_clip_rect(part);
        paint_columns(&inside, strip, sample, (zoom, reverse), palette.note);
    }

    /// Show the envelope curve and the handles, and move the parameter of the
    /// handle that the user drags. `length` is the length of the sound in seconds.
    /// `change` gets the parameter and its new value.
    pub fn show(
        &self,
        ui: &Ui,
        painter: &Painter,
        plot: &Plot,
        length: f64,
        actions: &mut Vec<Action>,
    ) {
        let palette = Palette::of_ui(ui);
        let mut drag = self.drag(ui);
        let list = handles(plot, self.values, length, drag.map(|drag| drag.param));
        let color = ui.visuals().selection.stroke.color;
        self.envelope(painter, plot, color);
        let mut tag = None;
        for handle in &list {
            let info = &self.infos[handle.param];
            let value = self.values[handle.param];
            let response = self.sense(ui, handle, info, value);
            if response.drag_started() {
                let start = match handle.look {
                    Look::Letter(_) => handle.at.clamp(plot.wave.left(), plot.wave.right()),
                    _ => handle.at,
                };
                drag = Some(Drag {
                    pad: self.pad,
                    param: handle.param,
                    at: start + handle.along(handle::drag_lead(ui, &response)),
                    seconds: plot.seconds,
                    beyond: (plot.time(handle.at) - plot.seconds).max(0.0),
                });
            }
            let index = pad_param(self.pad, handle.param);
            let target = LearnTarget::Instrument(self.track, index);
            learn::picture_menu(
                ui,
                &response,
                self.controller,
                &[(info.name, target)],
                actions,
            );
            let mut change = |value| {
                actions.push(InstrumentAction::Param(self.track, index, value).into());
            };
            let mut shown = value;
            if response.double_clicked() {
                shown = info.default;
                change(info.default);
            } else if response.dragged()
                && let Some(drag) = drag.as_mut().filter(|drag| drag.param == handle.param)
            {
                let delta = handle.along(handle::drag_step(ui, &response));
                if delta != 0.0 || response.drag_started() {
                    drag.at += delta;
                    let wanted = value_at(plot, self.values, info, drag);
                    let id = self.id.with(("hand", handle.param));
                    shown = snap::settle(ui, id, info, value, wanted);
                    // A mark must not bring the handle over the other one.
                    shown = info.clamp(keep_part(self.values, handle.param, shown));
                    if shown != value {
                        change(shown);
                    }
                }
            }
            let hot = response.hovered() || response.dragged();
            handle.paint(ui, painter, plot, &palette, (color, hot));
            if response.dragged() || (hot && tag.is_none()) {
                tag = Some((*handle, format!("{} {}", info.name, info.format(shown))));
            }
        }
        if let Some((handle, text)) = tag {
            handle.tag(ui, painter, plot, text);
        }
        // The release ends the drag: the next frame has the time axis of the picture.
        let held = ui.input(|i| i.pointer.any_down());
        ui.data_mut(|d| match drag.filter(|_| held) {
            Some(drag) => {
                d.insert_temp(self.id, drag);
            }
            None => d.remove::<Drag>(self.id),
        });
    }

    /// Give the left edge of the attack handle: the facts at the top right make
    /// room for it.
    pub fn attack_left(&self, plot: &Plot) -> f32 {
        plot.x(self.values[ATTACK].into()).min(plot.wave.right()) - GRIP.x / 2.0
    }

    /// Paint the level of the envelope over the waveform.
    fn envelope(&self, painter: &Painter, plot: &Plot, color: Color32) {
        let curve = curve(self.values);
        let release = release_start(self.values);
        let wave = plot.wave.shrink2(vec2(0.0, 1.0));
        let mut times: Vec<f64> = (0..=CURVE_POINTS)
            .map(|n| n as f64 / CURVE_POINTS as f64 * plot.seconds)
            .chain([curve.attack])
            .chain(release)
            .filter(|time| *time <= plot.seconds)
            .collect();
        times.sort_by(f64::total_cmp);
        let points = times.into_iter().map(|time| {
            let level = curve.level(time, release) as f32;
            pos2(plot.x(time), egui::lerp(wave.bottom()..=wave.top(), level))
        });
        let line = Stroke::new(1.0, color.gamma_multiply(0.8));
        painter.add(Shape::line(points.collect(), line));
    }

    /// Make the area of a handle that takes the pointer.
    fn sense(&self, ui: &Ui, handle: &Handle, info: &ParamInfo, value: f32) -> Response {
        let area = match handle.look {
            Look::Line => handle.grip.expand2(vec2(0.0, LINE_REACH / 2.0 - 1.0)),
            // The strip handles reach only to the outside, away from each other.
            Look::Left => handle.grip.expand2(vec2(REACH, 0.0)).with_max_x(handle.at),
            Look::Right => handle.grip.expand2(vec2(REACH, 0.0)).with_min_x(handle.at),
            Look::Letter(_) => handle.grip.expand2(vec2(REACH, 0.0)),
        };
        let id = self.id.with(("handle", self.pad, handle.param));
        let response = ui.interact(area, id, Sense::click_and_drag());
        response.widget_info(|| {
            let place = f64::from(info.to_normalized(value));
            egui::WidgetInfo::slider(true, place, format!("{} handle", info.name))
        });
        let cursor = if handle.look == Look::Line {
            CursorIcon::ResizeVertical
        } else {
            CursorIcon::ResizeHorizontal
        };
        response.on_hover_and_drag_cursor(cursor).hint_with(|| {
            format!(
                "{} Drag to change it, Shift + drag for fine steps. Double-click: default value.",
                hint_of(handle.param)
            )
        })
    }
}

impl Handle {
    /// Give the part of a movement on the axis of the handle.
    fn along(&self, movement: Vec2) -> f32 {
        if self.look == Look::Line {
            movement.y
        } else {
            movement.x
        }
    }

    /// Paint the handle in `color`. `hot` tells if the pointer has it.
    fn paint(
        &self,
        ui: &Ui,
        painter: &Painter,
        plot: &Plot,
        palette: &Palette,
        (color, hot): (Color32, bool),
    ) {
        let line = Stroke::new(if hot { 2.0 } else { 1.0 }, color);
        let edge = Stroke::new(palette.line_width.max(1.0), color);
        let fill = if hot { color } else { palette.panel };
        let ink = if hot { palette.panel } else { palette.text };
        match self.look {
            Look::Letter(letter) => {
                let wave = plot.wave;
                if hot && wave.x_range().contains(self.at) {
                    // Only the attack is in the row of the facts.
                    let top = if self.param == ATTACK {
                        wave.top()
                    } else {
                        wave.top() + wave.height() / 3.0
                    };
                    painter.vline(self.at, top..=wave.bottom(), line);
                }
                let look = Grip {
                    filled: hot,
                    off: false,
                    edge: edge.width,
                };
                handle::grip(ui, painter, self.grip, letter, label_font(ui.style()), look);
            }
            Look::Left | Look::Right => {
                painter.rect(self.grip, 2.0, fill, edge, StrokeKind::Inside);
                painter.vline(self.at, self.grip.y_range(), Stroke::new(2.0, color));
                // An arrow to the outside and to the inside is too small: two grooves.
                for x in [-1.0, 1.5] {
                    let middle = self.grip.center();
                    let groove = middle.y - 4.0..=middle.y + 4.0;
                    painter.vline(middle.x + x, groove, Stroke::new(1.0, ink));
                }
            }
            Look::Line => {
                let area = plot.spectrogram;
                // A dark or a light edge keeps the line visible on each color.
                let under = Stroke::new(line.width + 2.0, palette.panel.gamma_multiply(0.7));
                painter.hline(area.x_range(), self.at, under);
                painter.hline(area.x_range(), self.at, line);
                let knob = pos2(area.right() - GRIP.x, self.at);
                painter.circle(knob, 5.0, fill, edge);
            }
        }
    }

    /// Paint the name and the value of the handle next to it.
    fn tag(&self, ui: &Ui, painter: &Painter, plot: &Plot, text: String) {
        let tag = Tag::new(ui, text, label_mono(ui.style()));
        let size = tag.size();
        let room = plot.wave.union(plot.spectrogram);
        let (x, y) = match self.look {
            Look::Line => {
                let above = self.at - size.y - 6.0;
                let below = self.at + 6.0;
                let top = plot.spectrogram.top();
                let y = if above < top { below } else { above };
                (room.right() - size.x - 2.0 * GRIP.x, y)
            }
            // The text is on the dim part, or inside if there is no room.
            Look::Left | Look::Right => {
                let (left, right) = (self.grip.left() - 4.0 - size.x, self.grip.right() + 4.0);
                let x = match self.look {
                    Look::Left if left >= room.left() => left,
                    Look::Right if right + size.x > room.right() => left,
                    _ => right,
                };
                (x, self.grip.center().y - size.y / 2.0)
            }
            Look::Letter(_) => {
                let right = self.grip.right() + 5.0;
                let x = if right + size.x > room.right() {
                    self.grip.left() - 5.0 - size.x
                } else {
                    right
                };
                (x, self.grip.center().y - size.y / 2.0)
            }
        };
        tag.paint(ui, painter, room, pos2(x, y));
    }
}

/// Give the room at each side of the strip for its handles in points.
pub(super) const STRIP_MARGIN: f32 = STRIP_GRIP;

/// Tell if a pad with the values `values` has the strip with the whole sample.
pub(super) fn has_strip(values: &[f32]) -> bool {
    Voice::from_value(values[VOICE]) == Voice::Sample
}

#[cfg(test)]
mod tests {
    use sounder_dsp::drums::{self, PAD_PARAMS, pad_param};

    use super::*;

    fn plot(strip: bool) -> Plot {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 180.0));
        let mut plot = Plot::new(rect, 14.0, strip);
        plot.seconds = 0.5;
        plot
    }

    fn info(param: usize) -> ParamInfo {
        drums::params()[pad_param(0, param)]
    }

    fn values(changes: &[(usize, f32)]) -> Vec<f32> {
        let mut values: Vec<f32> = (0..PAD_PARAMS).map(|param| info(param).default).collect();
        for (param, value) in changes {
            values[*param] = *value;
        }
        values
    }

    fn drag(param: usize, at: f32, beyond: f64) -> Drag {
        Drag {
            pad: 0,
            param,
            at,
            seconds: 0.5,
            beyond,
        }
    }

    /// The place of a handle and the value at this place are the same thing.
    #[test]
    fn a_handle_at_its_place_gives_its_value() {
        let plot = plot(true);
        let values = values(&[
            (VOICE, 0.0),
            (MODE, 1.0),
            (START, 0.2),
            (END, 0.7),
            (ATTACK, 0.05),
            (DECAY, 0.2),
            (SUSTAIN, 0.5),
            (RELEASE, 0.3),
            (FILTER, 1.0),
            (CUTOFF, 640.0),
        ]);
        let list = handles(&plot, &values, 0.8, None);
        let params: Vec<usize> = list.iter().map(|handle| handle.param).collect();
        assert_eq!(params, [START, END, ATTACK, DECAY, RELEASE, CUTOFF]);
        for handle in list {
            let drag = drag(handle.param, handle.at, 0.0);
            let value = value_at(&plot, &values, &info(handle.param), &drag);
            let expected = values[handle.param];
            assert!((value / expected - 1.0).abs() < 1e-3, "{value} {expected}");
        }
    }

    /// The attack of 0 ms, the shortest decay and the start at 0 have handles
    /// that do not cover each other.
    #[test]
    fn handles_at_the_same_time_do_not_cover_each_other() {
        let plot = plot(true);
        for part in [(0.0, 1.0), (0.5, 0.5), (0.0, 0.0)] {
            let changes = [
                (VOICE, 0.0),
                (START, part.0),
                (END, part.1),
                (DECAY, 0.01),
                (SUSTAIN, 0.5),
                (FILTER, 1.0),
            ];
            let list = handles(&plot, &values(&changes), 0.4, None);
            assert_eq!(list.len(), 5);
            for (index, a) in list.iter().enumerate() {
                for b in &list[index + 1..] {
                    let common = a.grip.intersect(b.grip);
                    let covered = common.width() > 0.1 && common.height() > 0.1;
                    assert!(!covered, "{a:?} {b:?}");
                }
            }
        }
    }

    /// A value outside the picture has its handle at the edge. A drag to the
    /// right goes up from the value, a drag to the left into the picture.
    #[test]
    fn a_value_outside_the_picture_goes_up_and_down() {
        let plot = plot(false);
        let values = values(&[(DECAY, 2.0), (ATTACK, 0.0005)]);
        let list = handles(&plot, &values, 0.4, None);
        let decay = list.iter().find(|handle| handle.param == DECAY).unwrap();
        assert!(decay.grip.right() <= plot.wave.right() + 0.1);
        let right = plot.wave.right();
        let at = |x: f32| value_at(&plot, &values, &info(DECAY), &drag(DECAY, x, 1.5005));
        assert!(at(right + 10.0) > 2.0 && at(right + 10.0) < 2.05);
        assert!(at(right - 10.0) < 0.5 && at(right - 10.0) > 0.45);
    }

    /// The left handle has the lower value, also if End is before Start, and
    /// a handle stops at the other one.
    #[test]
    fn the_handles_of_the_strip_do_not_go_past_each_other() {
        let plot = plot(true);
        let strip = plot.strip.unwrap();
        for (start, end) in [(0.3, 0.6), (0.6, 0.3)] {
            let values = values(&[(VOICE, 0.0), (START, start), (END, end)]);
            let [low, high] = part_params(&values);
            assert!(values[low] < values[high]);
            let left = value_at(&plot, &values, &info(low), &drag(low, strip.right(), 0.0));
            assert_eq!(left, 0.6 - SMALLEST_PART);
            let right = value_at(&plot, &values, &info(high), &drag(high, 0.0, 0.0));
            assert_eq!(right, 0.3 + SMALLEST_PART);
        }
    }
}
