//! The status bar.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Label, Layout, RichText, Ui};
use sounder_engine::ChannelTarget;
use sounder_model::ProgramButton;

use super::SounderApp;
use super::toasts::StatusNote;
use crate::controller::{ClipRef, Controller, Notice, NoticeKind, percent};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::keyboard::ComputerKeyboard;
use crate::gui::messages::notice_text;
use crate::gui::shortcuts::{Shortcut, keys_of};
use crate::gui::{
    compressor_panel, distortion_panel, engine_load, line_light, midi, program_buttons, theme,
};

/// The width of an error beside such a text in points, at least.
const ERROR_NOTE_WIDTH: f32 = 90.0;

impl SounderApp {
    pub(super) fn status_bar(
        &mut self,
        ui: &mut Ui,
        controller: &mut Controller,
        actions: &mut Vec<Action>,
    ) {
        // The buttons first, from the right: they stay in the window, and the
        // texts on the left are cut when the window is narrow.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.status_buttons(ui, controller, actions);
            line_light::separator(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                // A text that does not fit ends at the buttons, not under them.
                ui.shrink_clip_rect(ui.max_rect());
                self.status_texts(ui, controller);
            });
        });
    }

    /// Show the texts of the status bar: the device, the load, the work, the keys, the tool, the
    /// selection and the last message.
    fn status_texts(&mut self, ui: &mut Ui, controller: &mut Controller) {
        device_text(ui, controller);
        line_light::separator(ui);
        load_text(ui, controller);
        line_light::separator(ui);
        engine_load::underruns(ui, controller, &mut self.engine_load);
        file_work_texts(ui, controller);
        engine_work_texts(ui, controller);
        distortion_panel::solo_status(ui, controller);
        compressor_panel::listen_status(ui, controller);
        line_light::separator(ui);
        self.keys_switch(ui, controller);
        self.end_texts(ui, controller);
    }

    /// Show what the keys play. A click turns them on or off.
    fn keys_switch(&mut self, ui: &mut Ui, controller: &mut Controller) {
        let live = controller.live_tracks();
        let target = live
            .first()
            .and_then(|&id| controller.project().track(id))
            .map(|t| match live.len() - 1 {
                0 => format!("{} {}", t.id, t.name),
                more => format!("{} {} + {more} armed", t.id, t.name),
            });
        let mut text = keys_text(&self.keyboard, target.as_deref());
        let mut pinned = controller.keys_pinned();
        if pinned && self.keyboard.enabled {
            text.push_str(" (pinned)");
        }
        let keys = ui.selectable_label(self.keyboard.enabled, text).hint(
            "The track that the computer keyboard and the MIDI inputs play: the selected \
                 MIDI track. The armed tracks play too. A to L are the notes, Z and X change \
                 the octave, C and V the velocity. Click to turn the keys on or off. \
                 Right-click for \"Keys in scale\" (A to L play the project scale) and to pin \
                 the keys to their track.",
        );
        if keys.clicked() {
            self.keyboard.enabled = !self.keyboard.enabled;
        }
        let mut in_scale = self.settings.saved().keys_in_scale;
        keys.context_menu(|ui| {
            if midi::scale_switch(ui, controller, &mut in_scale) {
                self.update_settings(|s| s.keys_in_scale = in_scale);
                ui.close();
            }
            if ui
                .checkbox(&mut pinned, "Pin the keys to this track")
                .changed()
            {
                controller.set_keys_pinned(pinned);
                // Free keys go to the selected track at once.
                if let Some(track) = self.selection.track().filter(|_| !pinned) {
                    let _ = controller.set_keys_track(track);
                }
                ui.close();
            }
        });
    }

    /// Show the texts that end at the buttons: the edit keys or a note, the tool, the selection
    /// and the last message.
    fn end_texts(&mut self, ui: &mut Ui, controller: &Controller) {
        let now = ui.input(|input| input.time);
        self.status_note = self.status_note.take().filter(|note| note.until > now);
        // A note takes the place of the texts at the end: a window of a usual width
        // has no room for both.
        if self.status_note.is_none() {
            self.edit_key_texts(ui, controller);
        }
        let tool = if let Some(target) = controller.learn_waiting() {
            Some(if target.is_button() {
                "MIDI learn: press a button"
            } else if controller.takes_press(target) {
                "MIDI learn: press a button or move a controller"
            } else {
                "MIDI learn: move a controller"
            })
        } else if controller.key_learn_waiting().is_some() {
            Some("Key map: press a key")
        } else {
            self.editor.tool()
        };
        if let Some(tool) = tool {
            line_light::separator(ui);
            ui.colored_label(theme::Palette::of_ui(ui).warning, tool)
                .hint(
                    "The current tool. Esc ends a MIDI learn or a key map wait. \
                 B ends Draw, Ctrl+Shift+E ends the step input.",
                );
        }
        if let Some(note) = &self.status_note {
            let error = self.log.last().map(|last| &last.notice);
            status_note(
                ui,
                note,
                error.filter(|last| last.kind == NoticeKind::Error),
            );
            return;
        }
        if let Some(text) = selection_text(controller, self.editor.clip(), self.selected_channel())
        {
            line_light::separator(ui);
            ui.add(Label::new(text).truncate());
        }
        if let Some(last) = self.log.last() {
            line_light::separator(ui);
            ui.add(Label::new(notice_text(&last.notice, &theme::Palette::of_ui(ui))).truncate());
        }
    }

    /// Show the place that gets the edit keys, and the clipboard.
    fn edit_key_texts(&self, ui: &mut Ui, controller: &Controller) {
        let owner = self.edit_key_owner(ui.ctx());
        line_light::separator(ui);
        ui.label(format!("Edit keys: {owner}")).hint(
            "The place that gets Delete, Ctrl+C, Ctrl+V and Ctrl+D. A click in a view, \
             the clip editor or the device panel gives the keys to it. Esc leaves a text field.",
        );
        if let Some(clipboard) = controller.clipboard_text() {
            line_light::separator(ui);
            ui.label(format!("Clipboard: {clipboard}")).hint(
                "The copied clips and the copied device. Ctrl+V pastes the clips at the \
                 insert marker of the Arrangement view, or the device into the selected \
                 device chain.",
            );
        }
    }

    /// Show the buttons of the status bar, from the right to the left.
    fn status_buttons(&mut self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        if ui
            .button("Help")
            .hint(keys_of(Shortcut::Help.into()))
            .clicked()
        {
            self.help.open = !self.help.open;
        }
        if ui
            .button("Settings")
            .hint(keys_of(Shortcut::Settings.into()))
            .clicked()
        {
            self.settings.toggle(controller);
        }
        self.agents.status(ui);
        if ui.button("Messages").clicked() {
            self.windows.messages = !self.windows.messages;
        }
        let show_info = self.settings.saved().show_info;
        if ui
            .selectable_label(show_info, "Info")
            .hint("Show or hide the info view (F2)")
            .clicked()
        {
            self.update_settings(move |s| s.show_info = !show_info);
        }
        let history = ui
            .selectable_label(self.windows.history, "History")
            .hint("The undo history: go back to an earlier state (Ctrl+H). Right-click: a MIDI button or a \
                 key for Undo");
        program_buttons::menu(&history, controller, &[ProgramButton::Undo], actions);
        if history.clicked() {
            self.windows.history = !self.windows.history;
        }
        let mapping =
            controller.learn_waiting().is_some() || controller.key_learn_waiting().is_some();
        let label = if mapping { "Mappings …" } else { "Mappings" };
        if ui
            .selectable_label(self.windows.mappings, label)
            .hint("All MIDI connections and key mappings (Ctrl+Shift+M)")
            .clicked()
        {
            self.windows.mappings = !self.windows.mappings;
        }
        if ui
            .button("Commands")
            .hint("Find and run any command (Ctrl+Shift+P)")
            .clicked()
        {
            self.palette.toggle();
        }
    }
}

