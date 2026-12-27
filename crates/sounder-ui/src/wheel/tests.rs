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
