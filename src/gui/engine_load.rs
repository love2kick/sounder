//! The warning about the engine load: the cell at the top right of the
//! window and its popup with the ways to make the song lighter.
//!
//! The place of the cell is always reserved: a warning moves no control.

use std::time::Instant;

use eframe::egui::{
    Align, Align2, Button, Color32, Layout, Popup, PopupCloseBehavior, RectAlign, Response,
    RichText, Sense, Stroke, StrokeKind, TextStyle, Ui, vec2,
};
use sounder_engine::TrackId;

use super::actions::{Action, RoutingAction, WindowAction};
use super::settings::next_block_size;
use super::theme::Palette;
use crate::controller::{Controller, LoadLevel, RenderMode, whole};
use crate::gui::info::Hint;
use crate::settings::suggested_threads;

/// The longest warning: it gives the width of the cell.
const WIDEST: &str = "Overloaded 999 % · Fix…";

/// The tracks that the popup lists.
const TRACKS: usize = 3;

/// The width of the popup in points.
const POPUP_WIDTH: f32 = 340.0;

/// A way to make the engine lighter that is not an edit of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineFix {
    /// Use this number of worker threads.
    Threads(usize),
    /// Use this block size in frames.
    BlockSize(u32),
    /// Stop the transport, the held notes, the tails and the preview.
    StopAllSound,
}

/// The state of the popup.
#[derive(Debug, Default)]
pub struct EngineLoadUi {
    /// Tells if the popup is open.
    pub open: bool,
    /// The tracks that the open popup lists. They keep their order while it
    /// is open: a button must not move under the pointer.
    tracks: Vec<TrackId>,
}

/// Give the color of a load level: the warning or the error token, or
/// `normal` for a normal load.
pub fn level_color(ui: &Ui, level: LoadLevel, normal: Color32) -> Color32 {
    match level {
        LoadLevel::Normal => normal,
        LoadLevel::High => Palette::of_ui(ui).warning,
        LoadLevel::Overloaded => Palette::of_ui(ui).error,
    }
}

/// Show the warning cell and the popup while it is open.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut EngineLoadUi,
    actions: &mut Vec<Action>,
) {
    let cell = warning_cell(ui, controller);
    let was_open = state.open;
    if state.open {
        if state.tracks.is_empty() {
            state.tracks = controller.heaviest_tracks(TRACKS);
        }
        let EngineLoadUi { open, tracks } = state;
        Popup::from_response(&cell)
            .open_bool(open)
            .align(RectAlign::BOTTOM_END)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(POPUP_WIDTH);
                popup(ui, controller, tracks, actions);
            });
    }
    // After the popup: the click that opens it would close it as a click outside.
    if cell.clicked() {
        state.open = !was_open;
        ui.ctx().request_repaint();
    }
    if !state.open {
        state.tracks.clear();
    }
}

/// Show the warning of the engine load in its reserved cell.
fn warning_cell(ui: &mut Ui, controller: &Controller) -> Response {
    let now = Instant::now();
    let load = controller.cpu_load();
    let font = TextStyle::Button.resolve(ui.style());
    let padding = ui.spacing().button_padding;
    let widest = ui
        .painter()
        .layout_no_wrap(WIDEST.to_owned(), font, Color32::PLACEHOLDER);
    let size = vec2(
        (widest.size().x + padding.x * 4.0).ceil(),
        ui.spacing().interact_size.y,
    );
    let Some(text) = load.warning(now) else {
        return ui.allocate_response(size, Sense::hover());
    };
    let palette = Palette::of_ui(ui);
    let color = level_color(ui, load.level(now), palette.text);
    // No fill: the text tokens keep their contrast on the panel color.
    let button = Button::new(RichText::new(text).color(color)).fill(Color32::TRANSPARENT);
    let response = ui.add_sized(size, button);
    button_frame(ui, &response, color);
    response.hint(
        "The audio engine needs this part of the audio time. From 100 % the sound has \
         gaps and the controls answer late. Click to see what helps",
    )
}

/// Paint a frame in `color` inside a button. The stroke of an egui button
/// makes the button larger: this one does not.
pub fn button_frame(ui: &Ui, button: &Response, color: Color32) {
    let stroke = Stroke::new(Palette::of_ui(ui).line_width, color);
    let radius = ui.visuals().widgets.inactive.corner_radius;
    ui.painter()
        .rect_stroke(button.rect, radius, stroke, StrokeKind::Inside);
}

