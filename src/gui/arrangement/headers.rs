//! The headers of the tracks, the return tracks and the master.

use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, Sense, Ui, Vec2};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::AutomationOwner;
use sounder_ui::widgets::level_bar;

use super::group_frames::Frames;
use super::rows::{CHANNEL_ROW, LANE_HEIGHT, lane_height};
use super::{ArrangementUi, HEADER_WIDTH, RULER_HEIGHT, lane_headers, section_bar};
use crate::controller::Controller;
use crate::gui::actions::{Action, SelectAction, ShowAction, TrackAction};
use crate::gui::groups::{self, Order};
use crate::gui::info::Hint;
use crate::gui::mixer::MeterDisplay;
use crate::gui::theme::Palette;
use crate::gui::{
    View, agents, devices, engine_load, label_font, menus, mixer, synth_skin, track_controls,
    track_name,
};

/// The smallest clip row height that shows the buttons of the track header.
const BUTTONS_HEIGHT: f32 = 48.0;

/// The distance of the buttons from the top of the track header in points.
const BUTTONS_TOP: f32 = 25.0;

/// The smallest clip row height with a place for the CPU load of the track
/// under the buttons: the default height has it.
const LOAD_CELL_HEIGHT: f32 = 56.0;

/// The width of the level meter at the right edge of a track header in points.
const METER_WIDTH: f32 = 4.0;

/// The height of the zone at the bottom edge of a track header that a drag
/// takes as a change of the track height, in points.
const EDGE_HEIGHT: f32 = 5.0;

/// The height of the place of the button "+ Track" under the last header in points.
pub(super) const ADD_TRACK_HEIGHT: f32 = 30.0;

/// Show the header of the automation row of a return track or the master.
fn channel_header(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    (owner, rect): (AutomationOwner, Rect),
    column: Rect,
    actions: &mut Vec<Action>,
) {
    let lanes = controller.project().lanes(owner).unwrap_or_default();
    lane_headers::show(
        ui,
        controller,
        owner,
        lanes,
        (rect.top() + CHANNEL_ROW, LANE_HEIGHT),
        column,
        actions,
    );
    let row = Rect::from_min_size(
        Pos2::new(column.left(), rect.top()),
        Vec2::new(state.header_width, CHANNEL_ROW),
    );
    if row.top() < column.top() || row.bottom() > column.bottom() {
        return;
    }
    ui.painter().rect_filled(row, 0.0, ui.visuals().panel_fill);
    let header = ui
        .interact(
            row,
            Id::unique(("arrangement channel header", owner)),
            Sense::click(),
        )
        .hint(
            "The automation of this channel. Click to show its devices, right-click for its menu",
        );
    if header.clicked() {
        actions.push(SelectAction::Channel(owner.channel()).into());
    }
    header.context_menu(|ui| {
        let ret = match owner {
            AutomationOwner::Return(id) => controller.project().return_track(id),
            _ => None,
        };
        menus::bus_menu(ui, controller, ret, View::Arrangement, actions);
    });
    let name = match owner {
        AutomationOwner::Return(id) => controller
            .project()
            .return_track(id)
            .map_or_else(|| id.to_string(), |r| format!("{} (return)", r.name)),
        _ => "Master".to_owned(),
    };
    ui.painter().text(
        row.left_center() + Vec2::new(10.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.0),
        ui.visuals().strong_text_color(),
    );
    let button = Rect::from_min_size(
        Pos2::new(row.right() - 34.0, row.top() + 3.0),
        Vec2::new(28.0, 20.0),
    );
    ui.put(button, |ui: &mut Ui| {
        automation_button(ui, owner.channel(), actions)
    });
}

/// Show the button "A" that opens the window "Add automation" for `channel`.
fn automation_button(
    ui: &mut Ui,
    channel: ChannelTarget,
    actions: &mut Vec<Action>,
) -> egui::Response {
    let response = ui.button("A").hint(
        "Add automation: find the volume, a knob of the instrument or a knob of an effect, and \
         draw its changes along the song",
    );
    if response.clicked() {
        actions.push(ShowAction::ChooseAutomation(channel).into());
    }
    response
}

