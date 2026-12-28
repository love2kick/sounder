//! The panel of a Sounder Patch: the face of the instrument or the effect.
//!
//! The panel is a grid of cells (see [`sounder_patch::panel`]). A knob, a
//! slider or a button changes one of the 16 device parameters, so it has
//! MIDI learn, automation and presets like the knob of any device. A value
//! display shows the number of a module output, a scope its wave (the
//! engine sends them, see [`sounder_patch::probe`]). A patch without items
//! shows a knob for each knob module.
//!
//! "Edit panel" shows the grid: a drag moves an item by cells, the corner
//! handle sizes it, the right-click menu changes its parameter, its source,
//! its text or removes it. The buttons above the grid add items. Each change
//! is one undo step.

use std::time::Duration;

use eframe::egui::{
    self, Align2, FontId, Id, Pos2, Rect, Response, RichText, Sense, Stroke, TextEdit, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use sounder_patch::Patch;
use sounder_patch::library::KNOBS;
use sounder_patch::panel::{COLUMNS, Control, MAX_DISPLAYS, PanelItem, ROWS, Source, auto_panel};
use sounder_patch::probe::{ProbeKey, Probes, probes};

use super::actions::{Action, SynthAction};
use super::params::{Knobs, ParamTarget};
use crate::controller::{Controller, LearnTarget, PatchOwner};
use crate::gui::info::Hint;

/// The size of one cell of the panel grid in points.
pub const CELL: f32 = 22.0;

/// The time between two pictures of the displays.
const DISPLAY_FRAME: Duration = Duration::from_millis(40);

/// The time between two pictures of displays that did not change.
const IDLE_FRAME: Duration = Duration::from_millis(400);

/// The name of the panel for the screen readers and the window tests.
pub const PANEL_LABEL: &str = "Patch panel";

/// Give the probe key of the device of `owner`.
fn probe_key(owner: PatchOwner) -> ProbeKey {
    match owner {
        PatchOwner::Track(track) => ProbeKey::Track(track.0),
        PatchOwner::Device(id) => ProbeKey::Device(id.0),
    }
}

/// Give the items that the panel of `patch` shows: its own, or the auto panel.
pub fn items(patch: &Patch) -> Vec<PanelItem> {
    if patch.panel.is_empty() {
        auto_panel(patch)
    } else {
        patch.panel.clone()
    }
}

/// Give the action that changes the panel of `patch` with `change` in one
/// undo step `label`. A patch with the auto panel starts from its items.
fn change_panel(
    patch: &Patch,
    owner: PatchOwner,
    label: &str,
    change: impl FnOnce(&mut Patch),
) -> Action {
    let mut patch = patch.clone();
    if patch.panel.is_empty() {
        patch.panel = auto_panel(&patch);
    }
    change(&mut patch);
    Action::Synth(SynthAction::SetPatch(
        owner,
        Box::new(patch),
        label.to_owned(),
        None,
    ))
}

/// The state of a drag in the panel editor, in the memory of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    /// Item `index` moves by the drag.
    Move(usize, Vec2),
    /// Item `index` changes its size by the drag.
    Size(usize, Vec2),
}

/// The panel of a patch in one frame.
pub struct Panel<'a> {
    /// The owner of the patch.
    pub owner: PatchOwner,
    /// The patch.
    pub patch: &'a Patch,
    /// Shows the grid and the tools to place the items.
    pub edit: bool,
    /// The values of the device parameters.
    pub values: &'a [f32],
}

