//! The header of one track: its name, its buttons, its level and its height.

use eframe::egui::{
    Align2, Color32, CursorIcon, FontId, Id, Mesh, Pos2, Rect, Response, Sense, Ui, UiBuilder, Vec2,
};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{AutomationOwner, MAX_TRACK_HEIGHT, MIN_TRACK_HEIGHT, TrackModel};
use sounder_ui::widgets::level_bar;

use super::group_frames::Frames;
use super::headers::automation_button;
use super::rows::{TrackRow, lane_height};
use super::{ArrangementUi, HEADER_WIDTH, lane_headers};
use crate::controller::Controller;
use crate::gui::actions::{Action, SelectAction, TrackAction};
use crate::gui::groups::{self, Order, Target};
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

/// The size of a button of the header.
const BUTTON: Vec2 = Vec2::new(28.0, 20.0);

/// The header of a track with its place.
struct Header<'a> {
    track: &'a TrackModel,
    index: usize,
    /// The color of the track.
    color: Color32,
    /// The rectangle beside the clip row.
    rect: Rect,
    /// The clip row height of the track.
    height: f32,
    /// The column of all headers: the part of the header out of it does not show.
    column: Rect,
}

impl Header<'_> {
    /// The part of the header in the column.
    fn visible(&self) -> Rect {
        self.rect.intersect(self.column)
    }

    /// Tell if the line with the name is in the column.
    fn shows_name(&self) -> bool {
        self.rect.top() + 18.0 > self.column.top()
    }

    /// The top of the buttons, or `None` if they do not show: a low track shows only its name.
    fn buttons_top(&self) -> Option<f32> {
        let top = self.rect.top() + BUTTONS_TOP;
        let shows = self.height >= BUTTONS_HEIGHT
            && top >= self.column.top()
            && top + 20.0 <= self.column.bottom();
        shows.then_some(top)
    }

    /// The left edge of the buttons. The buttons of all tracks stand in line: the
    /// column is wider by the rails of the groups.
    fn buttons_left(&self) -> f32 {
        self.column.right() - HEADER_WIDTH
    }
}

/// The pass over the headers of all tracks in a frame.
pub(super) struct HeaderPass<'a> {
    frames: &'a Frames,
    meters: &'a MeterDisplay,
    column: Rect,
    /// The levels of all tracks as one shape.
    levels: Mesh,
    /// The place of a dragged track.
    target: Option<Target>,
}

impl<'a> HeaderPass<'a> {
    /// Start the pass for the headers in `column`.
    pub(super) fn new(frames: &'a Frames, meters: &'a MeterDisplay, column: Rect) -> Self {
        Self {
            frames,
            meters,
            column,
            levels: Mesh::default(),
            target: None,
        }
    }

    /// Paint the levels and give the place of a dragged track.
    pub(super) fn finish(self, ui: &Ui) -> Option<Target> {
        ui.painter().with_clip_rect(self.column).add(self.levels);
        self.target
    }

    /// Show the header of one track and the headers of its automation lanes.
    pub(super) fn show_track(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        state: &mut ArrangementUi,
        row: TrackRow<'_>,
        actions: &mut Vec<Action>,
    ) {
        let TrackRow { track, index, .. } = row;
        let top = state.rows.top(index);
        let height = state.rows.clip_height(index);
        // The members of a group are indented by its rail.
        let left = self.column.left() + self.frames.indent(index);
        lane_headers::show(
            ui,
            controller,
            AutomationOwner::Track(track.id),
            &track.automation,
            (top + height, lane_height(height)),
            self.column.with_min_x(left),
            actions,
        );
        let header = Header {
            track,
            index,
            color: row.color,
            rect: Rect::from_min_max(
                Pos2::new(left, top),
                Pos2::new(self.column.right(), top + height),
            ),
            height,
            column: self.column,
        };
        if header.rect.intersects(self.column) {
            self.show_header(ui, controller, state, &header, actions);
        }
    }