/// Show the audio device, or the error that there is none.
fn device_text(ui: &mut Ui, controller: &Controller) {
    match controller.device_info() {
        Some(device) => {
            // One short text: the rest is in the hover, so the bar has room.
            let block = device
                .block_size
                .map_or_else(|| "driver block size".to_owned(), |f| format!("{f} frames"));
            ui.label(audio_text(device.sample_rate, device.block_size))
                .hint_with(|| {
                    format!(
                        "Audio output: {} ({}) · {} Hz · {block} · {} · {} ch",
                        device.name, device.id, device.sample_rate, device.format, device.channels
                    )
                });
        }
        None => {
            ui.colored_label(
                theme::Palette::of_ui(ui).error,
                "No audio output. Sounder tries again.",
            );
        }
    }
}

/// Show the load of the engine.
fn load_text(ui: &mut Ui, controller: &Controller) {
    let load = controller.cpu_load();
    let threads = controller.threads();
    let text = load.status_text(threads);
    let color = engine_load::level_color(ui, load.level(Instant::now()), ui.visuals().text_color());
    // A cell of the longest load text: the status texts after it stay in place.
    let widest = if threads == 0 {
        "CPU 100 %".to_owned()
    } else {
        format!("CPU 100 % · workers {threads} × 100 %")
    };
    let label = sounder_ui::cell::fixed_label(ui, &text, &widest, color);
    label.hint_with(|| {
        format!(
            "The engine processing time as a part of the audio time: {} on \
         the audio thread, peak {}. Each worker thread: {} of the audio time. \
         The workers are idle while the audio thread can do the work alone. \
         At 100 % on the audio thread the output has gaps.",
            percent(load.average),
            percent(load.peak),
            percent(load.workers)
        )
    });
}