/// Show `panel`: its items on the grid. `target` has the actions and the MIDI learn of
/// the knobs.
pub fn show<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    panel: &Panel<'_>,
    target: &ParamTarget<L, A>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let Panel {
        owner,
        patch,
        edit,
        values,
    } = *panel;
    let items = items(patch);
    if edit {
        toolbar(ui, owner, patch, &items, actions);
    }
    let size = vec2(f32::from(COLUMNS) * CELL, f32::from(ROWS) * CELL);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, enabled, PANEL_LABEL));
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 6.0, visuals.faint_bg_color);
    if edit {
        let stroke = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        for column in 1..COLUMNS {
            let x = rect.left() + f32::from(column) * CELL;
            ui.painter()
                .line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
        }
        for row in 1..ROWS {
            let y = rect.top() + f32::from(row) * CELL;
            ui.painter()
                .line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke);
        }
    } else if items.is_empty() {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No controls: \"Edit panel\" places knobs and displays",
            FontId::proportional(12.0),
            visuals.weak_text_color(),
        );
    }
    let all: Vec<f32> = (0..KNOBS)
        .map(|i| values.get(i).copied().unwrap_or(0.5))
        .collect();
    let names: Vec<String> = (0..KNOBS).map(|i| patch.knob_name(i)).collect();
    let knobs = Knobs::new(
        controller,
        Id::unique(("patch panel knobs", owner_salt(owner))),
        &sounder_patch::library::DEVICE_PARAMS,
        &all,
        target,
    )
    .with_names(&names);
    let probes = probes(probe_key(owner));
    let mut display = 0;
    let drag_id = Id::unique(("patch panel drag", owner_salt(owner)));
    let mut drag: Option<Drag> = ui.data(|d| d.get_temp(drag_id));
    let mut shown_display = false;
    for (index, item) in items.iter().enumerate() {
        let mut cell_rect = item_rect(rect, item);
        match drag {
            Some(Drag::Move(i, delta)) if i == index => cell_rect = cell_rect.translate(delta),
            Some(Drag::Size(i, delta)) if i == index => {
                cell_rect.max += delta;
            }
            _ => {}
        }
        let slot = item.control.is_display().then(|| {
            display += 1;
            display - 1
        });
        shown_display |= slot.is_some();
        let name = item_name(patch, item);
        ui.scope_builder(UiBuilder::new().max_rect(cell_rect), |ui| {
            ui.add_enabled_ui(!edit, |ui| match item.control {
                Control::Knob => {
                    ui.vertical_centered(|ui| {
                        knobs.control(ui, usize::from(item.knob), "", actions);
                    });
                }
                Control::Slider => {
                    let response = slider(ui, item, &name, &all, target, actions);
                    knobs.attach(ui, &response, usize::from(item.knob), actions);
                }
                Control::Button => {
                    let response = button(ui, item, &name, &all, target, actions);
                    knobs.attach(ui, &response, usize::from(item.knob), actions);
                }
                Control::Value => value_display(ui, &name, slot, &probes),
                Control::Scope => scope_display(ui, &name, slot, &probes),
                Control::Label => {
                    ui.painter().text(
                        ui.max_rect().left_center() + vec2(4.0, 0.0),
                        Align2::LEFT_CENTER,
                        &name,
                        FontId::proportional(13.0),
                        ui.visuals().strong_text_color(),
                    );
                }
            });
        });
        if edit {
            edit_item(ui, panel, (index, item), cell_rect, &mut drag, actions);
        }
    }
    ui.data_mut(|d| match drag {
        Some(drag) => {
            d.insert_temp(drag_id, drag);
        }
        None => d.remove::<Drag>(drag_id),
    });
    if shown_display && !edit {
        // The displays move only while the engine writes new values: a
        // silent patch needs a picture only now and then.
        let signature: u32 = (0..display)
            .filter_map(|slot| probes.value(slot))
            .fold(0, |sum, value| sum.wrapping_add(value.to_bits()));
        let signature_id = drag_id.with("display signature");
        let changed = ui.data(|d| d.get_temp::<u32>(signature_id)) != Some(signature);
        ui.data_mut(|d| d.insert_temp(signature_id, signature));
        ui.ctx()
            .request_repaint_after(if changed { DISPLAY_FRAME } else { IDLE_FRAME });
    }
}

/// Give a number for `owner` for the IDs.
fn owner_salt(owner: PatchOwner) -> (u8, u32) {
    match owner {
        PatchOwner::Track(track) => (0, track.0),
        PatchOwner::Device(id) => (1, id.0),
    }
}

/// Give the rectangle of `item` in the panel `rect`.
fn item_rect(rect: Rect, item: &PanelItem) -> Rect {
    Rect::from_min_size(
        rect.min + vec2(f32::from(item.cell.0), f32::from(item.cell.1)) * CELL,
        vec2(f32::from(item.size.0), f32::from(item.size.1)) * CELL,
    )
}