    /// Show the header beside the clip row. The buttons are on top of it.
    fn show_header(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        state: &mut ArrangementUi,
        header: &Header<'_>,
        actions: &mut Vec<Action>,
    ) {
        let track = header.track;
        let fill = fill_color(ui, state, header);
        let response = click_header(ui, controller, state, header, actions);
        ui.painter().rect_filled(header.visible(), 0.0, fill);
        let place = (header.index, Order::Down);
        self.target =
            groups::accept_drop(ui, &response, controller, place, actions).or(self.target);
        height_edge(ui, state, header);
        paint_marks(ui, controller, header);
        if header.shows_name() {
            let handle = Rect::from_min_size(
                header.rect.right_top() + Vec2::new(-40.0, 2.0),
                Vec2::new(14.0, 18.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(handle), |ui| {
                mixer::drag_handle(ui, controller, track, View::Arrangement, actions);
            });
        }
        if header.height >= BUTTONS_HEIGHT {
            self.add_level(ui, header);
        }
        if header.shows_name() {
            show_name(ui, controller, header, &response, actions);
        }
        let buttons_top = header.buttons_top();
        // The badge of the instrument after the buttons, in a small font:
        // the header is narrow. It is there also when the name has no room.
        let badge = buttons_top.map(|top| Pos2::new(header.buttons_left() + 131.0, top + 10.0));
        if let Some(badge) = badge {
            let size = synth_skin::badge_size(ui, track);
            let place = Rect::from_center_size(badge + Vec2::new(size.x / 2.0, 0.0), size);
            let spot = ("arrangement badge", place.expand(2.0));
            menus::instrument_spot(ui, controller, track, spot, actions);
        }
        // After the instrument in the header: the inner target of a drop comes first.
        let channel = ChannelTarget::Track(track.id);
        devices::accept_device_drop(ui, &response, controller, channel, actions);
        if let (Some(top), Some(badge)) = (buttons_top, badge) {
            show_buttons(ui, controller, header, (top, badge), actions);
        }
    }

    /// Add the level meter at the right edge of a header.
    fn add_level(&mut self, ui: &Ui, header: &Header<'_>) {
        let rect = header.rect;
        // One point stays free at the top and the bottom, between two tracks.
        let bar = Rect::from_x_y_ranges(
            rect.right() - METER_WIDTH..=rect.right(),
            rect.top() + 1.0..=rect.bottom() - 1.0,
        );
        let sides = self.meters.get(&ChannelTarget::Track(header.track.id));
        let sides = sides.copied().unwrap_or_default();
        level_bar(ui, &mut self.levels, bar, &sides);
    }
}

/// Give the background of a header: the selection, the tint of a group or the panel.
fn fill_color(ui: &Ui, state: &ArrangementUi, header: &Header<'_>) -> Color32 {
    let track = header.track;
    if state.selection.track == Some(track.id) {
        ui.visuals().selection.bg_fill.gamma_multiply(0.5)
    } else if track.routing.group {
        Palette::of_ui(ui).group_title(menus::color_index(track, header.index))
    } else {
        ui.visuals().panel_fill
    }
}

/// Handle a click and a right-click on the header. It takes a click before the buttons: the
/// buttons are on top of it.
fn click_header(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    header: &Header<'_>,
    actions: &mut Vec<Action>,
) -> Response {
    let track = header.track;
    let response = ui
        .interact(
            header.visible(),
            Id::unique(("arrangement header", track.id)),
            Sense::click(),
        )
        .hint_with(|| menus::instrument_hover(controller, track));
    if response.clicked() {
        state.selection.track = Some(track.id);
        actions.push(SelectAction::Track(track.id).into());
    }
    response.context_menu(|ui| {
        menus::track_menu(ui, controller, track, View::Arrangement, actions);
    });
    response
}

/// Paint the color of the track, the mark of an agent and the light of the MIDI input.
fn paint_marks(ui: &Ui, controller: &Controller, header: &Header<'_>) {
    let (track, rect) = (header.track, header.rect);
    let strip = Rect::from_min_size(rect.min, Vec2::new(4.0, header.height));
    let strip = strip.intersect(header.column);
    ui.painter().rect_filled(strip, 0.0, header.color);
    if controller.agent_changed_track(track.id) {
        agents::paint_mark(ui.painter(), header.visible());
    }
    if track.is_midi() && header.shows_name() {
        let color = if controller.midi_activity(track.id) {
            Color32::from_rgb(70, 190, 90)
        } else {
            ui.visuals().widgets.noninteractive.bg_fill
        };
        let center = Pos2::new(rect.right() - 10.0, rect.top() + 12.0);
        ui.painter().circle_filled(center, 3.5, color);
    }
}

/// Show the line with the arrow of a group, the name, the instrument and the state.
fn show_name(
    ui: &mut Ui,
    controller: &Controller,
    header: &Header<'_>,
    response: &Response,
    actions: &mut Vec<Action>,
) {
    let (track, rect) = (header.track, header.rect);
    let name_color = ui.visuals().strong_text_color();
    let mut left = rect.left() + 10.0;
    if track.routing.group {
        let arrow = Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.top() + 4.0),
            Vec2::new(groups::FOLD_WIDTH, 18.0),
        );
        let id = Id::unique(("arrangement fold", track.id));
        groups::fold_arrow(ui, arrow, id, track, name_color, actions);
        left = arrow.right() + 2.0;
    }
    let place = Rect::from_min_max(
        Pos2::new(left, rect.top() + 6.0),
        Pos2::new(rect.right() - 42.0, rect.top() + 22.0),
    );
    let font = FontId::proportional(13.0);
    let look = (font.clone(), name_color);
    let text = format!("{} {}", track.id, track.name);
    let name = mixer::cut_text(ui, place, &text, look, Align2::LEFT_TOP);
    // "Rendering…" and "Frozen" take the place of the instrument.
    if controller.is_track_rendering(track.id) {
        // The render of this track runs or waits: the header says so.
        paint_state(ui, rect, "Rendering…", ui.visuals().warn_fg_color);
    } else if controller.is_frozen(track.id) {
        paint_state(ui, rect, "Frozen", ui.visuals().weak_text_color());
    } else {
        show_instrument(ui, controller, header, name, actions);
    }
    // On top of the instrument and the texts at the right.
    let line = place.expand2(Vec2::new(2.0, 1.0)).intersect(header.column);
    let line = ("arrangement name", line);
    track_name::show(ui, response, line, track, font, actions);
}

