//! The scroll of a view while a drag is at its edge.
//!
//! All views use [`step`]: the views with a time axis through [`scroll_time`], the Session
//! grid and the mixer through [`show_area`]. The speed depends on the time and on the
//! distance to the edge, not on the frame rate. The window asks for frames only while a drag
//! is in the edge zone and the view can still scroll to that side.

use std::time::Duration;

use eframe::egui::scroll_area::ScrollAreaOutput;
use eframe::egui::{
    Context, DragAndDrop, Id, Pos2, Rangef, Rect, ScrollArea, Ui, Vec2, Vec2b, vec2,
};

/// The width of the edge zone in points. A small view has a smaller zone.
const ZONE: f32 = 24.0;

/// The largest part of a view that one edge zone takes.
const ZONE_PART: f32 = 0.25;

/// The time in seconds that a drag stays in the zone before the view scrolls: a
/// drag that starts near an edge or goes across it does not move the view.
const WAIT: f64 = 0.3;

/// The speed at the edge in view sizes for each second.
const SPEED: f32 = 1.5;

/// The longest time of one step in seconds, after a slow frame.
const LONGEST_STEP: f32 = 0.1;

/// The smallest scroll in points: a rounding error asks for no frame.
const SMALLEST: f32 = 0.1;

/// The time of a drag in an edge zone.
#[derive(Debug, Clone, Copy)]
struct Stay {
    /// The time in seconds when the drag came into the zone.
    since: f64,
    /// The last frame of the drag in the zone.
    pass: u64,
}

/// Give the speed (-1 to 1) at `at` in a view with the range `view`: 0 out of the
/// zones, and ±1 at an edge and past it.
fn speed(at: f32, view: Rangef) -> f32 {
    let zone = ZONE.min(view.span() * ZONE_PART).max(1.0);
    let depth = |distance: f32| (1.0 - distance / zone).clamp(0.0, 1.0).powi(2);
    depth(view.max - at) - depth(at - view.min)
}

/// Give the scroll in points of this frame for a drag with the pointer at `pointer`
/// in the view `view`. Positive values show more of the right and the lower side.
///
/// `room` has the way that the view can still scroll: `min` to the left and up (zero or
/// less), `max` to the right and down. The scroll never leaves it. The frame of a
/// release or of Escape gives zero, so a drop lands on the picture that the person sees.
/// A long press is a drag for egui, but it scrolls only after the pointer moved.
pub fn step(ctx: &Context, id: Id, pointer: Pos2, view: Rect, room: Rect) -> Vec2 {
    let click = ctx.options(|o| o.input_options.max_click_dist);
    let (moved, now, time) = ctx.input(|i| {
        let origin = i
            .pointer
            .press_origin()
            .filter(|_| i.pointer.primary_down());
        let moved = origin.is_some_and(|origin| origin.distance(pointer) > click);
        (moved, i.time, i.stable_dt.min(LONGEST_STEP))
    });
    let part = |at: f32, view: Rangef, room: Rangef| {
        let speed = speed(at, view);
        let left = if speed < 0.0 { -room.min } else { room.max };
        if left > SMALLEST { speed } else { 0.0 }
    };
    let speed = vec2(
        part(pointer.x, view.x_range(), room.x_range()),
        part(pointer.y, view.y_range(), room.y_range()),
    );
    if !moved || ctx.dragged_id().is_none() || speed == Vec2::ZERO {
        return Vec2::ZERO;
    }
    let key = id.with("edge scroll");
    let pass = ctx.cumulative_pass_nr();
    let since = ctx.data_mut(|data| {
        let last = data.get_temp::<Stay>(key);
        // A drag that left the zone starts again.
        let since = last.filter(|stay| stay.pass + 1 >= pass);
        let since = since.map_or(now, |stay| stay.since);
        data.insert_temp(key, Stay { since, pass });
        since
    });
    let wait = WAIT - (now - since);
    if wait > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
        return Vec2::ZERO;
    }
    ctx.request_repaint();
    (speed * SPEED * time * view.size()).clamp(room.min.to_vec2(), room.max.to_vec2())
}