/// Give the name that `item` shows: its text, else the knob name or the module output.
fn item_name(patch: &Patch, item: &PanelItem) -> String {
    if !item.text.is_empty() {
        return item.text.clone();
    }
    match (&item.control, &item.source) {
        (control, _) if control.is_parameter() => patch.knob_name(usize::from(item.knob)),
        (_, Some(source)) => source_name(patch, source),
        _ => String::new(),
    }
}

/// Give the name of a module output for people: `Filter 3.Out`.
fn source_name(patch: &Patch, source: &Source) -> String {
    let module = sounder_patch::model::parse_path(&source.module)
        .ok()
        .and_then(|mut path| {
            let id = path.pop()?;
            patch.graph.graph_at(&path)?.module(id).cloned()
        });
    match module {
        Some(module) => {
            let output = module
                .outputs()
                .get(usize::from(source.output))
                .map(|o| o.name.clone())
                .unwrap_or_default();
            format!("{}.{output}", module.title())
        }
        None => format!("{} (no module)", source.module),
    }
}

/// Show a vertical slider of device parameter `item.knob`.
fn slider<L, A>(
    ui: &mut Ui,
    item: &PanelItem,
    name: &str,
    values: &[f32],
    target: &ParamTarget<L, A>,
    actions: &mut Vec<Action>,
) -> Response
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let index = usize::from(item.knob);
    let value = values.get(index).copied().unwrap_or(0.5);
    let area = ui.max_rect().shrink(2.0);
    let track = Rect::from_center_size(
        pos2(
            area.center().x,
            area.top() + 14.0 + (area.height() - 28.0) / 2.0,
        ),
        vec2(8.0, (area.height() - 28.0).max(10.0)),
    );
    let response = ui.interact(
        track.expand2(vec2(8.0, 4.0)),
        ui.scope_id().with(("slider", index)),
        Sense::click_and_drag(),
    );
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::slider(enabled, f64::from(value), name));
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let position = ((track.bottom() - pos.y) / track.height()).clamp(0.0, 1.0);
        actions.push((target.action)(index, position));
    }
    let turned = sounder_ui::wheel::turn(ui, &response, response.id);
    let position = (value + turned).clamp(0.0, 1.0);
    if turned != 0.0 && position != value {
        actions.push((target.action)(index, position));
    }
    if response.double_clicked() {
        actions.push((target.action)(
            index,
            sounder_patch::library::DEVICE_PARAMS[index.min(KNOBS - 1)].default,
        ));
    }
    let visuals = ui.visuals();
    let painter = ui.painter();
    painter.text(
        pos2(area.center().x, area.top()),
        Align2::CENTER_TOP,
        name,
        FontId::proportional(11.0),
        visuals.text_color(),
    );
    painter.rect_filled(track, 3.0, visuals.widgets.inactive.bg_fill);
    let level = track.bottom() - track.height() * value.clamp(0.0, 1.0);
    painter.rect_filled(
        Rect::from_min_max(pos2(track.left(), level), track.max),
        3.0,
        visuals.selection.bg_fill,
    );
    painter.rect_filled(
        Rect::from_center_size(pos2(track.center().x, level), vec2(18.0, 5.0)),
        2.0,
        visuals.strong_text_color(),
    );
    painter.text(
        pos2(area.center().x, area.bottom()),
        Align2::CENTER_BOTTOM,
        format!("{:.0}%", value * 100.0),
        super::label_font(ui.style()),
        visuals.text_color(),
    );
    response.hint(format!(
        "{name}: drag up or down{}. Double-click: the default. It is device parameter Knob {}.",
        super::params::wheel_hint(ui.ctx()),
        index + 1
    ))
}

/// Show a button of device parameter `item.knob`: on is 1, off is 0.
fn button<L, A>(
    ui: &mut Ui,
    item: &PanelItem,
    name: &str,
    values: &[f32],
    target: &ParamTarget<L, A>,
    actions: &mut Vec<Action>,
) -> Response
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let index = usize::from(item.knob);
    let on = values.get(index).copied().unwrap_or(0.0) > 0.5;
    let size = ui.max_rect().shrink(2.0).size();
    let response = ui
        .add_sized(size, egui::Button::new(name).selected(on).frame(true))
        .hint(format!(
            "{name}: on or off. It is device parameter Knob {}.",
            index + 1
        ));
    if response.clicked() {
        actions.push((target.action)(index, if on { 0.0 } else { 1.0 }));
    }
    response
}

