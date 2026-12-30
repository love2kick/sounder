//! The info view: a strip that tells what the control under the pointer does.
//!
//! Controls give their text through [`Hint::hint`], which also shows the
//! tooltip. Without a control under the pointer, the strip describes the part
//! of the window under the pointer.

use eframe::egui::{self, Context, Id, Response, RichText, Ui, WidgetText};

use super::shortcuts::system_keys;

/// A tooltip that also goes into the info view.
pub trait Hint {
    /// Show `text` as the tooltip, and in the info view while the pointer is on the control.
    fn hint(self, text: impl Into<WidgetText>) -> Self;

    /// Show `text` as the tooltip of a disabled control, and in the info view:
    /// the reason why the control does nothing now and what to do first.
    fn why(self, text: impl Into<WidgetText>) -> Self;

    /// Show the text that `text` makes, like [`Hint::hint`]. The text is made
    /// only while the pointer is on the control, so a control that is not
    /// under the pointer costs no `format!`.
    fn hint_with<T: Into<WidgetText>>(self, text: impl FnOnce() -> T) -> Self;
}

/// Give a tooltip with the names of the keys on this system ("Cmd" on macOS).
fn with_system_keys(text: WidgetText) -> WidgetText {
    match text {
        WidgetText::Text(text) if text.contains("Ctrl") => system_keys(&text).into_owned().into(),
        text => text,
    }
}

impl Hint for Response {
    fn hint(self, text: impl Into<WidgetText>) -> Self {
        let text = with_system_keys(text.into());
        if self.hovered() {
            set(&self.ctx, text.text());
        }
        self.on_hover_text(text)
    }

    fn why(self, text: impl Into<WidgetText>) -> Self {
        let text = with_system_keys(text.into());
        if !self.enabled() && self.contains_pointer() {
            set(&self.ctx, text.text());
        }
        self.on_disabled_hover_text(text)
    }

    fn hint_with<T: Into<WidgetText>>(self, text: impl FnOnce() -> T) -> Self {
        if self.contains_pointer() {
            self.hint(text())
        } else {
            self
        }
    }
}

fn id() -> Id {
    Id::unique("sounder-info-view")
}

/// Set the text of the info view for this frame.
pub fn set(ctx: &Context, text: &str) {
    ctx.data_mut(|d| d.insert_temp(id(), text.to_owned()));
}

/// Take the text that a control set in this frame, or `None`.
pub fn take(ctx: &Context) -> Option<String> {
    ctx.data_mut(|d| d.remove_temp::<String>(id()))
}

/// The parts of the window that the info view describes when no control is under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// The transport bar.
    Transport,
    /// The browser.
    Browser,
    /// The device panel.
    Devices,
    /// The status bar.
    Status,
    /// The Session view.
    Session,
    /// The Arrangement view.
    Arrangement,
    /// The mixer.
    Mixer,
    /// The clip editor.
    Clip,
}

impl Area {
    /// The text of the info view for the area.
    pub fn text(self) -> &'static str {
        match self {
            Self::Transport => {
                "Transport: play, stop, record, tempo and loop. Tap sets the tempo from your taps. \
                 Hold ◀ or ▶ to nudge the tempo for a moment."
            }
            Self::Browser => {
                "Browser: double-click an item to add it to the selected track, or drag it to a \
                 track, a device chain, a slot or a pad. Ctrl+F searches."
            }
            Self::Devices => {
                "Device panel: the instrument and the effects of the selected track. Drag a knob \
                 up or down, Shift+drag for fine steps, double-click for the default value. \
                 Right-click a knob for MIDI learn and key mapping."
            }
            Self::Status => {
                "Status bar: audio device, CPU load, the computer keyboard, the mappings, \
                 the undo history, the messages and the settings."
            }
            Self::Session => {
                "Session view: tracks are columns, scenes are rows. Click ▶ in a slot to launch \
                 or stop the clip, click a scene to launch the row. In an empty slot, \"+ 4 bars\" \
                 makes a clip and \"+ file…\" loads a sample. To record into the selected slot, press \
                 R or click ● at the top. Right-click for more."
            }
            Self::Arrangement => {
                "Arrangement view: the timeline. Drag clips to move them, drag their edges to \
                 trim them. Right-click the ruler for locators and tempo changes."
            }
            Self::Mixer => {
                "Mixer: click a strip to select its channel, click an effect to open it. Left and \
                 Right select, Up and Down change the volume. The wheel scrolls the tracks, Ctrl+wheel \
                 changes the width."
            }
            Self::Clip => {
                "Clip editor: drag on a free place to draw a note or steps, Ctrl+drag selects. A drag \
                 on a note moves it, a double-click removes it, Alt+drag changes its velocity."
            }
        }
    }
}

/// Show the info view: `text` from a control, or the text of `area`.
///
/// The view is one line: the lines of the text join with " · ", and a long
/// text ends with "…" (the pointer on it shows all). A view that grows with
/// its text moves the views above it, and a drop target slides away from
/// the pointer during a drag.
pub fn show(ui: &mut Ui, text: Option<&str>, area: Option<Area>) {
    let text = text.or(area.map(Area::text)).unwrap_or(
        "Info view: move the pointer over a control to see what it does. F2 shows or hides it.",
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new("ⓘ").strong());
        ui.add(egui::Label::new(one_line(text)).truncate());
    });
}

/// Give `text` in one line: its lines join with " · ".
fn one_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Show the info view in a bottom panel of `ui`, with the frame rate text `meter` on the right.
pub fn panel(
    ui: &mut Ui,
    text: Option<&str>,
    area: Option<Area>,
    meter: Option<&str>,
) -> egui::Rect {
    super::line_light::show_panel(egui::Panel::bottom("info-view"), ui, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(meter) = meter {
                    ui.weak(meter).on_hover_text(
                        "The frames per second of the window and the time of the Sounder code in one frame",
                    );
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    show(ui, text, area);
                });
            });
        });
    })
    .response
    .rect
}
