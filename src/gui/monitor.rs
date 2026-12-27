//! The monitor in the window: "Dim", "Mono" and "Ref" with the listening time in the top
//! bar, and the window "Reference".
//!
//! Each part of the top bar has a fixed cell: no state moves another control.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Button, Color32, Context, Key, Label, Layout, Modifiers, Pos2, Rect, Response,
    RichText, Role, Sense, Stroke, TextStyle, Ui, WidgetInfo, pos2, vec2,
};
use sounder_ui::cell;

use super::actions::{Action, WindowAction};
use super::info::Hint;
use super::theme::Palette;
use crate::controller::{Controller, DIM_LEVELS, LoadedReference, REFERENCE_STEP};
use crate::settings::Settings;

/// The title of the window.
pub const TITLE: &str = "Reference";

/// The width of the content of the window, in points.
const WINDOW_WIDTH: f32 = 440.0;

/// The height of the overview, in points.
const OVERVIEW_HEIGHT: f32 = 72.0;

/// The characters of the listening time: "12:34".
const TIME_CHARS: usize = 5;

/// An action of the monitor. None of them changes the project.
#[derive(Debug, Clone, PartialEq)]
pub enum MonitorAction {
    /// Turn "Dim" on or off.
    Dim(bool),
    /// Set the level of "Dim" in dB.
    DimLevel(f32),
    /// Turn "Mono" on or off.
    Mono(bool),
    /// Play the reference in place of the mix, or the mix. Without a file it opens the
    /// file dialog.
    Reference(bool),
    /// Open the file dialog for the reference.
    ChooseFile,
    /// Use a reference file.
    File(PathBuf),
    /// Load the last reference file for the window.
    Load,
    /// Go to a position in the reference in seconds.
    Seek(f64),
    /// Match the loudness of the reference to the mix.
    Match(bool),
}

/// The state of the monitor in the window.
#[derive(Debug, Default)]
pub struct MonitorUi {
    /// Tells if the window "Reference" is open.
    pub open: bool,
    /// Tells if the window was open in the last frame.
    was_open: bool,
    /// The button "Ref" in the last frame.
    button: Option<Rect>,
}

/// Give the text of the listening time for the hint of "Dim".
fn listening_hint(minutes: u64) -> String {
    let time = match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    };
    format!("You listen for {time} without a break of 5 minutes.")
}

/// Give a position as `m:ss`.
fn time_text(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Give the name of a file for people.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

impl MonitorUi {
    /// Make the state. With `open`, the window is open at the start.
    pub fn with_open(open: bool) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }

    /// Show the listening time, "Dim", "Mono" and "Ref". The layout goes from the right to
    /// the left.
    pub fn buttons(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        settings: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let mut act = |action| actions.push(Action::Window(WindowAction::Listen(action)));
        let hears = controller.hears_reference();
        let state = match controller.reference_file().map(file_name) {
            None => "No file yet: a click opens \"Choose a file…\"".to_owned(),
            Some(name) if controller.reference_loads() => format!("{name} loads"),
            Some(name) => name,
        };
        let reference = ui.add(Button::selectable(hears, "Ref")).hint(format!(
            "Reference: you hear a known song in place of the mix, at the same loudness \
             (Ctrl+Alt+R). The transport and the song go on without sound, also the metronome \
             and the notes that you play. A preview sounds on top. The export does not change. \
             Right-click: the file, its position and the loudness. {state}"
        ));
        if reference.clicked() {
            act(MonitorAction::Reference(!hears));
        }
        if reference.secondary_clicked() {
            self.open = !self.open;
        }
        self.button = Some(reference.rect);

        let mono = controller.mono();
        if ui
            .add(Button::selectable(mono, "Mono"))
            .hint(
                "Mono: both sides play the sum of left and right (Ctrl+Alt+M), as a phone does. \
                 A sound that gets quiet here has a phase problem. The meters and the export do \
                 not change",
            )
            .clicked()
        {
            act(MonitorAction::Mono(!mono));
        }

        let dim = controller.dim();
        let level = controller.monitor_choices().dim_db;
        let listening = listening_hint(controller.listening_minutes());
        let button = ui.add(Button::selectable(dim, "Dim")).hint(format!(
            "Dim: the output is {:.0} dB quieter (Ctrl+Alt+Q). Right-click: 6, 12 or 20 dB. The \
             meters and the export do not change. {listening}",
            -level
        ));
        if button.clicked() {
            act(MonitorAction::Dim(!dim));
        }
        button.context_menu(|ui| {
            for db in DIM_LEVELS {
                if ui.radio(level == db, format!("{db:.0} dB")).clicked() {
                    act(MonitorAction::DimLevel(db));
                    ui.close();
                }
            }
        });

        let time = controller.listening_text(settings.listening_time_after);
        let cell = cell::value_text(ui, time.as_deref().unwrap_or(""), TIME_CHARS);
        if time.is_some() {
            cell.hint(format!(
                "{listening} Settings → Audio → \"Show the listening time after\" hides this time"
            ));
        }
    }

    /// Take the keys of the window. Call it only while the window has the keys.
    pub fn take_window_keys(
        &mut self,
        ctx: &Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        // Nothing to delete here: the keys must not remove the selected track.
        for key in [Key::Delete, Key::Backspace] {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        }
        let mut step = 0.0;
        for (key, seconds) in [
            (Key::ArrowRight, REFERENCE_STEP),
            (Key::ArrowLeft, -REFERENCE_STEP),
        ] {
            let count = ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
            step += count as f64 * seconds;
        }
        if step != 0.0 && controller.loaded_reference().is_some() {
            let to = controller.reference_position() + step;
            actions.push(Action::Window(WindowAction::Listen(MonitorAction::Seek(
                to,
            ))));
        }
    }

    /// Show the window "Reference".
    pub fn window(&mut self, ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
        if self.open && !self.was_open {
            actions.push(Action::Window(WindowAction::Listen(MonitorAction::Load)));
        }
        self.was_open = self.open;
        if !self.open {
            return;
        }
        // Below the transport bar: the person changes the song and the reference together.
        let corner = self.button.map_or(pos2(600.0, 60.0), |b| {
            pos2(b.right() - WINDOW_WIDTH - 20.0, b.bottom() + 36.0)
        });
        let mut open = true;
        egui::Window::new(TITLE)
            .open(&mut open)
            .default_pos(corner)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_width(WINDOW_WIDTH);
                content(ui, controller, actions);
            });
        self.open = open;
    }
}