/// Give the text of a display value: three digits after the point, fewer for large values.
fn value_text(value: f32) -> String {
    if value.abs() >= 1_000.0 {
        format!("{value:.0}")
    } else if value.abs() >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.3}")
    }
}

/// Show the value of the module output of probe slot `slot`.
fn value_display(ui: &mut Ui, name: &str, slot: Option<usize>, probes: &Probes) {
    let area = ui.max_rect().shrink(1.0);
    let visuals = ui.visuals();
    ui.painter()
        .rect_filled(area, 3.0, visuals.extreme_bg_color);
    let value = slot.and_then(|s| probes.value(s));
    let text = value.map_or_else(|| "–".to_owned(), value_text);
    ui.painter().text(
        area.left_center() + vec2(4.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        super::label_font(ui.style()),
        visuals.weak_text_color(),
    );
    ui.painter().text(
        area.right_center() - vec2(4.0, 0.0),
        Align2::RIGHT_CENTER,
        text,
        FontId::monospace(11.0),
        visuals.strong_text_color(),
    );
    let response = ui.interact(area, ui.scope_id().with("value"), Sense::hover());
    response.hint(format!("{name}: the value of the module output now"));
}

/// Show the wave of the module output of probe slot `slot`. The height
/// fits the largest value of the picture.
fn scope_display(ui: &mut Ui, name: &str, slot: Option<usize>, probes: &Probes) {
    let area = ui.max_rect().shrink(1.0);
    let visuals = ui.visuals();
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 3.0, visuals.extreme_bg_color);
    let points = slot.map(|s| probes.points(s)).unwrap_or_default();
    let largest = points
        .iter()
        .fold(
            0.0_f32,
            |m, x| if x.is_finite() { m.max(x.abs()) } else { m },
        )
        .max(1e-4);
    let middle = area.center().y;
    painter.line_segment(
        [pos2(area.left(), middle), pos2(area.right(), middle)],
        Stroke::new(1.0, visuals.faint_bg_color),
    );
    if points.len() > 1 {
        let step = area.width() / (points.len() - 1) as f32;
        let line: Vec<Pos2> = points
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let x = if x.is_finite() { *x } else { 0.0 };
                pos2(
                    area.left() + step * i as f32,
                    middle - x / largest * (area.height() * 0.45),
                )
            })
            .collect();
        painter.add(egui::Shape::line(
            line,
            Stroke::new(1.5, super::patch_editor::AUDIO_COLOR),
        ));
    }
    painter.text(
        area.left_top() + vec2(4.0, 2.0),
        Align2::LEFT_TOP,
        format!("{name}  ±{}", value_text(largest)),
        super::label_font(ui.style()),
        visuals.weak_text_color(),
    );
    let response = ui.interact(area, ui.scope_id().with("scope"), Sense::hover());
    response.hint(format!(
        "{name}: the wave of the module output (the newest voice). The height fits the largest value."
    ));
}

/// Show the buttons that add items to the panel.
fn toolbar(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    items: &[PanelItem],
    actions: &mut Vec<Action>,
) {
    let displays = items.iter().filter(|i| i.control.is_display()).count();
    ui.horizontal(|ui| {
        for control in [Control::Knob, Control::Slider, Control::Button] {
            ui.menu_button(format!("+ {}", control.name()), |ui| {
                for knob in 0..KNOBS {
                    let text = format!("Knob {}: {}", knob + 1, patch.knob_name(knob));
                    if ui.button(text).clicked() {
                        let mut item = PanelItem::new(control);
                        item.knob = knob as u8;
                        add_item(owner, patch, item, actions);
                        ui.close();
                    }
                }
            })
            .response
            .hint(format!(
                "Add a {} of one of the 16 device parameters. A knob module in the graph reads the parameter.",
                control.name().to_lowercase()
            ));
        }
        for control in [Control::Value, Control::Scope] {
            ui.add_enabled_ui(displays < MAX_DISPLAYS, |ui| {
                ui.menu_button(format!("+ {}", control.name()), |ui| {
                    source_menu(ui, patch, |source| {
                        let mut item = PanelItem::new(control);
                        item.source = Some(source);
                        add_item(owner, patch, item, actions);
                    });
                })
                .response
                .hint("Show a module output on the panel")
                .on_disabled_hover_text("A panel has at most 8 displays");
            });
        }
        if ui.button("+ Text").hint("Add a text to the panel").clicked() {
            let mut item = PanelItem::new(Control::Label);
            item.text = "Text".into();
            add_item(owner, patch, item, actions);
        }
        ui.label(
            RichText::new("Drag to move, the corner to size, right-click for more.")
                .small()
                .weak(),
        );
    });
}

