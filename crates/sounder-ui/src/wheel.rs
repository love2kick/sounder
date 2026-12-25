//! The mouse wheel on knobs, sliders and the handles of graphs.
//!
//! The wheel scrolls a panel and it turns a control. A person who scrolls must
//! never change a value, so each movement of the wheel belongs to one owner from
//! its first event to a pause of [`PAUSE`]: to the panel, or to one control.
//! A control gets a movement only if the pointer came to it with a movement of
//! the hand and rested on it for [`REST`]. A control that a scroll, a new view or
//! another layout put under the pointer gets nothing until the hand moves again.
//!
//! The window calls [`watch`] at the start of each pass, before its controls.

use egui::{Context, Event, Id, MouseWheelUnit, Pos2, Response, Ui, Vec2};

use crate::knob::FINE;

/// The time in seconds that the pointer rests on a control before the wheel turns it.
pub const REST: f64 = 0.4;

/// The pause in seconds that ends a movement of the wheel.
pub const PAUSE: f64 = 0.5;

/// The part of its range that one step of the wheel moves a control.
pub const STEP: f32 = 0.01;

/// The points of a touchpad movement that count as one step of a wheel.
const STEP_POINTS: f32 = 40.0;

/// The way of the pointer in points after a scroll that is no movement of the
/// hand to a control: the wheel shakes the mouse.
const SHAKE: f32 = 4.0;

/// The part of a step that rounding can take away from many small movements.
const ROUNDING: f32 = 0.01;

/// The owner of a movement of the wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// The movement started in this pass: the control under the pointer can take it.
    New,
    /// The movement scrolls or zooms, and it turns nothing until it ends.
    Panel,
    /// The movement turns this control.
    Control(Id),
}

/// The control under the pointer.
#[derive(Debug, Clone, Copy)]
struct Over {
    key: Id,
    /// The number of the last pass in which the pointer was on the control.
    pass: u64,
    /// The time when the hand moved the pointer to it, or `None`.
    since: Option<f64>,
}

/// The state of the wheel between the passes.
#[derive(Debug, Clone, Copy, Default)]
struct State {
    /// Tells if the wheel turns controls.
    on: bool,
    over: Option<Over>,
    /// The owner of the movement that runs, or `None`.
    owner: Option<Owner>,
    /// The time of the last event of the movement.
    last: f64,
    /// The steps of this pass, up is more than 0.
    steps: f32,
    /// The part of a step that is not used yet.
    part: f32,
    pointer: Option<Pos2>,
    /// Tells if the pointer moved in this pass.
    moved: bool,
    /// The place of the pointer at the end of a scroll, until the hand moves away.
    scrolled_at: Option<Pos2>,
    /// Tells if the next change needs its own undo step.
    split: bool,
}

/// The ID of the [`State`] in the egui memory.
fn state_id() -> Id {
    Id::unique("wheel on controls")
}

impl State {
    /// Tell if the pointer was on the control `key` in the pass before `pass`.
    fn stays_on(&self, key: Id, pass: u64) -> bool {
        self.over
            .is_some_and(|over| over.key == key && over.pass + 1 >= pass)
    }

    /// Give the movement to the panel: the pointer of the hand counts again only
    /// after the movement.
    fn give_to_panel(&mut self) {
        self.split |= matches!(self.owner, Some(Owner::Control(_)));
        self.owner = Some(Owner::Panel);
        self.scrolled_at = self.pointer;
        if let Some(over) = &mut self.over {
            over.since = None;
        }
    }

    /// Take the control `key` under the pointer, and tell if the movement belongs to it.
    fn claim(&mut self, key: Id, pass: u64, time: f64, free: bool) -> bool {
        if !self.stays_on(key, pass) {
            let since = None;
            self.over = Some(Over { key, pass, since });
        }
        let came = self.moved && self.owner != Some(Owner::Panel) && self.scrolled_at.is_none();
        if let Some(over) = &mut self.over {
            over.pass = pass;
            if came {
                over.since = over.since.or(Some(time));
            }
        }
        if !self.on || !free {
            return false;
        }
        if self.owner == Some(Owner::New) {
            let since = self.over.and_then(|over| over.since);
            if since.is_some_and(|since| time - since >= REST) {
                self.owner = Some(Owner::Control(key));
                self.part = 0.0;
                self.split = true;
            } else {
                self.give_to_panel();
            }
        }
        self.owner == Some(Owner::Control(key))
    }

    /// Take the whole steps of the movement.
    fn whole_steps(&mut self) -> f32 {
        self.part += std::mem::take(&mut self.steps);
        let whole = (self.part + ROUNDING.copysign(self.part)).trunc();
        self.part -= whole;
        whole
    }
}