/// Give the place in `view` that is nearest to `pointer`: a drag past an edge acts on
/// what the edge shows.
pub fn in_view(view: Rect, pointer: Pos2) -> Pos2 {
    // The bottom line belongs to the row under the view.
    view.with_max_y(view.bottom() - 0.5).clamp(pointer)
}

/// Give the part of `rect` in `view`, or an empty place out of the view: a widget there
/// gets no clicks, but its drag goes on.
pub fn shown_part(rect: Rect, view: Rect) -> Rect {
    let part = rect.intersect(view);
    if part.is_positive() {
        part
    } else {
        Rect::from_min_size(rect.min, Vec2::ZERO)
    }
}

/// Scroll a view with a time axis on `axes` while a drag is at its edge.
///
/// `time` is the first tick of the view and its largest value, with `points_per_tick`.
/// `rows` is the vertical scroll in points and its largest value.
pub fn scroll_time(
    ctx: &Context,
    id: Id,
    axes: Vec2b,
    view: Rect,
    points_per_tick: f64,
    (time, last): (&mut f64, f64),
    (rows, max): (&mut f32, f32),
) {
    let pointer = ctx.pointer_latest_pos().filter(|_| axes.any());
    let Some(pointer) = pointer else { return };
    let points = |ticks: f64| (ticks * points_per_tick) as f32;
    let mut room = Rect::from_min_max(Pos2::ZERO, Pos2::ZERO);
    if axes.x {
        (room.min.x, room.max.x) = (-points(*time), points((last - *time).max(0.0)));
    }
    if axes.y {
        (room.min.y, room.max.y) = (-*rows, max - *rows);
    }
    let way = step(ctx, id, pointer, view, room);
    *time = (*time + f64::from(way.x) / points_per_tick).max(0.0);
    *rows += way.y;
}

/// The place of a scroll area in the last frame.
#[derive(Debug, Clone, Copy)]
struct Shown {
    view: Rect,
    content: Vec2,
    offset: Vec2,
}