/// Add `item` at the first free place of the panel. A full panel stays as it is.
fn add_item(owner: PatchOwner, patch: &Patch, item: PanelItem, actions: &mut Vec<Action>) {
    actions.push(change_panel(patch, owner, "Add panel item", |patch| {
        // A full panel gives an error and does not change.
        let _ = patch.add_panel_item(item, None);
    }));
}

/// Show the module outputs of the top graph as menu items. A click gives
/// the source to `chosen` and closes the menu.
fn source_menu(ui: &mut Ui, patch: &Patch, mut chosen: impl FnMut(Source)) {
    for module in &patch.graph.modules {
        let outputs = module.outputs();
        if outputs.is_empty() || module.sub.is_some() {
            continue;
        }
        for (port, output) in outputs.iter().enumerate() {
            let text = format!("{}.{}", module.title(), output.name);
            if ui.button(text).clicked() {
                chosen(Source {
                    module: module.id.to_string(),
                    output: port as u8,
                });
                ui.close();
            }
        }
    }
}

/// Handle the drags and the menu of `item` (index `index`) in the panel editor.
fn edit_item(
    ui: &mut Ui,
    panel: &Panel<'_>,
    (index, item): (usize, &PanelItem),
    shown: Rect,
    drag: &mut Option<Drag>,
    actions: &mut Vec<Action>,
) {
    let (owner, patch) = (panel.owner, panel.patch);
    let visuals = ui.visuals().clone();
    let id = Id::unique(("patch panel item", owner_salt(owner), index));
    let response = ui
        .interact(shown, id, Sense::click_and_drag())
        .hint(format!(
            "{}: drag to move it, the corner to size it, right-click to change or remove it",
            item.control.name()
        ));
    let handle = Rect::from_min_size(shown.max - vec2(8.0, 8.0), vec2(8.0, 8.0));
    let size_response = ui.interact(handle, id.with("size"), Sense::drag());
    let active = response.hovered() || response.dragged() || size_response.dragged();
    ui.painter().rect_stroke(
        shown,
        3.0,
        Stroke::new(
            if active { 2.0 } else { 1.0 },
            if active {
                visuals.selection.stroke.color
            } else {
                visuals.widgets.inactive.fg_stroke.color
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .rect_filled(handle, 1.0, visuals.selection.stroke.color);
    if response.drag_started() {
        *drag = Some(Drag::Move(index, Vec2::ZERO));
    }
    if size_response.drag_started() {
        *drag = Some(Drag::Size(index, Vec2::ZERO));
    }
    match drag {
        Some(Drag::Move(i, delta)) if *i == index && response.dragged() => {
            *delta += response.drag_delta();
        }
        Some(Drag::Size(i, delta)) if *i == index && size_response.dragged() => {
            *delta += size_response.drag_delta();
        }
        _ => {}
    }
    if (response.drag_stopped() || size_response.drag_stopped())
        && let Some(done) = drag.take()
    {
        let (cell, size) = placed(item, done);
        actions.push(change_panel(patch, owner, "Move panel item", |patch| {
            // A taken place leaves the item where it was.
            let _ = patch.place_panel_item(index, cell, size);
        }));
    }
    response.context_menu(|ui| item_menu(ui, owner, patch, index, item, actions));
}

/// Give the cell and the size of `item` after the drag `done`, by whole cells.
fn placed(item: &PanelItem, done: Drag) -> ((u8, u8), (u8, u8)) {
    let cells = |delta: f32| (delta / CELL).round() as i32;
    let clamp = |value: i32, max: u8| value.clamp(0, i32::from(max)) as u8;
    match done {
        Drag::Move(_, delta) => (
            (
                clamp(i32::from(item.cell.0) + cells(delta.x), COLUMNS - 1),
                clamp(i32::from(item.cell.1) + cells(delta.y), ROWS - 1),
            ),
            item.size,
        ),
        Drag::Size(_, delta) => (
            item.cell,
            (
                clamp(i32::from(item.size.0) + cells(delta.x), COLUMNS).max(1),
                clamp(i32::from(item.size.1) + cells(delta.y), ROWS).max(1),
            ),
        ),
    }
}

/// Show the right-click menu of panel item `index`: its parameter or
/// source, its text, the knob name, and "Remove".
fn item_menu(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    index: usize,
    item: &PanelItem,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(item.control.name()).strong());
    if item.control.is_parameter() {
        ui.menu_button(format!("Parameter: Knob {}", item.knob + 1), |ui| {
            for knob in 0..KNOBS {
                let text = format!("Knob {}: {}", knob + 1, patch.knob_name(knob));
                if ui.button(text).clicked() {
                    actions.push(change_panel(patch, owner, "Panel parameter", |patch| {
                        if let Some(item) = patch.panel.get_mut(index) {
                            item.knob = knob as u8;
                        }
                    }));
                    ui.close();
                }
            }
        });
        let knob = usize::from(item.knob);
        let name_id = Id::unique(("patch knob name", owner_salt(owner), knob));
        let mut name: String = ui
            .data(|d| d.get_temp(name_id))
            .unwrap_or_else(|| patch.knobs.get(knob).cloned().unwrap_or_default());
        ui.horizontal(|ui| {
            ui.label("Knob name");
            let response = ui.add(
                TextEdit::singleline(&mut name)
                    .hint_text(format!("Knob {}", knob + 1))
                    .desired_width(120.0),
            );
            if response.changed() {
                ui.data_mut(|d| d.insert_temp(name_id, name.clone()));
            }
            if response.lost_focus() {
                ui.data_mut(|d| d.remove::<String>(name_id));
                actions.push(change_panel(patch, owner, "Knob name", |patch| {
                    if patch.knobs.len() <= knob {
                        patch.knobs.resize(knob + 1, String::new());
                    }
                    patch.knobs[knob] = name.trim().to_owned();
                }));
            }
        });
    }
    if item.control.is_display() {
        ui.menu_button("Source", |ui| {
            source_menu(ui, patch, |source| {
                actions.push(change_panel(patch, owner, "Panel source", |patch| {
                    if let Some(item) = patch.panel.get_mut(index) {
                        item.source = Some(source);
                    }
                }));
            });
        });
    }
    let text_id = Id::unique(("patch panel text", owner_salt(owner), index));
    let mut text: String = ui
        .data(|d| d.get_temp(text_id))
        .unwrap_or_else(|| item.text.clone());
    ui.horizontal(|ui| {
        ui.label("Text");
        let response = ui.add(
            TextEdit::singleline(&mut text)
                .hint_text("The name")
                .desired_width(120.0),
        );
        if response.changed() {
            ui.data_mut(|d| d.insert_temp(text_id, text.clone()));
        }
        if response.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(text_id));
            actions.push(change_panel(patch, owner, "Panel text", |patch| {
                if let Some(item) = patch.panel.get_mut(index) {
                    item.text = text.trim().to_owned();
                }
            }));
        }
    });
    ui.separator();
    if ui.button("Remove").clicked() {
        actions.push(change_panel(patch, owner, "Remove panel item", |patch| {
            // The index comes from the shown items.
            let _ = patch.remove_panel_item(index);
        }));
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_moves_and_sizes_by_whole_cells() {
        let mut item = PanelItem::new(Control::Knob);
        item.cell = (2, 1);
        assert_eq!(
            placed(&item, Drag::Move(0, vec2(CELL * 1.6, -CELL * 3.0))),
            ((4, 0), (3, 3))
        );
        assert_eq!(
            placed(&item, Drag::Size(0, vec2(-CELL * 5.0, CELL))),
            ((2, 1), (1, 4))
        );
        assert_eq!(value_text(1234.7), "1235");
        assert_eq!(value_text(-0.5), "-0.500");
    }
}
