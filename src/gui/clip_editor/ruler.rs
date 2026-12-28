//! The ruler above the notes: the bar numbers and the loop brace.

use eframe::egui::{
    Align2, Color32, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
};
use sounder_model::MIN_CLIP_TICKS;

use super::ClipEditorUi;
use super::drags::Drags;
use super::note_paint::play_line;
use super::open_clip::OpenClip;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::envelope::TimeAxis;
use crate::gui::info::Hint;
use crate::gui::label_font;
use crate::gui::theme::Palette;

/// The height of the ruler with the bar numbers and the loop brace in points.
pub(super) const RULER: f32 = 16.0;

/// The color of the loop brace.
const BRACE_COLOR: Color32 = Color32::from_rgb(230, 170, 70);

/// The loop brace: its place in this frame and the grid of its drags.
struct Brace<'a> {
    /// The rectangle of the ruler.
    rect: Rect,
    axis: &'a TimeAxis,
    clip: OpenClip<'a>,
    /// The x positions of the loop start and of the clip end.
    start: f32,
    end: f32,
    /// The step of the drags in ticks.
    step: f64,
}

impl Brace<'_> {
    /// The handle around `x`.
    fn handle(&self, x: f32) -> Rect {
        Rect::from_center_size(Pos2::new(x, self.rect.center().y), Vec2::new(10.0, RULER))
    }

    /// The tick on the grid at `x`. A drag past an edge acts on what the edge shows.
    fn snap(&self, x: f32) -> f64 {
        let tick = self.axis.tick_of(self.rect.x_range().clamp(x));
        (tick / self.step).round() * self.step
    }

    /// Tell if a drag to `start` changes the loop start.
    fn moves_start(&self, start: f64) -> bool {
        (start - self.clip.midi.loop_start()).abs() > 1e-6
    }
}

/// The ruler above the notes: the bar numbers and the loop brace from the
/// clip start to the clip end. A drag of the brace end changes the clip length.
pub(super) fn ruler(
    ui: &mut Ui,
    rect: Rect,
    axis: &TimeAxis,
    clip: OpenClip<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    draw_bars(ui, &painter, rect, axis, clip);
    let length = state.drags.length.unwrap_or(clip.midi.length());
    let loop_start = state.drags.loop_start.unwrap_or(clip.midi.loop_start());
    let brace = Brace {
        rect,
        axis,
        clip,
        start: axis.x_of(loop_start),
        end: axis.x_of(length),
        step: state
            .snap_step(clip.signature)
            .unwrap_or(f64::from(clip.signature.ticks_per_beat())),
    };
    draw_brace(&painter, &brace, loop_start);
    drag_loop(ui, &brace, &mut state.drags, actions);
    if clip.midi.looped {
        drag_loop_start(ui, &brace, &mut state.drags, actions);
    }
    drag_end(ui, &brace, &mut state.drags, actions);
    play_line(ui, rect, axis, state.play);
}

/// Draw the bar lines and the bar numbers. In a far view they do not show.
fn draw_bars(ui: &Ui, painter: &Painter, rect: Rect, axis: &TimeAxis, clip: OpenClip<'_>) {
    let palette = Palette::of_ui(ui);
    let bar = f64::from(clip.signature.ticks_per_bar());
    if bar * axis.points_per_tick < 16.0 {
        return;
    }
    let first = (axis.tick_of(rect.left()) / bar).floor().max(0.0) as u64;
    let last = (axis.tick_of(rect.right()) / bar).ceil() as u64;
    for index in first..=last {
        let x = axis.x_of(index as f64 * bar);
        painter.vline(x, rect.y_range(), Stroke::new(1.0, palette.ink(40)));
        painter.text(
            Pos2::new(x + 3.0, rect.top() + 1.0),
            Align2::LEFT_TOP,
            format!("{}", index + 1),
            label_font(ui.style()),
            palette.text,
        );
    }
}

