//! One clip on the timeline: its look and its clicks.

use eframe::egui::{
    Align2, Color32, CursorIcon, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui,
};
use sounder_core::time::MusicalPosition;
use sounder_engine::ClipSource;
use sounder_model::{AutomationOwner, TimelineClip, TimelineContent, TrackModel};

use super::ArrangementUi;
use super::automation_lanes::{LaneRows, automation_lanes};
use super::clip_content::draw_content;
use super::clip_drag::{DragKind, copies, drag_clip, kind_at};
use super::clip_menu::clip_menu;
use super::rows::{TrackRow, lane_height, row_timeline_rect, shown_tracks};
use super::selection::clips_between;
use super::take_lanes::take_lanes;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ShowAction};
use crate::gui::edge_scroll::shown_part;
use crate::gui::info::Hint;
use crate::gui::theme::{Palette, on_color};
use crate::gui::{agents, audio_panel, menus, session};

/// The height of the title of a clip in points.
const TITLE_HEIGHT: f32 = 15.0;

/// A clip with its place on the timeline in this frame.
#[derive(Clone, Copy)]
pub(super) struct ClipBlock<'a> {
    pub(super) track: &'a TrackModel,
    pub(super) clip: &'a TimelineClip,
    /// The full rectangle of the clip.
    pub(super) rect: Rect,
    /// The part of `rect` that takes the pointer.
    visible: Rect,
    color: Color32,
    /// The tempo that gives the length of the clip.
    pub(super) tempo: f64,
    /// Tells if a drag of this clip ran at the start of the frame.
    pub(super) dragging: bool,
}

impl ClipBlock<'_> {
    /// The end of the clip in ticks.
    pub(super) fn end(&self) -> f64 {
        self.clip.end(self.tempo)
    }

    /// Tell if the clip streams from disk and has warp.
    fn streams_with_warp(&self) -> bool {
        matches!(&self.clip.content,
            TimelineContent::Audio(audio) if session::streams_with_warp(audio))
    }
}

/// Show the clips, the automation lanes and the take lanes of all tracks.
pub(super) fn track_clips(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    for row in shown_tracks(controller.project()) {
        for clip in &row.track.clips {
            show_clip(ui, controller, state, (row, clip), actions);
        }
        let height = state.rows.clip_height(row.index);
        let lanes = LaneRows {
            owner: AutomationOwner::Track(row.track.id),
            lanes: &row.track.automation,
            top: state.rows.top(row.index) + height,
            height: lane_height(height),
            color: row.color,
        };
        automation_lanes(ui, controller, state, &lanes, actions);
        take_lanes(ui, controller, state, row, actions);
    }
}

/// Draw one clip and handle the clicks and drags on it.
fn show_clip(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    (row, clip): (TrackRow<'_>, &TimelineClip),
    actions: &mut Vec<Action>,
) {
    let Some(block) = place_clip(controller, state, row, clip) else {
        return;
    };
    paint_clip(ui, controller, state, &block);
    let response = ui.interact(
        block.visible,
        Id::unique(("timeline clip", clip.id)),
        Sense::click_and_drag(),
    );
    let response = clip_hint(controller, &block, response);
    show_cursor(ui, &block, &response);
    click_clip(ui, controller, state, &block, &response, actions);
    drag_clip(ui, controller, state, &block, &response, actions);
    clip_menu(controller, state, &block, &response, actions);
}

/// Give the clip its place, or `None` if it is out of the view.
fn place_clip<'a>(
    controller: &Controller,
    state: &ArrangementUi,
    row: TrackRow<'a>,
    clip: &'a TimelineClip,
) -> Option<ClipBlock<'a>> {
    // The length of a clip without warp follows the tempo map.
    let tempo = (state.grid.map.as_ref()).map_or(controller.settings().tempo, |map| {
        clip.mean_tempo(map, clip.end_on(map))
    });
    let place = row_timeline_rect(state, row.index);
    let left = state.view.x_of(clip.start());
    let right = state.view.x_of(clip.end(tempo)).max(left + 3.0);
    let rect = Rect::from_x_y_ranges(left..=right, place.top() + 2.0..=place.bottom() - 2.0);
    let dragging = state.drags.clip.is_some_and(|d| d.clip == clip.id);
    // A dragged clip stays while the drag scrolls it out of the view.
    if !dragging && !rect.intersect(state.view.timeline).is_positive() {
        return None;
    }
    Some(ClipBlock {
        track: row.track,
        clip,
        rect,
        visible: shown_part(rect, state.view.timeline),
        color: clip.color.map_or(row.color, menus::palette_color),
        tempo,
        dragging,
    })
}

