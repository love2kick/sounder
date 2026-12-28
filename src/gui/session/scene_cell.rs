//! The cell of a scene and the cell of a free row.

use eframe::egui::{self, Rect, Response, Sense, Ui, vec2};
use sounder_engine::{LaneStatus, Queued};
use sounder_model::{SceneModel, SlotState};

use super::cell_paint::{
    CORNER, MARGIN, Plate, cell_parts, cell_rect, drop_frame, info_area, mark_color, paint_cell,
    paint_mark, paint_plate, paint_text, paint_wait, plain_job, slot_fill, small_job, text_area,
};
use super::cell_text::bars_text;
use super::line_items::{line_length_items, new_line_items};
use super::scene_menu::scene_menu;
use super::{SceneDrag, SessionUi};
use crate::controller::Controller;
use crate::gui::actions::{Action, AskNameAction, SceneAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;
use crate::gui::{dnd, menus};

/// The width of the length of a line. The state of the order starts after it.
const LINE_LENGTH_WIDTH: f32 = 60.0;

/// Show the button of a scene with its color, state and menu.
pub(super) fn scene_cell(
    ui: &mut Ui,
    controller: &Controller,
    scene: usize,
    model: &SceneModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let status = controller.scene_status();
    let selected = controller.selected_scene() == scene;
    let palette = Palette::of_ui(ui);
    let (mark, fill) = if status.queued == Some(scene) {
        ("◌", slot_fill(&palette, SlotState::Queued))
    } else if status.playing == Some(scene) {
        ("▶", slot_fill(&palette, SlotState::Playing))
    } else {
        ("▷", None)
    };
    // The tempo and the meter of the launch come before the name: a person
    // sees them without a hover, also when the name is cut.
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
    let rect = cell_rect(ui);
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session scene", scene));
    let launch = ui
        .interact(launch_rect, id.with("launch"), Sense::click())
        .hint("Launch the line: only its clips play, in a loop. A track with an empty cell is silent.");
    let name = ui
        .interact(body, id.with("name"), Sense::click_and_drag())
        .hint_with(|| scene_hover(controller, model));
    launch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, mark));
    name.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &label));
    let hovered = launch.hovered() || name.hovered();
    let visuals = ui.visuals();
    let plate = match fill {
        Some(fill) => Plate::full(&palette, fill, hovered),
        None if selected => Plate {
            fill: visuals.selection.bg_fill,
            stroke: visuals.selection.stroke,
        },
        None => Plate::empty(ui, hovered),
    };
    let color = model.color.map(menus::palette_color);
    let mark_color = if fill.is_some() {
        palette.cell_text
    } else {
        palette.strong
    };
    paint_plate(ui.painter(), rect, plate);
    if status.queued == Some(scene) {
        // The tracks of a line start together: each that waits has the ticks.
        let waits = |lane: &LaneStatus| lane.queued == Some(Queued::Launch(scene));
        let tracks = controller.project().tracks().iter();
        let lane = tracks
            .filter_map(|track| controller.lane_status(track.id))
            .find(waits);
        paint_wait(ui, controller, rect, lane);
    }
    paint_mark(ui, rect, mark, mark_color);
    if let Some(color) = color {
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        ui.painter().rect_filled(bar, CORNER, color);
    }
    let text = ui.visuals().strong_text_color();
    paint_text(ui, text_area(body), plain_job(ui, &label, text));
    let length = line_length(ui, controller, body, scene, model, actions);
    if let Some(state) = order_text(controller, scene, model) {
        let area = info_area(body);
        let area = area.with_min_x(area.left() + LINE_LENGTH_WIDTH);
        paint_text(ui, area, small_job(ui, &state, mark_color));
    }
    if launch.clicked() {
        actions.push(SceneAction::Launch(scene).into());
    }
    if name.double_clicked() {
        actions.push(AskNameAction::Scene(scene).into());
    } else if name.clicked() {
        actions.push(SceneAction::Select(scene).into());
        state.select_none();
    }
    name.dnd_set_drag_payload(SceneDrag(scene));
    let whole = launch.union(name).union(length);
    if let Some(from) = dnd::take::<SceneDrag>(&whole) {
        actions.push(SceneAction::Move(from.0, scene).into());
    }
    if whole.dnd_hover_payload::<SceneDrag>().is_some() {
        drop_frame(ui, rect);
    }
    whole.context_menu(|ui| scene_menu(ui, controller, scene, model, state, actions));
}