/// The wheel events of one pass.
#[derive(Debug, Default)]
struct Wheel {
    /// Tells if the wheel moved.
    moved: bool,
    /// The steps up.
    steps: f32,
    /// Tells if a control cannot use the movement: Ctrl zooms, Alt has another
    /// use, and a movement to the side scrolls.
    other: bool,
}

/// Read the wheel events of `events`.
fn read(events: &[Event]) -> Wheel {
    let mut wheel = Wheel::default();
    for event in events {
        let Event::MouseWheel {
            unit,
            delta,
            modifiers,
            ..
        } = event
        else {
            continue;
        };
        if *delta == Vec2::ZERO {
            continue;
        }
        // Some systems turn the wheel with Shift into a movement to the side.
        let up = if modifiers.shift {
            delta.x + delta.y
        } else {
            delta.y
        };
        let side = !modifiers.shift && delta.x.abs() > delta.y.abs();
        wheel.moved = true;
        wheel.other |= side || modifiers.ctrl || modifiers.command || modifiers.alt;
        wheel.steps += match unit {
            MouseWheelUnit::Point => up / STEP_POINTS,
            MouseWheelUnit::Line | MouseWheelUnit::Page => up,
        };
    }
    wheel
}

/// Follow the wheel and the pointer. `on` tells if the wheel turns controls. Call
/// it at the start of each pass, before the controls.
pub fn watch(ctx: &Context, on: bool) {
    let pass = ctx.cumulative_pass_nr();
    let (time, wheel, pressed, pointer) = ctx.input(|i| {
        let pointer = i.pointer.latest_pos();
        (i.time, read(&i.events), i.pointer.any_pressed(), pointer)
    });
    let mut state: State = ctx.data(|d| d.get_temp(state_id())).unwrap_or_default();
    state.on = on;
    state.moved = pointer.is_some() && pointer != state.pointer;
    state.pointer = pointer;
    if state.owner.is_some() && (pressed || time - state.last > PAUSE) {
        state.split |= matches!(state.owner, Some(Owner::Control(_)));
        state.owner = None;
    }
    let far = |at: &mut Pos2| pointer.is_none_or(|pointer| pointer.distance(*at) > SHAKE);
    if state.owner.is_none() {
        state.scrolled_at.take_if(far);
    }
    let mut rest_of_turn = false;
    match state.owner {
        // No control took the first pass of the movement.
        Some(Owner::New | Owner::Panel) => state.give_to_panel(),
        Some(Owner::Control(key)) if !state.stays_on(key, pass) => {
            if wheel.moved {
                state.give_to_panel();
            } else {
                rest_of_turn = true;
            }
        }
        _ => {}
    }
    state.steps = wheel.steps;
    if wheel.moved {
        state.last = time;
        state.owner = state.owner.or(Some(Owner::New));
        if wheel.other {
            state.give_to_panel();
        }
    }
    if state.owner.is_some() {
        let left = (PAUSE - (time - state.last)).max(0.0) + 0.01;
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
    if rest_of_turn {
        // egui makes a step smooth over some frames: the rest of a step that
        // turned a control must not scroll the panel.
        ctx.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
    }
}

/// Tell if the wheel turns controls (see [`watch`]).
pub fn is_on(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<State>(state_id()))
        .is_some_and(|state| state.on)
}

/// Tell if a movement of the wheel that runs turns the control `key`.
pub fn is_turning(ctx: &Context, key: Id) -> bool {
    ctx.data(|d| d.get_temp::<State>(state_id()))
        .is_some_and(|state| state.owner == Some(Owner::Control(key)))
}

/// Tell once if a movement on a control started or ended: the next change of a
/// value then needs its own undo step.
pub fn take_split(ctx: &Context) -> bool {
    let mut state: State = ctx.data(|d| d.get_temp(state_id())).unwrap_or_default();
    let split = std::mem::take(&mut state.split);
    if split {
        ctx.data_mut(|d| d.insert_temp(state_id(), state));
    }
    split
}

/// Change the state with `change` if the movement of the wheel belongs to the
/// control `key` with `response`. The panel around it then does not scroll.
fn with_claim<R>(
    ui: &Ui,
    response: &Response,
    key: Id,
    change: impl FnOnce(&mut State, Vec2) -> R,
) -> Option<R> {
    if !response.hovered() || !response.enabled() {
        return None;
    }
    let ctx = ui.ctx();
    let (time, down) = ctx.input(|i| (i.time, i.pointer.any_down()));
    let free = !down && !egui::Popup::is_any_open(ctx);
    let pass = ctx.cumulative_pass_nr();
    let mut state: State = ctx.data(|d| d.get_temp(state_id())).unwrap_or_default();
    let claimed = state.claim(key, pass, time, free);
    let result = claimed.then(|| {
        let smooth = ctx.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
        change(&mut state, smooth)
    });
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
    result
}