fn content(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let mut act = |action| actions.push(Action::Window(WindowAction::Listen(action)));
    let loaded = controller.loaded_reference();
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("Choose a file…")
                .hint("A known song: WAV, FLAC or MP3, at most 12 minutes")
                .clicked()
            {
                act(MonitorAction::ChooseFile);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let name = match controller.reference_file() {
                    None => "No reference file".to_owned(),
                    Some(path) if controller.reference_loads() => {
                        format!("{} loads…", file_name(path))
                    }
                    Some(path) => file_name(path),
                };
                ui.add(Label::new(RichText::new(name).strong()).truncate());
            });
        });
    });
    overview(ui, controller, loaded, &mut act);
    let (position, length) = loaded.map_or((0.0, 0.0), |loaded| {
        (controller.reference_position(), loaded.seconds())
    });
    ui.horizontal(|ui| {
        let text = format!("{} of {}", time_text(position), time_text(length));
        // `12:00 of 12:00`.
        cell::value_text(ui, &text, 14).hint("The position in the reference and its length");
        ui.weak("Click: position · Left and Right: 10 s");
    });
    let loudness = ui.monospace(controller.reference_loudness_text());
    loudness.hint(
        "The loudness of the full reference, the loudness of the mix over 3 s when it played \
         last, and the gain of the reference. The gain is never over 0 dB",
    );
    let mut matched = controller.monitor_choices().match_loudness;
    if ui
        .checkbox(&mut matched, "Match the loudness")
        .hint(
            "Each time you turn \"Ref\" on, the reference gets as loud as the mix at that \
             moment. A loud song then sounds not better only because it is loud. Off: the file \
             plays with its own level",
        )
        .changed()
    {
        act(MonitorAction::Match(matched));
    }
    ui.separator();
    ui.label("Last files");
    let files = &controller.monitor_choices().files;
    if files.is_empty() {
        ui.weak("None yet");
    }
    let current = loaded.map(LoadedReference::path);
    for path in files {
        let on = current == Some(path);
        let button = Button::selectable(on, file_name(path)).truncate();
        if ui.add(button).hint(path.display().to_string()).clicked() && !on {
            act(MonitorAction::File(path.clone()));
        }
    }
}

/// Show the overview of the reference with its position. A click or a drag sets the position.
fn overview(
    ui: &mut Ui,
    controller: &Controller,
    loaded: Option<&LoadedReference>,
    act: &mut impl FnMut(MonitorAction),
) -> Response {
    let size = vec2(ui.available_width(), OVERVIEW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| {
        WidgetInfo::labeled(Role::Button, ui.is_enabled(), "Overview of the reference")
    });
    let palette = Palette::of_ui(ui);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, palette.lane);
    let Some(loaded) = loaded else {
        let text = if controller.reference_loads() {
            "The file loads…"
        } else {
            "Choose a file to see it here"
        };
        let font = TextStyle::Body.resolve(ui.style());
        let align = egui::Align2::CENTER_CENTER;
        painter.text(rect.center(), align, text, font, palette.hint);
        return response;
    };
    painter.add(wave(loaded, rect, palette.note));
    let part = controller.reference_position() / loaded.seconds().max(0.001);
    let x = rect.left() + rect.width() * part.clamp(0.0, 1.0) as f32;
    let stroke = Stroke::new(palette.line_width.max(1.0), palette.playhead);
    painter.vline(x, rect.y_range(), stroke);
    if (response.clicked() || response.dragged())
        && let Some(Pos2 { x, .. }) = response.interact_pointer_pos()
    {
        let part = f64::from(((x - rect.left()) / rect.width()).clamp(0.0, 1.0));
        act(MonitorAction::Seek(part * loaded.seconds()));
    }
    response.hint("The full reference file. Click or drag to set the position")
}

/// Give the wave of the full file, with one column for each point.
fn wave(loaded: &LoadedReference, rect: Rect, color: Color32) -> egui::Mesh {
    let columns = rect.width().max(1.0) as u64;
    let frames = loaded.frames() as u64;
    let span = frames.div_ceil(columns);
    let mut mesh = egui::Mesh::default();
    for column in 0..columns {
        let level = loaded.peaks().max(column * frames / columns, span).min(1.0);
        let half = (level * rect.height() / 2.0).max(0.5);
        let x = rect.left() + column as f32;
        let y = rect.center().y;
        let bar = Rect::from_x_y_ranges(x..=x + 1.0, y - half..=y + half);
        mesh.add_colored_rect(bar, color);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_name_the_time() {
        assert_eq!(
            listening_hint(72),
            "You listen for 1 h 12 min without a break of 5 minutes."
        );
        assert!(listening_hint(0).contains("for 0 min"));
        assert_eq!(time_text(83.9), "1:23");
        assert_eq!(time_text(-1.0), "0:00");
    }
}
