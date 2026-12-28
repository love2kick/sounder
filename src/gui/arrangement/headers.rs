//! The headers of the tracks, the return tracks and the master.

use eframe::egui::{self, Align2, FontId, Id, Pos2, Rect, Sense, Ui, Vec2};
use sounder_engine::ChannelTarget;
use sounder_model::AutomationOwner;

use super::group_frames::Frames;
use super::rows::{CHANNEL_ROW, LANE_HEIGHT, shown_tracks};
use super::track_header::{HeaderPass, follow_height};
use super::{ArrangementUi, RULER_HEIGHT, lane_headers, section_bar};
use crate::controller::Controller;
use crate::gui::actions::{Action, SelectAction, ShowAction};
use crate::gui::info::Hint;
use crate::gui::mixer::MeterDisplay;
use crate::gui::{View, label_font, menus};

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
        Vec2::new(state.rows.header_width, CHANNEL_ROW),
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
    ui.painter().text(
        row.left_center() + Vec2::new(10.0, 0.0),
        Align2::LEFT_CENTER,
        channel_name(controller, owner),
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

/// Give the name of a return track or the master for its header.
fn channel_name(controller: &Controller, owner: AutomationOwner) -> String {
    match owner {
        AutomationOwner::Return(id) => controller
            .project()
            .return_track(id)
            .map_or_else(|| id.to_string(), |r| format!("{} (return)", r.name)),
        _ => "Master".to_owned(),
    }
}

/// Show the button "A" that opens the window "Add automation" for `channel`.
pub(super) fn automation_button(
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

/// Show the column of the headers: the bar at its top, the return tracks and the master,
/// the tracks and the frames of the groups.
pub(super) fn track_headers(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    (frames, meters): (&Frames, &MeterDisplay),
    actions: &mut Vec<Action>,
) {
    let timeline = state.view.timeline;
    let left = timeline.left() - state.rows.header_width;
    let column = Rect::from_x_y_ranges(left..=timeline.left(), timeline.y_range());
    column_top(ui, controller, state, frames, column);
    for row in state.rows.channels.clone() {
        channel_header(ui, controller, state, row, column, actions);
    }
    let mut pass = HeaderPass::new(frames, meters, column);
    for row in shown_tracks(controller.project()) {
        pass.show_track(ui, controller, state, row, actions);
    }
    follow_height(ui, controller, state, actions);
    let bottom = state.rows.channels.last().map(|(_, row)| row.bottom());
    let bottom = bottom.or_else(|| state.rows.tracks.last().map(|(_, row)| row.bottom()));
    add_track_button(ui, column, bottom.unwrap_or(column.top()), actions);
    let target = pass.finish(ui);
    frames.show_headers(ui, controller, state, (column, target), actions);
}

/// Show the place over the headers: the title of the section bar, the play position, the
/// name of a group that scrolled out of the view and the tempo.
fn column_top(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    frames: &Frames,
    column: Rect,
) {
    let ruler_top = state.view.ruler_top;
    let corner = Rect::from_x_y_ranges(column.x_range(), ruler_top..=ruler_top + RULER_HEIGHT);
    let painter = ui.painter();
    let bar = Rect::from_min_size(
        corner.left_top() - Vec2::new(0.0, section_bar::HEIGHT),
        Vec2::new(state.rows.header_width, section_bar::HEIGHT),
    );
    painter.rect_filled(bar.union(corner), 0.0, ui.visuals().faint_bg_color);
    painter.text(
        bar.left_center() + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        "Sections",
        label_font(ui.style()),
        ui.visuals().text_color(),
    );
    let tempo = controller.tempo_timeline_48k();
    painter.text(
        corner.left_center() + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        tempo.position(controller.settings().position).to_string(),
        FontId::monospace(13.0),
        ui.visuals().strong_text_color(),
    );
    frames.show_chip(ui, controller.project(), state, corner);
    // The tempo lane has room between the ruler and the timeline.
    if state.view.timeline.top() > ruler_top + RULER_HEIGHT + 1.0 {
        let painter = ui.painter();
        let lane = Rect::from_x_y_ranges(column.x_range(), corner.bottom()..=column.top());
        painter.rect_filled(lane, 0.0, ui.visuals().faint_bg_color);
        painter.text(
            lane.left_top() + Vec2::new(10.0, 6.0),
            Align2::LEFT_TOP,
            format!("Tempo {:.1}", controller.tempo_at_position()),
            FontId::proportional(12.0),
            ui.visuals().text_color(),
        );
    }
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
