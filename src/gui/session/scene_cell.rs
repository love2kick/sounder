//! The cell of a scene and the cell of a free row.

use eframe::egui::{self, Color32, Rect, Response, Sense, Ui, vec2};
use sounder_engine::{LaneStatus, Queued};
use sounder_model::{SceneModel, SlotState};

use super::cell_paint::{
    CORNER, Plate, cell_parts, cell_rect, drop_frame, info_area, mark_color, paint_cell,
    paint_mark, paint_plate, paint_text, paint_wait, plain_job, slot_fill, small_job, text_area,
};
use super::line_items::new_line_items;
use super::line_length::{LINE_LENGTH_WIDTH, line_length};
use super::scene_menu::scene_menu;
use super::selection::SlotSelection;
use super::{SceneDrag, SessionUi};
use crate::controller::Controller;
use crate::gui::actions::{Action, AskNameAction, SceneAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;
use crate::gui::{dnd, menus};

/// A line of the grid with its scene.
#[derive(Clone, Copy)]
pub(super) struct Line<'a> {
    pub(super) controller: &'a Controller,
    /// The scene index.
    pub(super) scene: usize,
    pub(super) model: &'a SceneModel,
}

/// The state of a line for the look of its cell.
struct LineState {
    mark: &'static str,
    /// The color of the state, or `None` for a line that does not play.
    fill: Option<Color32>,
    queued: bool,
}

impl LineState {
    fn of(line: Line<'_>, palette: &Palette) -> Self {
        let status = line.controller.scene_status();
        let queued = status.queued == Some(line.scene);
        let (mark, fill) = if queued {
            ("◌", slot_fill(palette, SlotState::Queued))
        } else if status.playing == Some(line.scene) {
            ("▶", slot_fill(palette, SlotState::Playing))
        } else {
            ("▷", None)
        };
        Self { mark, fill, queued }
    }
}

/// Show the button of a scene with its color, state and menu.
pub(super) fn scene_cell(
    ui: &mut Ui,
    line: Line<'_>,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let scene = line.scene;
    let palette = Palette::of_ui(ui);
    let now = LineState::of(line, &palette);
    let label = line_label(line);
    let rect = cell_rect(ui);
    let (_, body) = cell_parts(rect);
    let (launch, name) = launch_and_name(ui, line, rect, (now.mark, &label));
    let hovered = launch.hovered() || name.hovered();
    let ink = if now.fill.is_some() {
        palette.cell_text
    } else {
        palette.strong
    };
    paint_line(ui, line, rect, &now, (hovered, ink));
    let text = ui.visuals().strong_text_color();
    paint_text(ui, text_area(body), plain_job(ui, &label, text));
    let length = line_length(ui, line, body, actions);
    if let Some(state) = order_text(line) {
        let area = info_area(body);
        let area = area.with_min_x(area.left() + LINE_LENGTH_WIDTH);
        paint_text(ui, area, small_job(ui, &state, ink));
    }
    if launch.clicked() {
        actions.push(SceneAction::Launch(scene).into());
    }
    if name.double_clicked() {
        actions.push(AskNameAction::Scene(scene).into());
    } else if name.clicked() {
        actions.push(SceneAction::Select(scene).into());
        state.selection.clear();
    }
    name.dnd_set_drag_payload(SceneDrag(scene));
    let whole = launch.union(name).union(length);
    if let Some(from) = dnd::take::<SceneDrag>(&whole) {
        actions.push(SceneAction::Move(from.0, scene).into());
    }
    if whole.dnd_hover_payload::<SceneDrag>().is_some() {
        drop_frame(ui, rect);
    }
    whole.context_menu(|ui| scene_menu(ui, line, &mut state.windows.scene, actions));
}

/// Give the text of a line. The tempo and the meter of the launch come before the name: a person
/// sees them without a hover, also when the name is cut.
fn line_label(line: Line<'_>) -> String {
    let Line { scene, model, .. } = line;
    let mut label = format!("{}", scene + 1);
    if let Some(tempo) = model.tempo {
        label.push_str(&format!(" {}", trim_tempo(tempo)));
    }
    if let Some(signature) = model.time_signature() {
        label.push_str(&format!(
            " {}/{}",
            signature.numerator(),
            signature.denominator()
        ));
    }
    if model.tempo.is_some() || model.signature.is_some() {
        label.push_str(" ·");
    }
    label.push_str(&format!(" {}", model.name));
    if model.follow.is_some() {
        label.push_str(" ⚙");
    }
    label
}

/// Make the launch area and the body of the cell `rect` with their hints.
fn launch_and_name(
    ui: &Ui,
    line: Line<'_>,
    rect: Rect,
    (mark, label): (&str, &str),
) -> (Response, Response) {
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session scene", line.scene));
    let launch = ui
        .interact(launch_rect, id.with("launch"), Sense::click())
        .hint("Launch the line: only its clips play, in a loop. A track with an empty cell is silent.");
    let name = ui
        .interact(body, id.with("name"), Sense::click_and_drag())
        .hint_with(|| scene_hover(line));
    launch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, mark));
    let selected = is_selected(line);
    name.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    (launch, name)
}