/// The track headers: name, arm, mute and solo.
pub(super) fn track_headers(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    frames: &Frames,
    meters: &MeterDisplay,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let column = Rect::from_min_max(
        Pos2::new(
            state.timeline.left() - state.header_width,
            state.timeline.top(),
        ),
        Pos2::new(state.timeline.left(), state.timeline.bottom()),
    );
    let corner = Rect::from_min_max(
        Pos2::new(column.left(), state.ruler_top),
        Pos2::new(column.right(), state.ruler_top + RULER_HEIGHT),
    );
    let painter = ui.painter();
    let bar = Rect::from_min_size(
        corner.left_top() - Vec2::new(0.0, section_bar::HEIGHT),
        Vec2::new(state.header_width, section_bar::HEIGHT),
    );
    painter.rect_filled(bar.union(corner), 0.0, ui.visuals().faint_bg_color);
    painter.text(
        bar.left_center() + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        "Sections",
        label_font(ui.style()),
        ui.visuals().text_color(),
    );
    painter.text(
        corner.left_center() + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        controller
            .tempo_timeline_48k()
            .position(controller.settings().position)
            .to_string(),
        FontId::monospace(13.0),
        ui.visuals().strong_text_color(),
    );
    frames.show_chip(ui, project, state, corner);
    let painter = ui.painter();
    if state.timeline.top() > state.ruler_top + RULER_HEIGHT + 1.0 {
        let lane = Rect::from_min_max(
            Pos2::new(column.left(), corner.bottom()),
            Pos2::new(column.right(), column.top()),
        );
        painter.rect_filled(lane, 0.0, ui.visuals().faint_bg_color);
        painter.text(
            lane.left_top() + Vec2::new(10.0, 6.0),
            Align2::LEFT_TOP,
            format!("Tempo {:.1}", controller.tempo_at_position()),
            FontId::proportional(12.0),
            ui.visuals().text_color(),
        );
    }
    for row in state.channel_rows.clone() {
        channel_header(ui, controller, state, row, column, actions);
    }
    let mut levels = egui::Mesh::default();
    let mut target = None;
    for (index, track) in project.tracks().iter().enumerate() {
        if project.is_hidden(track.id) {
            continue;
        }
        let top = state.rows.get(index).map_or(0.0, |(_, row)| row.top());
        let height = state.clip_row(index);
        let owner = AutomationOwner::Track(track.id);
        // The members of a group are indented by its rail. The buttons of all tracks
        // stand in line: the column is wider by the rails.
        let left = column.left() + frames.indent(index);
        let controls = column.right() - HEADER_WIDTH;
        lane_headers::show(
            ui,
            controller,
            owner,
            &track.automation,
            (top + height, lane_height(height)),
            column.with_min_x(left),
            actions,
        );
        let row = Rect::from_min_max(
            Pos2::new(left, top),
            Pos2::new(column.right(), top + height),
        );
        if !row.intersects(column) {
            continue;
        }
        let selected = state.selected_track == Some(track.id);
        let fill = if selected {
            ui.visuals().selection.bg_fill.gamma_multiply(0.5)
        } else if track.routing.group {
            Palette::of_ui(ui).group_title(menus::color_index(track, index))
        } else {
            ui.visuals().panel_fill
        };
        let visible = row.intersect(column);
        // The header takes a click before the buttons: the buttons are on top of it.
        let header = ui
            .interact(
                visible,
                Id::unique(("arrangement header", track.id)),
                Sense::click(),
            )
            .hint_with(|| menus::instrument_hover(controller, track));
        if header.clicked() {
            state.selected_track = Some(track.id);
            actions.push(SelectAction::Track(track.id).into());
        }
        header.context_menu(|ui| {
            menus::track_menu(ui, controller, track, View::Arrangement, actions);
        });
        ui.painter().rect_filled(visible, 0.0, fill);
        target =
            groups::accept_drop(ui, &header, controller, (index, Order::Down), actions).or(target);
        height_edge(ui, state, track.id, row, column, actions);
        ui.painter().rect_filled(
            Rect::from_min_size(row.min, Vec2::new(4.0, height)).intersect(column),
            0.0,
            menus::track_color(track, index),
        );
        if controller.agent_changed_track(track.id) {
            agents::paint_mark(ui.painter(), row.intersect(column));
        }
        let name_color = ui.visuals().strong_text_color();
        if track.is_midi() && row.top() + 18.0 > column.top() {
            let color = if controller.midi_activity(track.id) {
                Color32::from_rgb(70, 190, 90)
            } else {
                ui.visuals().widgets.noninteractive.bg_fill
            };
            ui.painter()
                .circle_filled(Pos2::new(row.right() - 10.0, row.top() + 12.0), 3.5, color);
        }
        if row.top() + 18.0 > column.top() {
            let handle = Rect::from_min_size(
                Pos2::new(row.right() - 40.0, row.top() + 2.0),
                Vec2::new(14.0, 18.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(handle), |ui| {
                mixer::drag_handle(ui, controller, track, View::Arrangement, actions);
            });
        }
        if height >= BUTTONS_HEIGHT {
            // One point stays free at the top and the bottom, between two tracks.
            let bar = Rect::from_x_y_ranges(
                row.right() - METER_WIDTH..=row.right(),
                row.top() + 1.0..=row.bottom() - 1.0,
            );
            let sides = meters.get(&ChannelTarget::Track(track.id));
            level_bar(ui, &mut levels, bar, &sides.copied().unwrap_or_default());
        }
        if row.top() + 18.0 > column.top() {
            let mut left = row.left() + 10.0;
            if track.routing.group {
                let arrow = Rect::from_min_size(
                    Pos2::new(row.left() + 6.0, row.top() + 4.0),
                    Vec2::new(groups::FOLD_WIDTH, 18.0),
                );
                let id = Id::unique(("arrangement fold", track.id));
                groups::fold_arrow(ui, arrow, id, track, name_color, actions);
                left = arrow.right() + 2.0;
            }
            let place = Rect::from_min_max(
                Pos2::new(left, row.top() + 6.0),
                Pos2::new(row.right() - 42.0, row.top() + 22.0),
            );
            let font = FontId::proportional(13.0);
            let look = (font.clone(), name_color);
            let text = format!("{} {}", track.id, track.name);
            let name = mixer::cut_text(ui, place, &text, look, Align2::LEFT_TOP);
            // The instrument after the name, if it fits before the drag
            // handle. "Rendering…" and "Frozen" take its place.
            let busy = controller.is_track_rendering(track.id) || controller.is_frozen(track.id);
            let galley = ui.painter().layout_no_wrap(
                menus::instrument_label(track).to_owned(),
                label_font(ui.style()),
                // The header of a group has a tint.
                if track.routing.group {
                    name_color
                } else {
                    ui.visuals().text_color()
                },
            );
            let left = name.right() + 6.0;
            if !busy && left + galley.size().x <= row.right() - 44.0 {
                let top = name.bottom() - galley.size().y;
                let place = Rect::from_min_size(Pos2::new(left, top), galley.size());
                ui.painter().galley(place.min, galley, Color32::PLACEHOLDER);
                let spot = ("arrangement instrument", place.expand(2.0));
                menus::instrument_spot(ui, controller, track, spot, actions);
            }
            if controller.is_track_rendering(track.id) {
                // The render of this track runs or waits: the header says so.
                ui.painter().text(
                    row.right_top() + Vec2::new(-44.0, 6.0),
                    Align2::RIGHT_TOP,
                    "Rendering…",
                    FontId::proportional(11.0),
                    ui.visuals().warn_fg_color,
                );
            } else if controller.is_frozen(track.id) {
                ui.painter().text(
                    row.right_top() + Vec2::new(-44.0, 6.0),
                    Align2::RIGHT_TOP,
                    "Frozen",
                    FontId::proportional(11.0),
                    ui.visuals().weak_text_color(),
                );
            }
            // On top of the instrument and the texts at the right.
            let line = place.expand2(Vec2::new(2.0, 1.0)).intersect(column);
            let line = ("arrangement name", line);
            track_name::show(ui, &header, line, track, font, actions);
        }
        // A low track shows only its name.
        let buttons_y = row.top() + BUTTONS_TOP;
        let buttons = height >= BUTTONS_HEIGHT
            && buttons_y >= column.top()
            && buttons_y + 20.0 <= column.bottom();
        // The badge of the instrument after the buttons, in a small font:
        // the header is narrow. It is there also when the name has no room.
        let badge = Pos2::new(controls + 131.0, buttons_y + 10.0);
        if buttons {
            let size = synth_skin::badge_size(ui, track);
            let place = Rect::from_center_size(badge + Vec2::new(size.x / 2.0, 0.0), size);
            let spot = ("arrangement badge", place.expand(2.0));
            menus::instrument_spot(ui, controller, track, spot, actions);
        }
        // After the instrument in the header: the inner target of a drop comes first.
        devices::accept_device_drop(
            ui,
            &header,
            controller,
            ChannelTarget::Track(track.id),
            actions,
        );
        if !buttons {
            continue;
        }
        let button =
            |x: f32| Rect::from_min_size(Pos2::new(controls + x, buttons_y), Vec2::new(28.0, 20.0));
        let kit = Rect::from_min_max(button(6.0).min, button(70.0).max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(kit), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let size = Vec2::new(28.0, 20.0);
                track_controls::buttons(ui, controller, track, true, size, actions);
            });
        });
        ui.put(button(101.0), |ui: &mut Ui| {
            automation_button(ui, ChannelTarget::Track(track.id), actions)
        });
        synth_skin::paint_badge(ui, badge, track, 8.0);
        let load = Rect::from_min_max(
            Pos2::new(controls + 10.0, buttons_y + 20.0),
            Pos2::new(controls + 74.0, row.bottom()),
        );
        if height >= LOAD_CELL_HEIGHT && load.bottom() <= column.bottom() {
            engine_load::track_cell(ui, controller, track.id, load, actions);
        }
    }
    let bottom = state.channel_rows.last().map(|(_, row)| row.bottom());
    let bottom = bottom.or_else(|| state.rows.last().map(|(_, row)| row.bottom()));
    add_track_button(ui, column, bottom.unwrap_or(column.top()), actions);
    ui.painter().with_clip_rect(column).add(levels);
    frames.show_headers(ui, controller, state, (column, target), actions);
}