/// Draw the brace and its handles. The brace of a clip without a loop is weak.
fn draw_brace(painter: &Painter, brace: &Brace<'_>, loop_start: f64) {
    let (rect, start, end) = (brace.rect, brace.start, brace.end);
    let color = if brace.clip.midi.looped {
        BRACE_COLOR
    } else {
        BRACE_COLOR.gamma_multiply(0.4)
    };
    // The part before the loop start plays one time: a thin line.
    if loop_start > 0.0 {
        painter.hline(
            brace.axis.x_of(0.0)..=start,
            rect.bottom() - 3.0,
            Stroke::new(1.0, color.gamma_multiply(0.6)),
        );
    }
    let bar = Rect::from_min_max(
        Pos2::new(start, rect.bottom() - 5.0),
        Pos2::new(end, rect.bottom() - 1.0),
    );
    painter.rect_filled(bar, 1.0, color);
    for x in [start, end] {
        painter.rect_filled(
            Rect::from_center_size(brace.handle(x).center(), Vec2::new(4.0, RULER - 2.0)),
            1.0,
            color,
        );
    }
}

/// Keep the place of the press of a drag on the brace.
fn start_drag(ui: &Ui, brace: &Brace<'_>, response: &Response, drags: &mut Drags) {
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        drags.brace = Some(brace.snap(origin.x));
    }
}

/// The middle of the brace: a drag moves the loop.
fn drag_loop(ui: &Ui, brace: &Brace<'_>, drags: &mut Drags, actions: &mut Vec<Action>) {
    let (rect, midi) = (brace.rect, brace.clip.midi);
    let left = brace.start + 6.0;
    let middle = Rect::from_min_max(
        Pos2::new(left, rect.top()),
        Pos2::new((brace.end - 6.0).max(left), rect.bottom()),
    );
    let middle = ui
        .interact(middle, Id::unique("clip loop brace"), Sense::drag())
        .on_hover_cursor(CursorIcon::Grab)
        .hint("Drag to move the loop. The notes outside the loop stay in the clip.");
    start_drag(ui, brace, &middle, drags);
    if middle.dragged()
        && let Some(origin) = drags.brace
        && let Some(pointer) = middle.interact_pointer_pos()
    {
        let span = midi.length() - midi.loop_start();
        let moved = (brace.snap(pointer.x) - origin).max(-midi.loop_start());
        drags.loop_start = Some(midi.loop_start() + moved);
        drags.length = Some(midi.loop_start() + moved + span);
    }
    if middle.drag_stopped()
        && drags.brace.take().is_some()
        && let (Some(start), Some(end)) = (drags.loop_start.take(), drags.length.take())
        && brace.moves_start(start)
    {
        actions.push(MidiClipAction::Loop(brace.clip.id, start, end).into());
    }
}

/// The handle of the loop start.
fn drag_loop_start(ui: &Ui, brace: &Brace<'_>, drags: &mut Drags, actions: &mut Vec<Action>) {
    let midi = brace.clip.midi;
    let response = ui
        .interact(brace.handle(brace.start), Id::unique("clip loop start handle"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .hint("Drag to change the loop start. The clip plays from its start one time, then repeats the loop.");
    start_drag(ui, brace, &response, drags);
    if response.dragged()
        && drags.brace.is_some()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let last = (midi.length() - brace.step).max(0.0);
        drags.loop_start = Some(brace.snap(pointer.x).clamp(0.0, last));
    }
    if response.drag_stopped()
        && drags.brace.take().is_some()
        && let Some(start) = drags.loop_start.take()
        && brace.moves_start(start)
    {
        actions.push(MidiClipAction::Loop(brace.clip.id, start, midi.length()).into());
    }
}

/// The handle of the clip end.
fn drag_end(ui: &Ui, brace: &Brace<'_>, drags: &mut Drags, actions: &mut Vec<Action>) {
    let midi = brace.clip.midi;
    let response = ui
        .interact(
            brace.handle(brace.end),
            Id::unique("clip end handle"),
            Sense::drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .hint("Drag to change the clip length. The notes after the end stay hidden in the clip.");
    start_drag(ui, brace, &response, drags);
    if response.dragged()
        && drags.brace.is_some()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let tick = brace.snap(pointer.x);
        drags.length = Some(tick.max(midi.loop_start() + brace.step).max(MIN_CLIP_TICKS));
    }
    if response.drag_stopped()
        && drags.brace.take().is_some()
        && let Some(length) = drags.length.take()
        && (length - midi.length()).abs() > 1e-6
    {
        actions.push(MidiClipAction::Length(brace.clip.id, length).into());
    }
}
