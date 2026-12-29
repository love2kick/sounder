//! The movement of a value by hand: useful steps, and marks that hold the
//! pointer for a short way.
//!
//! All knobs, sliders and handles of graphs change their values through this
//! module. The steps and the marks come from the parameter
//! ([`sounder_dsp::param::Snap`]).
//!
//! The hand has a free place on the control from 0 to 1. It starts at the exact
//! value and goes with the pointer. The value is the last step that the place
//! passed, so a slow drag moves it and a click without a movement does not.
//! Around a mark the value waits while the place goes on for some points. Then
//! it follows at double speed, so it comes to the place without a jump. Shift
//! gives fine steps without marks, and Ctrl goes only from mark to mark.

use egui::style::HandleShape;
use egui::{Context, Id, Modifiers, Rect, Response, Sense, Ui, Vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::param::{Mark, ON_MARK, Unit};

use crate::knob::FINE;
use crate::level::{FADER_MAX_DB, FADER_MIN_DB};
use crate::wheel;

/// The way to each side in which a strong mark holds the value, as a part of the
/// control: 5 points of a knob.
const STRONG: f32 = 0.031;

/// The way to each side in which a weak mark holds the value: 2.5 points of a knob.
const WEAK: f32 = 0.0156;

/// The hold of a mark on a graph as a part of the hold on a knob: a graph is some times as
/// long as the way of a knob.
const ON_GRAPH: f32 = 0.4;

/// The place and the row of steps of a volume fader or a send in dB.
pub const LEVEL: ParamInfo =
    ParamInfo::linear("Level", FADER_MIN_DB, FADER_MAX_DB, 0.0, Unit::Decibels);

/// An amount with both directions: a pan, or the depth of a modulation.
pub const AMOUNT: ParamInfo = ParamInfo::linear("Amount", -1.0, 1.0, 0.0, Unit::Percent);

fn switch_id() -> Id {
    Id::unique("marks hold values")
}

/// Set if the marks hold the value of a drag. Call it at the start of each pass.
pub fn watch(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(switch_id(), on));
}

/// Tell if the marks hold the value of a drag (see [`watch`]).
pub fn is_on(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(switch_id())).unwrap_or(true)
}

/// A mark with its place and the way to each side in which it holds.
#[derive(Debug, Clone, Copy)]
struct Zone {
    mark: Mark,
    at: f32,
    hold: f32,
}

/// Give the zones of the marks of `info`, with `reach` as the part of the hold on a knob.
/// Zones do not touch each other.
fn zones(info: &ParamInfo, reach: f32) -> Vec<Zone> {
    let marks = info.marks();
    let places: Vec<f32> = (marks.iter())
        .map(|mark| info.to_normalized(mark.value))
        .collect();
    let zone = |(n, mark): (usize, &Mark)| {
        let at = places[n];
        let before = if n == 0 { 2.0 * at } else { at - places[n - 1] };
        let after = places.get(n + 1).map_or(2.0 * (1.0 - at), |next| next - at);
        let wish = if mark.strong { STRONG } else { WEAK };
        Zone {
            mark: *mark,
            at,
            // A zone has the hold and the way back to the pointer, on each side.
            hold: (reach * wish).min(before.min(after) / 4.0),
        }
    };
    marks.iter().enumerate().map(zone).collect()
}

/// Give the place of the value for the free `place` of the hand, and the mark that holds it.
fn pull(zones: &[Zone], place: f32) -> (f32, Option<Mark>) {
    for zone in zones {
        let way = place - zone.at;
        if way.abs() <= zone.hold {
            return (zone.at, Some(zone.mark));
        }
        if way.abs() < 2.0 * zone.hold {
            let rest = 2.0 * (way.abs() - zone.hold);
            return (zone.at + rest.copysign(way), None);
        }
    }
    (place, None)
}

/// Give the free place of the hand for a value at `at`: the reverse of [`pull`].
fn free_place(zones: &[Zone], at: f32) -> f32 {
    for zone in zones {
        let way = at - zone.at;
        if way.abs() <= ON_MARK {
            return zone.at;
        }
        if way.abs() < 2.0 * zone.hold {
            return zone.at + (zone.hold + way.abs() / 2.0).copysign(way);
        }
    }
    at
}

/// How the keys and the settings change a movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Steps, and the marks hold.
    Marks,
    /// Steps only.
    Steps,
    /// Fine steps (Shift).
    Fine,
    /// From mark to mark (Ctrl).
    Jumps,
}

impl Way {
    fn of(ui: &Ui, info: &ParamInfo) -> Self {
        let Modifiers { shift, command, .. } = ui.input(|i| i.modifiers);
        if shift {
            Self::Fine
        } else if command && !info.marks().is_empty() {
            Self::Jumps
        } else if is_on(ui.ctx()) {
            Self::Marks
        } else {
            Self::Steps
        }
    }
}