/// Show the files that load and the tracks that render into audio.
fn file_work_texts(ui: &mut Ui, controller: &Controller) {
    let pending = controller.pending_imports();
    if pending > 0 {
        line_light::separator(ui);
        status_spinner(ui);
        ui.label(format!("Loading {pending} file(s)…"));
    }
    if let Some(progress) = controller.render_progress() {
        line_light::separator(ui);
        status_spinner(ui);
        ui.label(format!(
            "{} tracks: {} of {} done, {} at a time",
            progress.verb, progress.done, progress.total, progress.running
        ))
        .hint(
            "Sounder renders the tracks into audio, more than one at a time. Each \
             render plays only the track and the tracks that feed it. You can play \
             and edit meanwhile.",
        );
    }
}

/// Show the warp renders, the export and the plugin scan.
fn engine_work_texts(ui: &mut Ui, controller: &Controller) {
    let renders = controller.warp_renders_pending();
    if renders > 0 {
        line_light::separator(ui);
        status_spinner(ui);
        let playing = controller.warp_renders_playing();
        let text = if playing > 0 && playing < renders {
            format!("Render… {playing} playing, {} more", renders - playing)
        } else {
            format!("Render… {renders}")
        };
        ui.label(text).hint(
            "Sounder renders warped clips for the new tempo or settings, the clips \
             that play first. Until a render is ready, the clip stretches its old \
             render: it stays on the grid and keeps its pitch.",
        );
    }
    if let Some(progress) = controller.export_progress() {
        line_light::separator(ui);
        status_spinner(ui);
        let text = format!("Export {:.0} %", progress * 100.0);
        sounder_ui::cell::fixed_label(ui, &text, "Export 100 %", ui.visuals().text_color());
    }
    if controller.plugin_scan_running() {
        line_light::separator(ui);
        status_spinner(ui);
        ui.label(plugin_scan_text(controller.plugin_scan_progress()))
            .hint(
                "Sounder scans the plugin folders in the background. Each plugin file \
                 loads in its own process. A plugin of the project that is not in the \
                 last scan loads when the scan ends.",
            );
    }
}

/// Give the plugin scan text of the status bar, for example "Plugins: 12 of 50 scanned".
fn plugin_scan_text(progress: Option<&crate::controller::ScanState>) -> String {
    progress.map_or_else(
        || "Plugins: finding the files…".to_owned(),
        |p| format!("Plugins: {} of {} scanned", p.done, p.total),
    )
}

/// Give the short audio text of the status bar, for example "48 kHz · 240".
pub(super) fn audio_text(sample_rate: u32, block_size: Option<u32>) -> String {
    let rate = f64::from(sample_rate) / 1000.0;
    let rate = if rate.fract() == 0.0 {
        format!("{rate:.0} kHz")
    } else {
        format!("{rate:.1} kHz")
    };
    match block_size {
        Some(frames) => format!("{rate} · {frames}"),
        None => rate,
    }
}