/// Show `area`, and scroll it on `axes` while a drag of an item is at its edge. `id` keeps
/// the place of the area.
pub fn show_area<R>(
    ui: &mut Ui,
    id: Id,
    mut area: ScrollArea,
    axes: Vec2b,
    contents: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    let key = id.with("scroll area");
    // The scroll comes before the contents: the frame of a drop shows the items at
    // the places that the pointer found.
    if axes.any()
        && DragAndDrop::has_any_payload(ui.ctx())
        && let Some(last) = ui.data(|data| data.get_temp::<Shown>(key))
        && ui.rect_contains_pointer(last.view)
        && let Some(pointer) = ui.ctx().pointer_latest_pos()
    {
        let rest = (last.content - last.view.size() - last.offset).max(Vec2::ZERO);
        let room = Rect::from_min_max(
            (-last.offset * axes.to_vec2()).to_pos2(),
            (rest * axes.to_vec2()).to_pos2(),
        );
        let way = step(ui.ctx(), id, pointer, last.view, room);
        if way != Vec2::ZERO {
            area = area.scroll_offset(last.offset + way);
        }
    }
    let output = area.show(ui, contents);
    let shown = Shown {
        view: output.inner_rect,
        content: output.content_size,
        offset: output.state.clamped_offset(),
    };
    ui.data_mut(|data| data.insert_temp(key, shown));
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput, pos2};

    const VIEW: Rect = Rect::from_min_max(pos2(100.0, 50.0), pos2(1100.0, 450.0));

    /// The press of [`hold`] is at this place.
    const PRESS: Pos2 = pos2(300.0, 200.0);

    /// Drag to `pointer` and stay there for `seconds` with `rate` frames each second in a view that
    /// can scroll by `room`. Give the scroll and the number of frames that asked for the next
    /// frame at once.
    fn hold(pointer: Pos2, room: Rect, (seconds, rate): (f64, f64)) -> (Vec2, usize) {
        let ctx = Context::default();
        let (mut way, mut asked) = (Vec2::ZERO, 0);
        for frame in 1..=(seconds * rate).round() as usize {
            let mut input = RawInput {
                time: Some(frame as f64 / rate),
                predicted_dt: (1.0 / rate) as f32,
                ..RawInput::default()
            };
            if frame == 1 {
                input.events = vec![Event::PointerMoved(PRESS)];
            } else if frame == 2 {
                input.events = vec![
                    Event::PointerButton {
                        pos: PRESS,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                    Event::PointerMoved(pointer),
                ];
            }
            let mut output = ctx.run_ui(input, |ui| {
                ui.interact(VIEW, Id::unique("item"), eframe::egui::Sense::drag());
                way += step(
                    ui.ctx(),
                    Id::unique("test"),
                    pointer,
                    VIEW,
                    room.translate(-way),
                );
            });
            output.textures_delta.clear();
            // The first frames of a context and the press ask for a second frame.
            let delay = output.viewport_output[&eframe::egui::ViewportId::ROOT].repaint_delay;
            asked += usize::from(frame > 5 && delay.is_zero());
        }
        (way, asked)
    }

    fn free() -> Rect {
        Rect::from_min_max(pos2(-9e9, -9e9), pos2(9e9, 9e9))
    }

    #[test]
    fn the_speed_grows_toward_the_edge() {
        let view = Rangef::new(0.0, 1000.0);
        let speeds = [500.0, 970.0, 980.0, 990.0, 1000.0, 1200.0].map(|at| speed(at, view));
        assert_eq!(speeds[..2], [0.0, 0.0]);
        assert!(speeds[1] < speeds[2] && speeds[2] < speeds[3] && speeds[3] < speeds[4]);
        assert_eq!(speeds[4..], [1.0, 1.0]);
        assert_eq!(speed(0.0, view), -1.0);
        // The zones of a small view leave its middle free.
        assert_eq!(speed(20.0, Rangef::new(0.0, 40.0)), 0.0);
    }

    #[test]
    fn the_way_depends_on_the_time_and_not_on_the_frames() {
        let ways = [30.0, 60.0, 144.0].map(|rate| {
            let corner = VIEW.right_bottom();
            hold(corner, free(), (2.3, rate)).0
        });
        for way in ways {
            // Two seconds after the wait.
            assert!((way.x - 3000.0).abs() < 110.0, "{ways:?}");
            assert!((way.y - 1200.0).abs() < 44.0, "{ways:?}");
        }
    }

    #[test]
    fn a_short_stay_and_the_middle_scroll_nothing_and_ask_for_no_frames() {
        let edge = VIEW.right_center();
        let (way, asked) = hold(edge, free(), (0.25, 60.0));
        assert_eq!((way, asked), (Vec2::ZERO, 0));
        let (way, asked) = hold(VIEW.center(), free(), (2.0, 60.0));
        assert_eq!((way, asked), (Vec2::ZERO, 0));
    }

    #[test]
    fn a_place_out_of_the_view_goes_to_its_edge() {
        let far = pos2(9000.0, 9000.0);
        assert_eq!(in_view(VIEW, far), pos2(1100.0, 449.5));
        assert_eq!(in_view(VIEW, PRESS), PRESS);
        let part = shown_part(Rect::from_min_max(PRESS, far), VIEW);
        assert_eq!(part, Rect::from_min_max(PRESS, VIEW.max));
        let out = shown_part(Rect::from_min_size(far, Vec2::splat(9.0)), VIEW);
        assert_eq!(out, Rect::from_min_size(far, Vec2::ZERO));
    }

    #[test]
    fn the_scroll_ends_at_the_limit_and_asks_for_no_more_frames() {
        let edge = VIEW.right_center();
        let none = Rect::from_min_max(Pos2::ZERO, Pos2::ZERO);
        assert_eq!(hold(edge, none, (1.0, 60.0)), (Vec2::ZERO, 0));
        // 1500 points for each second: 300 points take 12 frames.
        let small = Rect::from_min_max(Pos2::ZERO, pos2(300.0, 0.0));
        let (way, asked) = hold(edge, small, (5.0, 60.0));
        assert!((way.x - 300.0).abs() <= SMALLEST, "{way:?}");
        assert!((11..=14).contains(&asked), "{asked} frames");
    }
}