/// Paint the clip: its body, its title, its content and its frame.
fn paint_clip(ui: &Ui, controller: &Controller, state: &mut ArrangementUi, block: &ClipBlock<'_>) {
    let ClipBlock { rect, color, .. } = *block;
    // A clip that a drag copies stays: only a moved or trimmed clip is dim.
    let moves = state.drags.clip.is_some_and(|d| d.kind == DragKind::Move);
    let dim = block.dragging && !(copies(ui) && moves);
    let painter = ui.painter_at(state.view.timeline);
    let fill = color.gamma_multiply(if dim { 0.35 } else { 0.75 });
    painter.rect_filled(rect, 3.0, fill);
    if controller.agent_changed_clip(block.clip.id) {
        agents::paint_mark(&painter, rect);
    }
    let title = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + TITLE_HEIGHT));
    painter.rect_filled(title, 3.0, color);
    draw_content(&painter, controller, state, block);
    let stroke = if state.selection.contains(block.clip.id) {
        let palette = Palette::of_ui(ui);
        palette.stroke(2.0, palette.selected)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(120))
    };
    painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    paint_title(&painter, state.view.timeline, block, title);
}

/// Paint the name of the clip and the "W" of a warped clip in `title`.
fn paint_title(painter: &Painter, timeline: Rect, block: &ClipBlock<'_>, title: Rect) {
    let rect = block.rect;
    let name = painter.with_clip_rect(title.intersect(timeline)).text(
        Pos2::new(rect.left().max(timeline.left()) + 4.0, rect.top() + 1.0),
        Align2::LEFT_TOP,
        &block.clip.name,
        FontId::proportional(11.0),
        on_color(block.color),
    );
    // The "W" shows where the name leaves room for it. It is
    // grey for a clip that streams from disk.
    let corner = Pos2::new(rect.right().min(timeline.right()) - 3.0, rect.top() + 1.0);
    let warped = matches!(&block.clip.content, TimelineContent::Audio(a) if a.warp.is_some());
    if warped && corner.x - name.right() > 12.0 {
        let ink = if block.streams_with_warp() {
            Color32::from_black_alpha(90)
        } else {
            Color32::BLACK
        };
        session::warp_mark(&painter.with_clip_rect(block.visible), corner, ink);
    }
}

/// Add the hint: the name, the place and the warp of the clip.
fn clip_hint(controller: &Controller, block: &ClipBlock<'_>, response: Response) -> Response {
    let clip = block.clip;
    // The render state needs the tempo map: only the clip under the pointer asks for it.
    let warp = match &clip.content {
        TimelineContent::Audio(audio) if response.hovered() => {
            let render = audio_panel::render_state(controller, ClipRef::Timeline(clip.id), audio);
            format!(". {}", audio_panel::warp_line(audio, render))
        }
        _ => String::new(),
    };
    let streams = matches!(&clip.content,
        TimelineContent::Audio(a) if matches!(a.clip.source, ClipSource::Stream(_)));
    let signature = controller.settings().time_signature;
    response.hint_with(|| {
        format!(
            "{} {}: {} to {}{warp}{}",
            clip.id,
            clip.name,
            MusicalPosition::from_ticks(clip.start(), signature),
            MusicalPosition::from_ticks(block.end(), signature),
            if block.streams_with_warp() {
                format!(". {}", session::STREAM_WARP_HINT)
            } else if streams {
                ". The clip streams from disk".to_owned()
            } else {
                String::new()
            }
        )
    })
}

/// Show with the cursor what a drag at the pointer does.
fn show_cursor(ui: &Ui, block: &ClipBlock<'_>, response: &Response) {
    if !response.hovered() {
        return;
    }
    let icon = match response.hover_pos().map(|p| kind_at(ui, block.rect, p)) {
        Some(DragKind::Stretch) => CursorIcon::ResizeColumn,
        Some(DragKind::TrimStart | DragKind::TrimEnd) => CursorIcon::ResizeHorizontal,
        _ => CursorIcon::Grab,
    };
    ui.ctx().set_cursor_icon(icon);
}

/// Handle the clicks: a click selects the clip, Shift and Ctrl select more clips, and a
/// double-click opens the editor.
fn click_clip(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    block: &ClipBlock<'_>,
    response: &Response,
    actions: &mut Vec<Action>,
) {
    let clip = block.clip;
    if response.clicked() {
        let modifiers = ui.input(|input| input.modifiers);
        let anchor = state.selection.clip.filter(|_| modifiers.shift);
        let between = anchor.and_then(|anchor| {
            clips_between(block.track, anchor, clip.id).map(|clips| (anchor, clips))
        });
        if let Some((anchor, clips)) = between {
            // Shift+click selects the clips from the selected clip to this clip on one track.
            state.selection.select(&[anchor]);
            state.selection.extra = clips.into_iter().filter(|id| *id != anchor).collect();
        } else {
            if modifiers.command && state.selection.clip.is_some() {
                state.selection.range = None;
                state.selection.toggle(clip.id);
            } else {
                state.selection.select(&[clip.id]);
                actions.push(ShowAction::Clip(ClipRef::Timeline(clip.id)).into());
            }
            state.selection.track = Some(block.track.id);
        }
        // A paste goes after the clicked clip, as a copy of it would. The song
        // starts with the selection.
        state.selection.insert = Some(clip.end(controller.settings().tempo));
        state.start_at_selection(controller);
    }
    if response.double_clicked() {
        actions.push(ShowAction::Editor(ClipRef::Timeline(clip.id)).into());
    }
}