/// Give the state of a line in the order: "2/4" for the second of four passes of
/// the line that plays, "next" for the line after it, or `None`.
fn order_text(controller: &Controller, scene: usize, model: &SceneModel) -> Option<String> {
    let order = controller.line_order()?;
    let playing = controller.scene_status().playing == Some(scene);
    if playing {
        Some(format!("{}/{}", order.pass + 1, model.repeat_count()))
    } else {
        (order.next == Some(scene)).then(|| "next".to_owned())
    }
}

/// Show the length and the repeats of a line under its name: weak for the length of the longest
/// clip, strong for a length that the user set. A click opens the lengths.
fn line_length(
    ui: &Ui,
    controller: &Controller,
    body: Rect,
    scene: usize,
    model: &SceneModel,
    actions: &mut Vec<Action>,
) -> Response {
    let area = info_area(body);
    let area = area.with_max_x(area.left() + LINE_LENGTH_WIDTH - 4.0);
    let set = model.fixed_bars().is_some();
    let mut text = bars_text(f64::from(controller.line_bars(scene)), 4);
    let repeats = model.repeat_count();
    if repeats > 1 {
        text.push_str(&format!(" ×{repeats}"));
    }
    let length = ui
        .interact(
            area.expand2(vec2(MARGIN - 1.0, 1.0)),
            egui::Id::unique(("session scene length", scene)),
            Sense::click(),
        )
        .hint_with(|| {
            let from = if set {
                "You set it."
            } else {
                "It is the length of the longest clip."
            };
            format!(
                "Length of the line: {text}. {from} New clips and recordings get this length. \
                 A longer clip keeps its own length. In order and in the song the line plays \
                 {repeats} times. Click to change it."
            )
        });
    length.widget_info(|| {
        let label = format!("Line length {text}");
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    let color = if set || length.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    if length.hovered() {
        let stroke = ui.visuals().widgets.hovered.bg_stroke;
        ui.painter()
            .rect_stroke(length.rect, CORNER, stroke, egui::StrokeKind::Inside);
    }
    paint_text(ui, area, small_job(ui, &text, color));
    egui::Popup::menu(&length).show(|ui| line_length_items(ui, controller, scene, model, actions));
    length
}

/// Show the scene button of a free row: a click on it makes the row a scene
/// (with the free rows above it), and the launch area launches it. The first
/// free row (`first`) shows the names for a new line.
pub(super) fn free_scene_cell(
    ui: &mut Ui,
    scene: usize,
    first: bool,
    state: &mut SessionUi,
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
    paint_cell(
        ui,
        rect,
        Plate::empty(ui, hovered),
        "▷",
        mark_color(ui, launch.hovered()),
    );
    let color = ui.visuals().weak_text_color();
    paint_text(ui, text_area(body), plain_job(ui, &label, color));
    if first {
        let names = ui
            .interact(info_area(body), id.with("names"), Sense::click())
            .hint("Make a line with a name: Intro, Verse, Chorus …");
        names.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "+ line…"));
        let color = mark_color(ui, names.hovered());
        paint_text(ui, info_area(body), small_job(ui, "+ line…", color));
        egui::Popup::menu(&names).show(|ui| new_line_items(ui, scene, actions));
    }
    if launch.clicked() {
        actions.push(SceneAction::AddUntil(scene + 1).into());
        actions.push(SceneAction::Launch(scene).into());
    } else if name.clicked() {
        actions.push(SceneAction::AddUntil(scene + 1).into());
        actions.push(SceneAction::Select(scene).into());
        state.select_none();
    }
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
fn scene_hover(controller: &Controller, model: &SceneModel) -> String {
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
        let signature = controller.settings().time_signature;
        text.push_str(&format!(
            "\nFollow action: {}.",
            crate::views::follow_text(follow, signature)
        ));
    }
    text
}