/// The hand on a control during one drag or one movement of the wheel.
#[derive(Debug, Clone, Copy)]
struct Hand {
    /// The time of the press, or of the last turn of the wheel.
    time: f64,
    way: Way,
    /// The part of the hold on a knob (see [`zones`]).
    reach: f32,
    /// The free place. It can be outside the control while the pointer is.
    place: f32,
    /// The place that a graph asked for last (see [`settle`]).
    wanted: f32,
    /// The value that the hand gave last.
    value: f32,
}

impl Hand {
    /// Put the hand on `value`.
    fn on(info: &ParamInfo, value: f32, way: Way, reach: f32, time: f64) -> Self {
        let at = info.to_normalized(value);
        let place = match way {
            Way::Marks => free_place(&zones(info, reach), at),
            _ => at,
        };
        Self {
            time,
            way,
            reach,
            place,
            wanted: at,
            value,
        }
    }

    /// Give the hand of the drag that runs, or a new one on `value`.
    fn of_drag(ui: &Ui, id: Id, info: &ParamInfo, value: f32, reach: f32) -> Self {
        let way = Way::of(ui, info);
        let press = ui.input(|i| i.pointer.press_start_time());
        let time = press.unwrap_or_default();
        let stored = ui.data(|d| d.get_temp::<Self>(id.with("hand")));
        match stored.filter(|hand| hand.time == time) {
            Some(hand) => hand.with_way(info, way),
            None => Self::on(info, value, way, reach, time),
        }
    }

    /// Change the way of the movement. The value does not jump.
    fn with_way(self, info: &ParamInfo, way: Way) -> Self {
        if self.way == way {
            return self;
        }
        let new = Self::on(info, self.value, way, self.reach, self.time);
        Self {
            wanted: self.wanted,
            ..new
        }
    }

    /// Move the place by `delta` and give the new value.
    fn go(&mut self, info: &ParamInfo, value: f32, delta: f32) -> f32 {
        self.place += delta;
        let place = self.place.clamp(0.0, 1.0);
        self.value = match self.way {
            Way::Jumps => jump(info, value, place),
            Way::Marks => match pull(&zones(info, self.reach), place) {
                (_, Some(mark)) => mark.value,
                (at, None) => info.step_toward(value, info.from_normalized(at), false),
            },
            way => info.step_toward(value, info.from_normalized(place), way == Way::Fine),
        };
        self.value
    }

    fn store(self, ui: &Ui, id: Id) {
        ui.data_mut(|d| d.insert_temp(id.with("hand"), self));
    }
}

/// Give the last mark or end of the range that a movement from `value` to `place` passes.
fn jump(info: &ParamInfo, value: f32, place: f32) -> f32 {
    let from = info.to_normalized(value);
    let ends = [info.min, info.max];
    let marks = info.marks().into_iter().map(|mark| mark.value).chain(ends);
    let passed = marks
        .map(|mark| (info.to_normalized(mark), mark))
        .filter(|(at, _)| {
            if place > from {
                *at > from + ON_MARK && *at <= place
            } else {
                *at < from - ON_MARK && *at >= place
            }
        });
    let last = passed.max_by(|a, b| (a.0 - from).abs().total_cmp(&(b.0 - from).abs()));
    last.map_or(value, |(_, mark)| mark)
}

/// Give the new value of the control `id` after a drag of this frame, or `None`.
///
/// `delta` is the way of the pointer as a part of the control from 0 to 1, with the
/// speed of Shift in it. At an end of the range the place waits for the pointer to turn.
pub fn moved(ui: &Ui, id: Id, info: &ParamInfo, value: f32, delta: f32) -> Option<f32> {
    let mut hand = Hand::of_drag(ui, id, info, value, 1.0);
    let new = if delta == 0.0 {
        value
    } else {
        let new = hand.go(info, value, delta);
        hand.place = hand.place.clamp(0.0, 1.0);
        new
    };
    hand.store(ui, id);
    (new != value).then_some(new)
}

/// Give the new value of a knob `id` after a drag of this frame on `response`, or `None`.
pub fn dragged(ui: &Ui, response: &Response, id: Id, info: &ParamInfo, value: f32) -> Option<f32> {
    let fine = ui.input(|i| i.modifiers.shift);
    moved(ui, id, info, value, crate::knob::drag_delta(response, fine))
}

/// Give the value for a handle of a graph that the user drags to `wanted`. `id` is one for
/// each parameter of the handle.
pub fn settle(ui: &Ui, id: Id, info: &ParamInfo, value: f32, wanted: f32) -> f32 {
    let mut hand = Hand::of_drag(ui, id, info, value, ON_GRAPH);
    let wanted = info.clamp(wanted);
    let at = info.to_normalized(wanted);
    let delta = at - hand.wanted;
    hand.wanted = at;
    let new = if delta == 0.0 {
        value
    } else if wanted == info.min || wanted == info.max {
        // The place can miss the end by the way of a mark at the start of the drag.
        hand.place = at;
        hand.value = wanted;
        wanted
    } else {
        hand.go(info, value, delta)
    };
    hand.store(ui, id);
    new
}