/// Show the text `note` at the end of the status bar. The last message stays beside
/// it if it is an `error`.
///
/// The first sentence always shows: in a narrow window it covers the end of the
/// texts before it, and moves nothing.
fn status_note(ui: &mut Ui, note: &StatusNote, error: Option<&Notice>) {
    let palette = theme::Palette::of_ui(ui);
    let color = if note.warns {
        palette.warning
    } else {
        palette.text
    };
    let first = note
        .text
        .find(". ")
        .map_or(note.text.as_str(), |end| &note.text[..=end]);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let first = ui.painter().layout_no_wrap(first.to_owned(), font, color);
    // The line before the text and the mark of a cut text.
    let first = first.size().x + 36.0;
    let error_room = if error.is_some() {
        ERROR_NOTE_WIDTH
    } else {
        0.0
    };
    let bar = ui.max_rect();
    let free = ui.cursor().left();
    let left = free.min(bar.right() - first - error_room).max(bar.left());
    let place = bar.with_min_x(left);
    if left < free {
        // The covered texts get no clicks.
        ui.interact(place, egui::Id::unique("status note"), egui::Sense::click());
        ui.painter()
            .rect_filled(place, 0.0, ui.visuals().panel_fill);
    }
    let builder = egui::UiBuilder::new().max_rect(place).layout(*ui.layout());
    let mut ui = ui.new_child(builder);
    line_light::separator(&mut ui);
    let text = Label::new(RichText::new(&note.text).color(color)).truncate();
    ui.scope(|ui| {
        if error.is_some() {
            ui.set_max_width((place.width() / 2.0).max(first));
        }
        ui.add(text);
    });
    if let Some(error) = error {
        line_light::separator(&mut ui);
        ui.add(Label::new(notice_text(error, &palette)).truncate());
    }
    let left = note.until - ui.input(|input| input.time);
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(left.max(0.0)));
}

/// Show a spinner that turns at the frame rate of the window. The spinner
/// of egui asks for a new frame at once, so it draws as many frames as the
/// screen can show.
pub(in crate::gui) fn status_spinner(ui: &mut Ui) {
    let size = ui.style().spacing.interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::new(egui::Role::ProgressIndicator));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let radius = rect.height().min(rect.width()) * 0.5 - 2.0;
    let points = (radius.round() as u32).clamp(8, 128);
    let time = ui.input(|input| input.time);
    let start = time * std::f64::consts::TAU;
    let end = start + 240_f64.to_radians() * time.sin();
    let line: Vec<egui::Pos2> = (0..points)
        .map(|i| {
            let angle = egui::lerp(start..=end, f64::from(i) / f64::from(points));
            let (sin, cos) = angle.sin_cos();
            rect.center() + radius * egui::Vec2::new(cos as f32, sin as f32)
        })
        .collect();
    ui.painter().add(egui::Shape::line(
        line,
        egui::Stroke::new(3.0, ui.visuals().strong_text_color()),
    ));
}

/// Give the text of the computer keyboard in the status bar, for example
/// `Keys: C3 · vel 100 → 12 Lead`, with "Keys in scale" `Keys: A minor · C3 · …`.
/// `target` is the track that the keys play.
pub(super) fn keys_text(keyboard: &ComputerKeyboard, target: Option<&str>) -> String {
    if !keyboard.enabled {
        return "Keys: off".to_owned();
    }
    let scale = keyboard.scale.map(|scale| format!("{} · ", scale.name()));
    let scale = scale.unwrap_or_default();
    let target = target.unwrap_or("no track (click a MIDI track)");
    let (octave, velocity) = (keyboard.octave(), keyboard.velocity());
    format!("Keys: {scale}C{octave} · vel {velocity} → {target}")
}

/// Give the selected object for the status bar: "Clip: Chords · 4 bars", or
/// "Track: Bass" without a clip in the editor. `None` without a selection.
pub(super) fn selection_text(
    controller: &Controller,
    clip: Option<ClipRef>,
    channel: Option<ChannelTarget>,
) -> Option<String> {
    if let Some(clip) = clip
        && let Some(name) = controller.clip_name(clip)
    {
        let ticks_per_bar = f64::from(controller.settings().time_signature.ticks_per_bar());
        return Some(match controller.midi_clip(clip) {
            Some((_, midi)) => {
                let bars = midi.length() / ticks_per_bar;
                let unit = if (bars - 1.0).abs() < 1e-9 {
                    "bar"
                } else {
                    "bars"
                };
                format!("Clip: {name} · {} {unit}", trim_number(bars))
            }
            None => format!("Clip: {name}"),
        });
    }
    let project = controller.project();
    Some(match channel? {
        ChannelTarget::Track(id) => format!("Track: {}", project.track(id)?.name),
        ChannelTarget::Return(id) => format!("Return: {}", project.return_track(id)?.name),
        ChannelTarget::Master => "Master".to_owned(),
    })
}

/// Give a number with at most two decimals and no trailing zeros, for example "4" or "1.5".
pub(super) fn trim_number(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}
