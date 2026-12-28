//! One clip on the timeline: its look, its clicks and drags, and its menu.

use eframe::egui::{
    self, Align2, Button, Color32, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui,
};
use sounder_core::time::MusicalPosition;
use sounder_engine::{ClipSource, TrackId};
use sounder_model::{TimelineClip, TimelineContent, TrackModel};

use super::clip_content::draw_content;
use super::clip_drag::{ClipDrag, DragKind, copies, stretch_factor};
use super::rows::row_timeline_rect;
use super::selection::{TimeRange, clips_between, clips_span};
use super::{ArrangementUi, ClipPayload};
use crate::audio_edit::SliceMode;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ClipAction, EditAction, ShowAction, TransportAction};
use crate::gui::edge_scroll::shown_part;
use crate::gui::info::Hint;
use crate::gui::theme::{Palette, on_color};
use crate::gui::{agents, audio_panel, menus, session};

/// The width of the trim zone at each clip edge in points.
const EDGE_WIDTH: f32 = 6.0;

/// Draw one clip and handle the clicks and drags on it.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
pub(super) fn clip_block(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    track: &TrackModel,
    index: usize,
    clip: &TimelineClip,
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let signature = settings.time_signature;
    // The length of a clip without warp follows the tempo map.
    let tempo = state
        .tempo_map
        .as_ref()
        .map_or(settings.tempo, |map| clip.mean_tempo(map, clip.end_on(map)));
    let row = row_timeline_rect(state, index);
    let left = state.x_of(clip.start());
    let right = state.x_of(clip.end(tempo)).max(left + 3.0);
    let rect = Rect::from_x_y_ranges(left..=right, row.top() + 2.0..=row.bottom() - 2.0);
    let dragging = state.drag.is_some_and(|d| d.clip == clip.id);
    // A dragged clip stays while the drag scrolls it out of the view.
    if !dragging && !rect.intersect(state.timeline).is_positive() {
        return;
    }
    let visible = shown_part(rect, state.timeline);
    // A clip that a drag copies stays: only a moved or trimmed clip is dim.
    let stays = dragging && copies(ui) && state.drag.is_some_and(|d| d.kind == DragKind::Move);
    let selected = state.is_selected(clip.id);
    let painter = ui.painter_at(state.timeline);
    let fill = if dragging && !stays {
        color.gamma_multiply(0.35)
    } else {
        color.gamma_multiply(0.75)
    };
    painter.rect_filled(rect, 3.0, fill);
    if controller.agent_changed_clip(clip.id) {
        agents::paint_mark(&painter, rect);
    }
    let title = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + 15.0));
    painter.rect_filled(title, 3.0, color);
    draw_content(
        &painter,
        state,
        clip,
        rect,
        tempo,
        controller.project().revision(),
        controller.missing_files(),
    );
    let stroke = if selected {
        let palette = Palette::of_ui(ui);
        palette.stroke(2.0, palette.selected)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(120))
    };
    painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    let name = painter
        .with_clip_rect(title.intersect(state.timeline))
        .text(
            Pos2::new(left.max(state.timeline.left()) + 4.0, rect.top() + 1.0),
            Align2::LEFT_TOP,
            &clip.name,
            FontId::proportional(11.0),
            on_color(color),
        );
    // The "W" of a warped clip, where the name leaves room for it. It is
    // grey for a clip that streams from disk.
    let corner = Pos2::new(right.min(state.timeline.right()) - 3.0, rect.top() + 1.0);
    let stream_warp =
        matches!(&clip.content, TimelineContent::Audio(a) if session::streams_with_warp(a));
    if matches!(&clip.content, TimelineContent::Audio(a) if a.warp.is_some())
        && corner.x - name.right() > 12.0
    {
        let ink = if stream_warp {
            Color32::from_black_alpha(90)
        } else {
            Color32::BLACK
        };
        session::warp_mark(&painter.with_clip_rect(visible), corner, ink);
    }

    let response = ui.interact(
        visible,
        Id::unique(("timeline clip", clip.id)),
        Sense::click_and_drag(),
    );
    // The hover text with the warp of an audio clip. The render state needs
    // the tempo map: only the clip under the pointer asks for it.
    let warp = match &clip.content {
        TimelineContent::Audio(audio) if response.hovered() => {
            let render = audio_panel::render_state(controller, ClipRef::Timeline(clip.id), audio);
            format!(". {}", audio_panel::warp_line(audio, render))
        }
        _ => String::new(),
    };
    let streams = matches!(&clip.content,
        TimelineContent::Audio(a) if matches!(a.clip.source, ClipSource::Stream(_)));
    let response = response.hint_with(|| {
        format!(
            "{} {}: {} to {}{warp}{}",
            clip.id,
            clip.name,
            MusicalPosition::from_ticks(clip.start(), signature),
            MusicalPosition::from_ticks(clip.end(tempo), signature),
            if stream_warp {
                format!(". {}", session::STREAM_WARP_HINT)
            } else if streams {
                ". The clip streams from disk".to_owned()
            } else {
                String::new()
            }
        )
    });
    let alt = ui.input(|input| input.modifiers.alt);
    let edge_at = |p: Pos2| {
        if p.x - rect.left() < EDGE_WIDTH {
            DragKind::TrimStart
        } else if rect.right() - p.x < EDGE_WIDTH {
            if alt {
                DragKind::Stretch
            } else {
                DragKind::TrimEnd
            }
        } else {
            DragKind::Move
        }
    };
    let edge = response.hover_pos().map(edge_at);
    if response.hovered() {
        let icon = match edge {
            Some(DragKind::Stretch) => CursorIcon::ResizeColumn,
            Some(DragKind::TrimStart | DragKind::TrimEnd) => CursorIcon::ResizeHorizontal,
            _ => CursorIcon::Grab,
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let shift_click = response.clicked() && ui.input(|i| i.modifiers.shift);
    if shift_click
        && let Some(anchor) = state.selected
        && let Some(ids) = clips_between(track, anchor, clip.id)
    {
        // Shift+click selects the clips from the selected clip to this clip on one track.
        state.range = None;
        state.selected = Some(anchor);
        state.extra = ids.into_iter().filter(|id| *id != anchor).collect();
        state.insert = Some(clip.end(settings.tempo));
        state.start_at_selection(controller);
    } else if response.clicked() {
        state.range = None;
        if ui.input(|i| i.modifiers.command) && state.selected.is_some() {
            // Ctrl+click adds the clip to the selection, or removes it.
            if state.selected == Some(clip.id) {
                state.selected = state.extra.pop();
            } else if let Some(at) = state.extra.iter().position(|id| *id == clip.id) {
                state.extra.remove(at);
            } else {
                state.extra.push(clip.id);
            }
        } else {
            state.selected = Some(clip.id);
            state.extra.clear();
            actions.push(ShowAction::Clip(ClipRef::Timeline(clip.id)).into());
        }
        state.selected_track = Some(track.id);
        // A paste goes after the clicked clip, as a copy of it would. The song
        // starts with the selection.
        state.insert = Some(clip.end(settings.tempo));
        state.start_at_selection(controller);
    }
    let is_midi = matches!(clip.content, TimelineContent::Midi(_));
    if response.double_clicked() {
        actions.push(ShowAction::Editor(ClipRef::Timeline(clip.id)).into());
    }
    // A drag starts after the pointer moved a few points: use the press position.
    let press = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        let kind = edge_at(position);
        if !state.is_selected(clip.id) {
            state.extra.clear();
        } else if let Some(old) = state.selected.filter(|old| *old != clip.id) {
            // The dragged clip becomes the main selection; the old one stays selected.
            state.extra.retain(|id| *id != clip.id);
            state.extra.push(old);
        }
        state.selected = Some(clip.id);
        state.selected_track = Some(track.id);
        let value = match kind {
            DragKind::Move | DragKind::TrimStart => clip.start(),
            DragKind::TrimEnd | DragKind::Stretch => clip.end(tempo),
        };
        if kind == DragKind::Move {
            egui::DragAndDrop::set_payload(ui.ctx(), ClipPayload(clip.id));
        }
        state.drag = Some(ClipDrag {
            clip: clip.id,
            kind,
            origin: state.tick_of(position.x),
            start: clip.start(),
            end: clip.end(tempo),
            track: track.id,
            value,
        });
    }
    if dragging
        && response.dragged()
        && let (Some(drag), Some(position)) = (state.drag, response.interact_pointer_pos())
    {
        let position = state.in_view(position);
        let delta = state.tick_of(position.x) - drag.origin;
        let base = match drag.kind {
            DragKind::Move | DragKind::TrimStart => drag.start,
            DragKind::TrimEnd | DragKind::Stretch => drag.end,
        };
        let value = if drag.kind == DragKind::Stretch {
            state.stretch_end(drag.start, drag.end - drag.start, base + delta, signature)
        } else {
            state.snapped(base + delta, signature)
        };
        let target = if drag.kind == DragKind::Move {
            state
                .rows
                .iter()
                .find(|(_, r)| r.y_range().contains(position.y))
                .map_or(drag.track, |(id, _)| *id)
        } else {
            drag.track
        };
        state.drag = Some(ClipDrag {
            value,
            track: target,
            ..drag
        });
    }
    if dragging
        && response.drag_stopped()
        && let Some(drag) = state.drag.take()
    {
        match drag.kind {
            DragKind::Move => {
                let row = |id: TrackId| {
                    controller
                        .project()
                        .tracks()
                        .iter()
                        .position(|t| t.id == id)
                        .unwrap_or_default() as isize
                };
                let rows = row(drag.track) - row(track.id);
                let ticks = drag.value - drag.start;
                let ids = state.selection();
                if ticks != 0.0 || rows != 0 {
                    actions.push(if copies(ui) {
                        Action::Clip(ClipAction::CopyBy(ids, ticks, rows))
                    } else if state.ripple && rows == 0 {
                        Action::Clip(ClipAction::RippleMove(ids, ticks))
                    } else if ids.len() > 1 {
                        Action::Clip(ClipAction::MoveAll(ids, ticks, rows))
                    } else {
                        let other = (rows != 0).then_some(drag.track);
                        Action::Clip(ClipAction::Move(clip.id, drag.value, other))
                    });
                    if let Some((start, _)) = clips_span(controller, &state.selection()) {
                        state.set_start_marker(start + ticks);
                    }
                }
            }
            DragKind::TrimStart if drag.value != drag.start => {
                actions.push(ClipAction::TrimStart(clip.id, drag.value).into());
            }
            DragKind::TrimEnd if drag.value != drag.end => {
                actions.push(ClipAction::TrimEnd(clip.id, drag.value).into());
            }
            DragKind::Stretch if drag.value != drag.end => {
                actions.push(ClipAction::Stretch(clip.id, stretch_factor(&drag)).into());
            }
            _ => {}
        }
    }

    let split_at = response
        .interact_pointer_pos()
        .map(|p| state.snapped(state.tick_of(p.x), signature));
    response.context_menu(|ui| {
        if is_midi && ui.button("Edit notes…").clicked() {
            actions.push(ShowAction::Editor(ClipRef::Timeline(clip.id)).into());
            ui.close();
        }
        menus::open_tab_item(
            ui,
            "Open as a tab",
            crate::settings::ViewTab::TimelineClip(clip.id),
            actions,
        );
        if ui.button("Split here").clicked() {
            actions.push(ClipAction::Split(
                clip.id,
                split_at.unwrap_or(settings.position),
            ).into());
            ui.close();
        }
        // The menu acts on all selected clips when this clip is one of them.
        let ids = if state.is_selected(clip.id) {
            state.selection()
        } else {
            vec![clip.id]
        };
        let item = |ui: &mut Ui, text: &str, key: &str| {
            ui.add(Button::new(text).shortcut_text(key)).clicked()
        };
        if item(ui, "Duplicate", "Ctrl+D") {
            actions.push(ClipAction::DuplicateAll(ids.clone()).into());
            ui.close();
        }
        if item(ui, "Copy", "Ctrl+C") {
            actions.push(ClipAction::Copy(ids.clone()).into());
            ui.close();
        }
        if item(ui, "Cut", "Ctrl+X") {
            actions.push(ClipAction::Cut(ids.clone()).into());
            ui.close();
        }
        if item(ui, "Delete", "Delete") {
            actions.push(if state.ripple {
                Action::Clip(ClipAction::RippleDelete(ids.clone()))
            } else {
                Action::Clip(ClipAction::DeleteAll(ids.clone()))
            });
            ui.close();
        }
        if item(ui, "Loop this", "Ctrl+Shift+L") {
            if let Some((start, end)) = clips_span(controller, &ids) {
                let (start, end) = state.loop_on_grid(start, end, signature);
                actions.push(TransportAction::LoopTicks(start, end).into());
            }
            ui.close();
        }
        // The time selection over this clip, else the time of the selected clips.
        let over = |range: &&TimeRange| {
            range.tracks.contains(&track.id)
                && range.start < clip.end(settings.tempo)
                && range.end > clip.start()
        };
        if let Some(range) = state.range.as_ref().filter(over) {
            let range = (range.tracks.as_slice(), range.start, range.end);
            menus::bounce_menu(ui, controller, range, actions);
        } else if let Some((start, end)) = clips_span(controller, &ids) {
            let project = controller.project();
            let mut tracks: Vec<TrackId> = Vec::new();
            for (owner, _) in ids.iter().filter_map(|id| project.clip(*id)) {
                if !tracks.contains(&owner) {
                    tracks.push(owner);
                }
            }
            menus::bounce_menu(ui, controller, (&tracks, start, end), actions);
        }
        ui.separator();
        let edit = |actions: &mut Vec<Action>, ui: &mut Ui, edit: EditAction| {
            actions.push(Action::Edit(edit));
            ui.close();
        };
        let tempo = settings.tempo;
        if ui
            .button("Consolidate")
            .hint("Join the clips in the range of this clip into one clip (Ctrl+J)")
            .clicked()
        {
            let action = EditAction::Consolidate(track.id, clip.start(), clip.end(tempo));
            edit(actions, ui, action);
        }
        if matches!(clip.content, TimelineContent::Midi(_)) {
            menus::freeze_clip_item(ui, controller, track.id, actions);
        }
        if let TimelineContent::Audio(audio) = &clip.content {
            let on = audio.warp.is_none();
            let text = if on { "Warp on" } else { "Warp off" };
            if item(ui, text, "W") {
                // The menu acts on the audio clips of the selection.
                for id in &ids {
                    if let Some((_, TimelineClip { content: TimelineContent::Audio(_), .. })) =
                        controller.project().clip(*id)
                    {
                        actions.push(audio_panel::warp_action(ClipRef::Timeline(*id), on));
                    }
                }
                ui.close();
            }
            if item(ui, "Open in the Clip tab", "Ctrl+Shift+W") {
                actions.push(ShowAction::Editor(ClipRef::Timeline(clip.id)).into());
                ui.close();
            }
            ui.menu_button("Quantize audio", |ui| {
                let mut settings = audio_panel::quantize_settings(ui.ctx());
                let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
                let mut percent = settings.strength * 100.0;
                let slider = egui::Slider::new(&mut percent, 0.0..=100.0)
                    .suffix(" %")
                    .fixed_decimals(0)
                    .text("Strength");
                sounder_ui::cell::slider_box(ui, slider, 5);
                settings.strength = percent / 100.0;
                audio_panel::set_quantize_settings(ui.ctx(), settings);
                for (name, quarters) in audio_panel::GRIDS {
                    if ui
                        .button(format!("To {name}"))
                        .hint("Put the hits of the clip on the grid with warp markers. Turns warp on.")
                        .clicked()
                    {
                        let grid = quarters * quarter;
                        settings.grid = grid;
                        audio_panel::set_quantize_settings(ui.ctx(), settings);
                        edit(
                            actions,
                            ui,
                            EditAction::QuantizeAudio(clip.id, grid, settings.strength),
                        );
                    }
                }
            });
            if ui
                .button("Crossfade into next clip")
                .hint("A crossfade of one beat into the next audio clip on this track")
                .clicked()
            {
                let beat = f64::from(signature.ticks_per_beat());
                edit(actions, ui, EditAction::CrossfadeNext(clip.id, beat));
            }
            ui.menu_button("Slice to drum track", |ui| {
                let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
                for (label, mode) in [
                    ("Transients", SliceMode::Transients),
                    ("1/16", SliceMode::Grid(quarter / 4.0)),
                    ("1/8", SliceMode::Grid(quarter / 2.0)),
                    ("1/4", SliceMode::Grid(quarter)),
                    (
                        "1 bar",
                        SliceMode::Grid(f64::from(signature.ticks_per_bar())),
                    ),
                ] {
                    if ui.button(label).clicked() {
                        edit(actions, ui, EditAction::Slice(clip.id, mode));
                    }
                }
            });
            if ui
                .button("Drums to MIDI")
                .hint(
                    "Put the kick, snare and hi-hat hits of this clip as notes on a new drum track",
                )
                .clicked()
            {
                edit(actions, ui, EditAction::DrumsToMidi(clip.id));
            }
        }
    });
}