/// Paint the state of a track at the right of its name.
fn paint_state(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    ui.painter().text(
        rect.right_top() + Vec2::new(-44.0, 6.0),
        Align2::RIGHT_TOP,
        text,
        FontId::proportional(11.0),
        color,
    );
}

/// Show the instrument after the `name`, if it fits before the drag handle.
fn show_instrument(
    ui: &mut Ui,
    controller: &Controller,
    header: &Header<'_>,
    name: Rect,
    actions: &mut Vec<Action>,
) {
    let track = header.track;
    let galley = ui.painter().layout_no_wrap(
        menus::instrument_label(track).to_owned(),
        label_font(ui.style()),
        // The header of a group has a tint.
        if track.routing.group {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().text_color()
        },
    );
    let left = name.right() + 6.0;
    if left + galley.size().x > header.rect.right() - 44.0 {
        return;
    }
    let top = name.bottom() - galley.size().y;
    let place = Rect::from_min_size(Pos2::new(left, top), galley.size());
    ui.painter().galley(place.min, galley, Color32::PLACEHOLDER);
    let spot = ("arrangement instrument", place.expand(2.0));
    menus::instrument_spot(ui, controller, track, spot, actions);
}

/// Show the buttons from `top`, paint the badge of the instrument after them and the CPU
/// load under them.
fn show_buttons(
    ui: &mut Ui,
    controller: &Controller,
    header: &Header<'_>,
    (top, badge): (f32, Pos2),
    actions: &mut Vec<Action>,
) {
    let track = header.track;
    let left = header.buttons_left();
    let button = |x: f32| Rect::from_min_size(Pos2::new(left + x, top), BUTTON);
    let kit = Rect::from_min_max(button(6.0).min, button(70.0).max);
    ui.scope_builder(UiBuilder::new().max_rect(kit), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            track_controls::buttons(ui, controller, track, true, BUTTON, actions);
        });
    });
    ui.put(button(101.0), |ui: &mut Ui| {
        automation_button(ui, ChannelTarget::Track(track.id), actions)
    });
    synth_skin::paint_badge(ui, badge, track, 8.0);
    let load = Rect::from_min_max(
        Pos2::new(left + 10.0, top + 20.0),
        Pos2::new(left + 74.0, header.rect.bottom()),
    );
    if header.height >= LOAD_CELL_HEIGHT && load.bottom() <= header.column.bottom() {
        engine_load::track_cell(ui, controller, track.id, load, actions);
    }
}

/// The widget of the bottom edge of the header of `track`.
fn height_edge_id(track: TrackId) -> Id {
    Id::unique(("track height", track))
}

/// Make the bottom edge of a track header a drag zone for the height of the track.
fn height_edge(ui: &Ui, state: &mut ArrangementUi, header: &Header<'_>) {
    let (track, row, column) = (header.track.id, header.rect, header.column);
    let zone = Rect::from_x_y_ranges(row.x_range(), row.bottom() - EDGE_HEIGHT..=row.bottom())
        .intersect(column);
    if !zone.is_positive() {
        return;
    }
    let edge = ui
        .interact(zone, height_edge_id(track), Sense::drag())
        .hint("Drag to change the height of the track. Alt+wheel changes all tracks.");
    if edge.hovered() || edge.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if edge.drag_started() {
        state.drags.height = Some((track, row.height()));
    }
}

/// Let the height of a track follow the drag of its edge. The new height applies at the
/// release. The edge can be out of the view then: a high track goes past the bottom.
pub(super) fn follow_height(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let Some((track, height)) = &mut state.drags.height else {
        return;
    };
    let (track, edge) = (*track, height_edge_id(*track));
    if ui.ctx().is_being_dragged(edge) {
        *height += ui.input(|i| i.pointer.delta().y);
    } else if ui.ctx().drag_stopped_id() == Some(edge) {
        let height = height.clamp(MIN_TRACK_HEIGHT, MAX_TRACK_HEIGHT);
        state.drags.height = None;
        if controller.project().track(track).is_some() {
            actions.push(TrackAction::Heights(vec![(track, Some(height))]).into());
        }
    }
}