/// Show the button "+ Track" under the last header, `top` points from the top
/// of the window. It scrolls with the headers.
fn add_track_button(ui: &mut Ui, column: Rect, top: f32, actions: &mut Vec<Action>) {
    let place = Rect::from_min_size(
        Pos2::new(column.left() + 8.0, top + 4.0),
        Vec2::new(column.width() - 16.0, ADD_TRACK_HEIGHT - 8.0),
    );
    if !column.contains_rect(place) {
        return;
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
        ui.menu_button("+ Track", |ui| menus::add_menu(ui, actions))
            .response
            .hint("Add a track with an instrument, an audio track or a return track at the end");
    });
}

/// Make the bottom edge of a track header (`row`, the header of the clip
/// row) a drag zone for the height of the track. The new height applies at
/// the release.
fn height_edge(
    ui: &Ui,
    state: &mut ArrangementUi,
    track: TrackId,
    row: Rect,
    column: Rect,
    actions: &mut Vec<Action>,
) {
    let zone = Rect::from_x_y_ranges(row.x_range(), row.bottom() - EDGE_HEIGHT..=row.bottom())
        .intersect(column);
    if !zone.is_positive() {
        return;
    }
    let edge = ui
        .interact(zone, Id::unique(("track height", track)), Sense::drag())
        .hint("Drag to change the height of the track. Alt+wheel changes all tracks.");
    if edge.hovered() || edge.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if edge.drag_started() {
        state.height_drag = Some((track, row.height()));
    }
    if edge.dragged()
        && let Some((id, height)) = &mut state.height_drag
        && *id == track
    {
        *height += edge.drag_delta().y;
    }
    if edge.drag_stopped()
        && let Some((id, height)) = state.height_drag.take()
    {
        let height = height.clamp(
            sounder_model::MIN_TRACK_HEIGHT,
            sounder_model::MAX_TRACK_HEIGHT,
        );
        actions.push(TrackAction::Heights(vec![(id, Some(height))]).into());
    }
}
