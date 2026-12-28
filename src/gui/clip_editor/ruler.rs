//! The ruler above the notes: the bar numbers and the loop brace.

use eframe::egui::{Align2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_core::time::TimeSignature;
use sounder_model::{MIN_CLIP_TICKS, MidiClip};

use super::ClipEditorUi;
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::envelope::TimeAxis;
use crate::gui::info::Hint;
use crate::gui::label_font;
use crate::gui::theme::Palette;

/// The height of the ruler with the bar numbers and the loop brace in points.
pub(super) const RULER: f32 = 16.0;

/// The color of the loop brace.
const BRACE_COLOR: Color32 = Color32::from_rgb(230, 170, 70);

/// The ruler above the notes: the bar numbers and the loop brace from the
/// clip start to the clip end. A drag of the brace end changes the clip length.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
pub(super) fn ruler(
    ui: &mut Ui,
    rect: Rect,
    axis: &TimeAxis,
    midi: &MidiClip,
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let palette = Palette::of_ui(ui);
    let bar = f64::from(signature.ticks_per_bar());
    let first = (axis.tick_of(rect.left()) / bar).floor().max(0.0) as u64;
    let last = (axis.tick_of(rect.right()) / bar).ceil() as u64;
    if bar * axis.points_per_tick >= 16.0 {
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
    let length = state.length_drag.unwrap_or(midi.length());
    let loop_start = state.loop_start_drag.unwrap_or(midi.loop_start());
    let start = axis.x_of(loop_start);
    let end = axis.x_of(length);
    let color = if midi.looped {
        BRACE_COLOR
    } else {
        BRACE_COLOR.gamma_multiply(0.4)
    };
    // The part before the loop start plays one time: a thin line.
    if loop_start > 0.0 {
        painter.hline(
            axis.x_of(0.0)..=start,
            rect.bottom() - 3.0,
            Stroke::new(1.0, color.gamma_multiply(0.6)),
        );
    }
    let brace = Rect::from_min_max(
        Pos2::new(start, rect.bottom() - 5.0),
        Pos2::new(end, rect.bottom() - 1.0),
    );
    painter.rect_filled(brace, 1.0, color);
    let handle =
        |x: f32| Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(10.0, RULER));
    for x in [start, end] {
        painter.rect_filled(
            Rect::from_center_size(handle(x).center(), Vec2::new(4.0, RULER - 2.0)),
            1.0,
            color,
        );
    }
    let step = state
        .step(signature)
        .filter(|_| state.snap)
        .unwrap_or(f64::from(signature.ticks_per_beat()));
    // A drag past an edge acts on what the edge shows.
    let snap = |x: f32| (axis.tick_of(rect.x_range().clamp(x)) / step).round() * step;
    // The middle of the brace moves the loop, the handles move its ends.
    let middle = Rect::from_min_max(
        Pos2::new(start + 6.0, rect.top()),
        Pos2::new((end - 6.0).max(start + 6.0), rect.bottom()),
    );
    let middle = ui
        .interact(middle, Id::unique("clip loop brace"), Sense::drag())
        .on_hover_cursor(CursorIcon::Grab)
        .hint("Drag to move the loop. The notes outside the loop stay in the clip.");
    if middle.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        state.brace_origin = snap(origin.x);
    }
    if middle.dragged()
        && let Some(pointer) = middle.interact_pointer_pos()
    {
        let span = midi.length() - midi.loop_start();
        let moved = (snap(pointer.x) - state.brace_origin).max(-midi.loop_start());
        state.loop_start_drag = Some(midi.loop_start() + moved);
        state.length_drag = Some(midi.loop_start() + moved + span);
    }
    if middle.drag_stopped()
        && let (Some(start), Some(end)) = (state.loop_start_drag.take(), state.length_drag.take())
        && (start - midi.loop_start()).abs() > 1e-6
    {
        actions.push(MidiClipAction::Loop(clip, start, end).into());
    }
    if midi.looped {
        let response = ui
            .interact(handle(start), Id::unique("clip loop start handle"), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal)
            .hint("Drag to change the loop start. The clip plays from its start one time, then repeats the loop.");
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            state.loop_start_drag =
                Some(snap(pointer.x).clamp(0.0, (midi.length() - step).max(0.0)));
        }
        if response.drag_stopped()
            && let Some(start) = state.loop_start_drag.take()
            && (start - midi.loop_start()).abs() > 1e-6
        {
            actions.push(MidiClipAction::Loop(clip, start, midi.length()).into());
        }
    }
    let response = ui
        .interact(handle(end), Id::unique("clip end handle"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
        .hint("Drag to change the clip length. The notes after the end stay hidden in the clip.");
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let tick = snap(pointer.x);
        state.length_drag = Some(tick.max(midi.loop_start() + step).max(MIN_CLIP_TICKS));
    }
    if response.drag_stopped()
        && let Some(length) = state.length_drag.take()
        && (length - midi.length()).abs() > 1e-6
    {
        actions.push(MidiClipAction::Length(clip, length).into());
    }
    let x = state.play.map(|play| axis.x_of(play));
    if let Some(x) = x.filter(|x| rect.x_range().contains(*x)) {
        painter.vline(x, rect.y_range(), Stroke::new(1.5, Palette::of_ui(ui).play));
    }
}