/// Give the new value of a parameter after a turn of the wheel on its control `key`, or
/// `None`. Each step of the wheel moves 1 % of the range, and at least one step of the
/// value. It stops at a mark on its way.
pub fn turned(ui: &Ui, response: &Response, key: Id, info: &ParamInfo, value: f32) -> Option<f32> {
    let way = Way::of(ui, info);
    let new = if info.steps.is_empty() {
        let part = wheel::turn(ui, response, key);
        if part == 0.0 {
            return None;
        }
        let wanted = info.from_normalized(info.to_normalized(value) + part);
        info.turn_toward(value, wanted, way == Way::Fine, way == Way::Marks)
    } else {
        let steps = wheel::turn_steps(ui, response, key);
        if steps == 0 {
            return None;
        }
        info.clamp(value.round() + steps as f32)
    };
    (new != value).then_some(new)
}

/// Give the new value after a smooth movement of the wheel over a graph, or `None`. `part`
/// is the movement as a part of the range, with the speed of Shift in it. A movement gives at
/// least one step, and small movements add up to steps. The marks do not hold.
pub fn rolled(ui: &Ui, id: Id, info: &ParamInfo, value: f32, part: f32) -> Option<f32> {
    if part == 0.0 {
        return None;
    }
    let (now, id) = (ui.input(|i| i.time), id.with("wheel"));
    let way = match Way::of(ui, info) {
        Way::Marks => Way::Steps,
        way => way,
    };
    let stored = ui.data(|d| d.get_temp::<Hand>(id.with("hand")));
    let goes_on = |hand: &Hand| now - hand.time <= wheel::PAUSE && hand.value == value;
    let stored = stored.filter(goes_on);
    let is_new = stored.is_none();
    let mut hand = match stored {
        Some(hand) => hand.with_way(info, way),
        None => Hand::on(info, value, way, 1.0, now),
    };
    hand.time = now;
    let mut new = hand.go(info, value, part);
    if is_new && new == value && way != Way::Jumps {
        let wanted = info.from_normalized(hand.place.clamp(0.0, 1.0));
        new = info.turn_toward(value, wanted, way == Way::Fine, false);
        hand.value = new;
        hand.place = info.to_normalized(new);
    }
    hand.place = hand.place.clamp(0.0, 1.0);
    hand.store(ui, id);
    (new != value).then_some(new)
}

/// The rail of a slider: its place and its direction.
#[derive(Debug, Clone, Copy)]
pub struct Rail {
    /// The full area that takes the pointer.
    pub rect: Rect,
    /// Tells if the slider goes up, else to the right.
    pub is_vertical: bool,
    /// The half length of the handle along the rail in points.
    pub handle: f32,
}

impl Rail {
    /// Give the way of a movement as a part of the rail.
    fn part(&self, way: Vec2) -> f32 {
        let size = self.rect.size();
        let (way, length) = if self.is_vertical {
            (-way.y, size.y)
        } else {
            (way.x, size.x)
        };
        way / (length - 2.0 * self.handle).max(1.0)
    }
}

/// Give the half length of the handle of a horizontal egui slider in `rect` in points.
pub fn handle_half(ui: &Ui, rect: Rect) -> f32 {
    // The radius that egui gives to a handle.
    let radius = rect.height() / 2.5;
    match ui.visuals().handle_shape {
        HandleShape::Circle => radius,
        HandleShape::Rect { aspect_ratio } => radius * aspect_ratio,
    }
}

/// Take the pointer from a slider with `response`, and move `value` along `rail`. Give the
/// response with the clicks and the drags.
///
/// A press beside the handle brings the handle to the pointer, a press on it changes nothing.
pub fn slide(
    ui: &Ui,
    response: &Response,
    rail: Rail,
    info: &ParamInfo,
    value: &mut f32,
) -> Response {
    let id = response.id.with("clicks");
    let mut grab = ui.interact(rail.rect, id, Sense::click_and_drag());
    let (is_down, press, way, fine) = ui.input(|i| {
        let pointer = &i.pointer;
        let press = pointer.press_origin().filter(|_| pointer.primary_pressed());
        (
            pointer.primary_down(),
            press,
            pointer.delta(),
            i.modifiers.shift,
        )
    });
    if !is_down || !grab.is_pointer_button_down_on() {
        return response.union(grab);
    }
    let at = info.to_normalized(*value);
    // The way from the handle to the press.
    let start = if rail.is_vertical {
        rail.rect.left_bottom() + Vec2::new(0.0, -rail.handle)
    } else {
        rail.rect.left_top() + Vec2::new(rail.handle, 0.0)
    };
    let jump = press.map(|press| rail.part(press - start) - at);
    let length = rail.rect.size().max_elem() - 2.0 * rail.handle;
    let mut hand = Hand::of_drag(ui, id, info, *value, 1.0);
    let new = match jump {
        Some(jump) if jump.abs() * length > rail.handle => {
            hand.place = at;
            hand.go(info, *value, jump)
        }
        Some(_) => *value,
        None if way == Vec2::ZERO => *value,
        None => {
            let speed = if fine { FINE } else { 1.0 };
            hand.go(info, *value, rail.part(way) * speed)
        }
    };
    hand.store(ui, id);
    if new != *value {
        *value = new;
        grab.mark_changed();
    }
    response.union(grab)
}

#[cfg(test)]
mod tests;