/// Show the ways to make the song lighter.
fn popup(ui: &mut Ui, controller: &Controller, tracks: &[TrackId], actions: &mut Vec<Action>) {
    ui.strong("Make the song lighter");
    ui.label("At 100 % of the audio time and above, the sound has gaps.");
    ui.separator();
    if tracks.is_empty() {
        ui.weak("No track uses the CPU now. Play the song to see the heavy tracks.");
    }
    for &id in tracks {
        track_row(ui, controller, id, actions);
    }
    ui.separator();
    let threads = controller.threads();
    let suggested = suggested_threads();
    if suggested > 0 {
        fix_button(
            ui,
            &format!("Use {suggested} worker threads"),
            (threads < suggested).then_some(EngineFix::Threads(suggested)),
            "Sounder uses this number of worker threads already",
            &format!(
                "The tracks play on more than one processor core. Now: {threads} worker \
                 threads. The sound stops for a moment"
            ),
            actions,
        );
    }
    let block = controller.block_size();
    let larger = next_block_size(block);
    fix_button(
        ui,
        &larger.map_or_else(
            || "Larger block size".to_owned(),
            |size| format!("Larger block size: {size} frames"),
        ),
        larger.map(EngineFix::BlockSize),
        "The block size is the largest already",
        "The engine gets more time for each block, so short load peaks make no gaps. \
         Live notes sound a little later. The sound stops for a moment",
        actions,
    );
    fix_button(
        ui,
        "■ Stop all sound",
        Some(EngineFix::StopAllSound),
        "",
        "Stop the song, the held notes, the tails and the preview at once. The audio \
         output starts again",
        actions,
    );
    if cfg!(debug_assertions) {
        ui.separator();
        ui.colored_label(
            Palette::of_ui(ui).warning,
            "This is a debug build. A release build needs much less CPU: cargo run --release",
        );
    }
}

/// Show one heavy track: its name, its load and the "Freeze" button.
fn track_row(ui: &mut Ui, controller: &Controller, id: TrackId, actions: &mut Vec<Action>) {
    // A frozen track or a removed track keeps its row until the popup closes.
    let name = controller
        .project()
        .track(id)
        .map_or_else(|| "(removed)".to_owned(), |t| format!("{id} {}", t.name));
    let problem = controller.freeze_problem(id);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), ui.spacing().interact_size.y),
        Layout::right_to_left(Align::Center),
        |ui| {
            if ui
                .add_enabled(problem.is_none(), Button::new("Freeze"))
                .why(problem.unwrap_or_default())
                .hint(format!(
                    "Freeze {name}: render the instrument and its effects into audio. \"Back to \
                     MIDI\" in the track menu gives the instrument back"
                ))
                .clicked()
            {
                actions.push(Action::Routing(RoutingAction::Render(
                    id,
                    RenderMode::Freeze,
                )));
            }
            // `1000 %`.
            sounder_ui::cell::value_text(ui, &whole(controller.cpu_load().track(id)), 6);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(eframe::egui::Label::new(name).truncate());
            });
        },
    );
}

/// Show a button of the popup. `fix` is `None` if it has no effect now, and
/// `why` tells the reason.
fn fix_button(
    ui: &mut Ui,
    text: &str,
    fix: Option<EngineFix>,
    why: &str,
    hint: &str,
    actions: &mut Vec<Action>,
) {
    let clicked = ui
        .add_enabled(fix.is_some(), Button::new(text))
        .why(why)
        .hint(hint)
        .clicked();
    if clicked && let Some(fix) = fix {
        actions.push(Action::Window(WindowAction::EngineFix(fix)));
    }
}

/// Show "Underruns: n" in a fixed cell of the status bar. It has the error
/// color for 2 s after an underrun. A click opens the popup.
pub fn underruns(ui: &mut Ui, controller: &Controller, state: &mut EngineLoadUi) {
    let text = format!("Underruns: {}", controller.xruns());
    let palette = Palette::of_ui(ui);
    let color = if controller.cpu_load().underrun_lately(Instant::now()) {
        palette.error
    } else {
        palette.text
    };
    let label = sounder_ui::cell::fixed_label(ui, &text, "Underruns: 0000", color);
    let clicked = label
        .interact(Sense::click())
        .hint(
            "Blocks that came too late for the sound card: each one is a gap in the sound. \
             Click to see what helps",
        )
        .clicked();
    if clicked {
        state.open = true;
        ui.ctx().request_repaint();
    }
}

/// Paint "CPU 12 %" of a heavy track into the reserved `rect` of its header.
/// A click opens a menu with "Freeze to audio".
pub fn track_cell(
    ui: &mut Ui,
    controller: &Controller,
    id: TrackId,
    rect: eframe::egui::Rect,
    actions: &mut Vec<Action>,
) {
    let load = controller.cpu_load();
    if !load.is_heavy(id, Instant::now()) {
        return;
    }
    let text = format!("CPU {}", whole(load.track(id)));
    let cell = ui
        .interact(
            rect,
            eframe::egui::Id::unique(("track cpu", id)),
            Sense::click(),
        )
        .hint("The track uses this part of the audio time. Click to freeze it to audio");
    cell.widget_info(|| {
        eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, ui.is_enabled(), &text)
    });
    let font = eframe::egui::FontId::monospace(super::small_font(ui.style()).size);
    let color = Palette::of_ui(ui).warning;
    ui.painter()
        .text(rect.left_center(), Align2::LEFT_CENTER, text, font, color);
    Popup::menu(&cell).show(|ui| super::menus::freeze_items(ui, controller, id, actions));
}