fn is_selected(line: Line<'_>) -> bool {
    line.controller.selected_scene() == line.scene
}

/// Paint the plate, the wait, the mark in the color `ink` and the color bar of a line.
fn paint_line(
    ui: &Ui,
    line: Line<'_>,
    rect: Rect,
    now: &LineState,
    (hovered, ink): (bool, Color32),
) {
    let visuals = ui.visuals();
    let plate = match now.fill {
        Some(fill) => Plate::full(&Palette::of_ui(ui), fill, hovered),
        None if is_selected(line) => Plate {
            fill: visuals.selection.bg_fill,
            stroke: visuals.selection.stroke,
        },
        None => Plate::empty(ui, hovered),
    };
    paint_plate(ui.painter(), rect, plate);
    if now.queued {
        // The tracks of a line start together: each that waits has the ticks.
        let waits = |lane: &LaneStatus| lane.queued == Some(Queued::Launch(line.scene));
        let tracks = line.controller.project().tracks().iter();
        let lane = tracks
            .filter_map(|track| line.controller.lane_status(track.id))
            .find(waits);
        paint_wait(ui, line.controller, rect, lane);
    }
    paint_mark(ui, rect, now.mark, ink);
    if let Some(color) = line.model.color.map(menus::palette_color) {
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        ui.painter().rect_filled(bar, CORNER, color);
    }
}

/// Give the state of a line in the order: "2/4" for the second of four passes of
/// the line that plays, "next" for the line after it, or `None`.
fn order_text(line: Line<'_>) -> Option<String> {
    let order = line.controller.line_order()?;
    let playing = line.controller.scene_status().playing == Some(line.scene);
    if playing {
        let repeats = line.model.repeat_count();
        Some(format!("{}/{repeats}", order.pass + 1))
    } else {
        (order.next == Some(line.scene)).then(|| "next".to_owned())
    }
}

/// Show the scene button of a free row: a click on it makes the row a scene
/// (with the free rows above it), and the launch area launches it. The first
/// free row (`first`) shows the names for a new line.
pub(super) fn free_scene_cell(
    ui: &mut Ui,
    (scene, first): (usize, bool),
    selection: &mut SlotSelection,
    actions: &mut Vec<Action>,
) {
    let rect = cell_rect(ui);
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session free scene", scene));
    let launch = ui
        .interact(launch_rect, id.with("launch"), Sense::click())
        .hint("Free row. A click makes it a scene and launches it: all tracks stop.");
    let name = ui
        .interact(body, id.with("name"), Sense::click())
        .hint("Free row. A click makes it a scene. A clip in a slot of the row does the same.");
    let label = format!("{}", scene + 1);
    launch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "▷"));
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let hovered = launch.hovered() || name.hovered();
    let mark = mark_color(ui, launch.hovered());
    paint_cell(ui, rect, Plate::empty(ui, hovered), "▷", mark);
    let color = ui.visuals().weak_text_color();
    paint_text(ui, text_area(body), plain_job(ui, &label, color));
    if first {
        new_line_button(ui, info_area(body), id, scene, actions);
    }
    if launch.clicked() {
        actions.push(SceneAction::AddUntil(scene + 1).into());
        actions.push(SceneAction::Launch(scene).into());
    } else if name.clicked() {
        actions.push(SceneAction::AddUntil(scene + 1).into());
        actions.push(SceneAction::Select(scene).into());
        selection.clear();
    }
}

/// Show the button "+ line…" in the first free row `scene`: it opens the names for a new line.
/// `id` is the ID of the cell.
fn new_line_button(ui: &Ui, area: Rect, id: egui::Id, scene: usize, actions: &mut Vec<Action>) {
    let names = ui
        .interact(area, id.with("names"), Sense::click())
        .hint("Make a line with a name: Intro, Verse, Chorus …");
    names.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "+ line…"));
    let color = mark_color(ui, names.hovered());
    paint_text(ui, area, small_job(ui, "+ line…", color));
    egui::Popup::menu(&names).show(|ui| new_line_items(ui, scene, actions));
}

/// Give a tempo for a scene button: no decimals for a whole number.
fn trim_tempo(tempo: f64) -> String {
    if tempo.fract() == 0.0 {
        format!("{tempo:.0}")
    } else {
        format!("{tempo:.1}")
    }
}

/// Give the hover text of a scene button: the settings of the scene.
fn scene_hover(line: Line<'_>) -> String {
    let model = line.model;
    let mut text = format!(
        "{}. A click selects the scene, a double-click renames it, a drag moves it. Right-click for the scene menu.",
        model.name
    );
    if let Some(tempo) = model.tempo {
        text.push_str(&format!("\nTempo: {tempo} BPM."));
    }
    if let Some(signature) = model.time_signature() {
        text.push_str(&format!(
            "\nTime signature: {}/{}.",
            signature.numerator(),
            signature.denominator()
        ));
    }
    if let Some(follow) = &model.follow {
        let signature = line.controller.settings().time_signature;
        text.push_str(&format!(
            "\nFollow action: {}.",
            crate::views::follow_text(follow, signature)
        ));
    }
    text
}