/// Give the change of the position (0 to 1) of the control `key` from the wheel:
/// [`STEP`] for each step up, with Shift a part of it ([`FINE`]). Small movements of
/// a touchpad add up to steps.
///
/// Call it in each pass, also during a drag: the time of the pointer on the
/// control counts from there.
pub fn turn(ui: &Ui, response: &Response, key: Id) -> f32 {
    let steps = with_claim(ui, response, key, |state, _| state.whole_steps()).unwrap_or(0.0);
    let fine = ui.input(|i| i.modifiers.shift);
    steps * STEP * if fine { FINE } else { 1.0 }
}

/// Give the steps up of the wheel for the control `key` of a value with steps
/// (see [`turn`]).
pub fn turn_steps(ui: &Ui, response: &Response, key: Id) -> i32 {
    with_claim(ui, response, key, |state, _| state.whole_steps() as i32).unwrap_or(0)
}

/// Give the smooth movement of the wheel in points for the control `key` of a
/// graph, up is more than 0. Shift gives fine steps.
pub fn turn_points(ui: &Ui, response: &Response, key: Id) -> f32 {
    let fine = ui.input(|i| i.modifiers.shift);
    with_claim(ui, response, key, |_, delta| {
        if fine {
            (delta.x + delta.y) * FINE
        } else {
            delta.y
        }
    })
    .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Modifiers, MouseWheelSource, RawInput, Rect, Sense, TouchPhase, pos2, vec2};

    /// Two controls of 50 points, one below the other, in a panel that scrolls.
    struct Bench {
        ctx: Context,
        time: f64,
        /// The values of the two controls.
        values: [f32; 2],
        /// The points that no control took.
        scrolled: Vec2,
        /// The movement of the controls to the top, as after a scroll.
        offset: f32,
        splits: usize,
        on: bool,
    }

    impl Bench {
        fn new() -> Self {
            let mut bench = Self {
                ctx: Context::default(),
                time: 0.0,
                values: [0.5; 2],
                scrolled: Vec2::ZERO,
                offset: 0.0,
                splits: 0,
                on: true,
            };
            // egui finds the control under the pointer from the pass before.
            bench.frame(0.0, vec![]);
            bench
        }

        fn frame(&mut self, seconds: f64, events: Vec<Event>) {
            self.time += seconds;
            let input = RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 200.0))),
                events,
                ..RawInput::default()
            };
            let ctx = self.ctx.clone();
            ctx.run_ui(input, |ui| {
                watch(ui.ctx(), self.on);
                for n in 0..2 {
                    let top = 50.0 * n as f32 - self.offset;
                    let rect = Rect::from_min_size(pos2(0.0, top), vec2(50.0, 50.0));
                    let id = Id::unique(("control", n));
                    let response = ui.interact(rect, id, Sense::click_and_drag());
                    self.values[n] += turn(ui, &response, id);
                }
                self.scrolled += ui.input(|i| i.smooth_scroll_delta);
                self.splits += usize::from(take_split(ui.ctx()));
            })
            .drop_without_applying_deltas();
        }

        /// Move the pointer to `y` and let it rest there for `seconds`.
        fn rest(&mut self, y: f32, seconds: f64) {
            self.frame(0.016, vec![Event::PointerMoved(pos2(25.0, y))]);
            self.frame(seconds, vec![]);
        }

        fn wheel(&mut self, delta: Vec2, unit: MouseWheelUnit, modifiers: Modifiers) {
            let event = Event::MouseWheel {
                unit,
                delta,
                phase: TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers,
            };
            let held = Event::ModifiersChanged(modifiers);
            self.frame(0.016, vec![held, event]);
        }

        fn line(&mut self, up: f32) {
            self.wheel(vec2(0.0, up), MouseWheelUnit::Line, Modifiers::NONE);
        }

        fn assert(&self, first: f32, second: f32) {
            let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
            assert!(
                near(self.values[0], first) && near(self.values[1], second),
                "{:?}, not {first} and {second}",
                self.values
            );
        }
    }

    #[test]
    fn a_step_turns_one_percent_after_a_rest_and_scrolls_nothing() {
        let mut bench = Bench::new();
        bench.rest(25.0, 0.5);
        for _ in 0..5 {
            bench.line(1.0);
        }
        bench.assert(0.55, 0.5);
        let shift = Modifiers::SHIFT;
        bench.wheel(vec2(0.0, -1.0), MouseWheelUnit::Line, shift);
        bench.assert(0.549, 0.5);
        for _ in 0..30 {
            bench.frame(0.016, vec![]);
        }
        assert_eq!(bench.scrolled, Vec2::ZERO);
        assert_eq!(bench.splits, 1, "one undo step");
        bench.frame(0.6, vec![]);
        bench.line(1.0);
        bench.assert(0.559, 0.5);
        assert_eq!(bench.splits, 3, "the end and the next start");
    }

    #[test]
    fn a_movement_less_than_the_rest_after_the_pointer_came_scrolls() {
        let mut bench = Bench::new();
        bench.rest(25.0, 0.3);
        // The movement stays with the panel, also after the rest.
        for _ in 0..60 {
            bench.line(1.0);
        }
        bench.assert(0.5, 0.5);
        assert!(bench.scrolled.y > 1_000.0);
    }

    #[test]
    fn a_movement_that_starts_outside_passes_the_controls() {
        let mut bench = Bench::new();
        bench.rest(150.0, 1.0);
        bench.line(1.0);
        for _ in 0..60 {
            bench.rest(25.0, 0.016);
            bench.line(1.0);
        }
        bench.assert(0.5, 0.5);
    }

    #[test]
    fn a_control_that_a_scroll_puts_under_the_pointer_waits_for_the_hand() {
        let mut bench = Bench::new();
        bench.rest(110.0, 1.0);
        bench.line(-1.0);
        bench.offset = -50.0;
        for _ in 0..10 {
            bench.frame(0.016, vec![]);
        }
        // The person looks at the panel, and the wheel shakes the mouse.
        bench.rest(111.0, 3.0);
        bench.line(-1.0);
        bench.assert(0.5, 0.5);
        bench.frame(1.0, vec![]);
        bench.rest(125.0, 0.5);
        bench.line(-1.0);
        bench.assert(0.5, 0.49);
    }

    #[test]
    fn small_movements_of_a_touchpad_add_up_to_steps() {
        let mut bench = Bench::new();
        bench.rest(25.0, 0.5);
        for _ in 0..19 {
            bench.wheel(vec2(0.3, 2.0), MouseWheelUnit::Point, Modifiers::NONE);
        }
        bench.assert(0.5, 0.5);
        bench.wheel(vec2(0.3, 2.0), MouseWheelUnit::Point, Modifiers::NONE);
        bench.assert(0.51, 0.5);
        for _ in 0..100 {
            bench.wheel(vec2(0.0, -1.6), MouseWheelUnit::Point, Modifiers::NONE);
        }
        bench.assert(0.47, 0.5);
        assert_eq!(bench.scrolled, Vec2::ZERO);
    }

    #[test]
    fn ctrl_alt_and_a_movement_to_the_side_turn_nothing() {
        for (delta, modifiers) in [
            (vec2(0.0, 1.0), Modifiers::CTRL | Modifiers::COMMAND),
            (vec2(0.0, 1.0), Modifiers::ALT),
            (vec2(1.0, 0.0), Modifiers::NONE),
            (vec2(1.0, 0.4), Modifiers::NONE),
        ] {
            let mut bench = Bench::new();
            bench.rest(25.0, 0.5);
            bench.wheel(delta, MouseWheelUnit::Line, modifiers);
            // The key goes up while the movement goes on.
            for _ in 0..5 {
                bench.line(1.0);
            }
            bench.assert(0.5, 0.5);
        }
    }

    #[test]
    fn the_other_control_waits_for_the_next_movement() {
        let mut bench = Bench::new();
        bench.rest(25.0, 0.5);
        bench.line(1.0);
        for _ in 0..40 {
            bench.rest(75.0, 0.016);
            bench.line(1.0);
        }
        // Back on the first control: the movement belongs to the panel now.
        bench.rest(25.0, 0.45);
        bench.line(1.0);
        bench.assert(0.51, 0.5);
    }

    #[test]
    fn the_switch_and_a_press_of_a_button_stop_the_wheel() {
        let mut bench = Bench::new();
        bench.on = false;
        bench.rest(25.0, 0.5);
        bench.line(1.0);
        bench.assert(0.5, 0.5);
        assert!(bench.scrolled.y > 0.0);
        let mut bench = Bench::new();
        bench.rest(25.0, 0.5);
        let press = Event::PointerButton {
            pos: pos2(25.0, 25.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        bench.frame(0.016, vec![press]);
        bench.line(1.0);
        bench.assert(0.5, 0.5);
    }
}
