//! The parts of the title bar of a plugin: the window button, the state and the presets.

use eframe::egui::{Button, RichText, Ui};
use sounder_model::{PluginFormat, PluginRef};
use sounder_plugin::{Owner, PluginStatus};

use crate::controller::Controller;
use crate::gui::actions::{Action, AskNameAction, DialogAction, PluginAction, ShowAction};
use crate::gui::info::Hint;
use crate::gui::synth_header;

/// The parameter count from which a plugin box offers the "Parameters…" window.
const PARAMS_WINDOW_MIN: usize = 64;

/// The hint of a control that opens the window of a plugin. `open`: the window is open now.
pub fn window_hint(open: bool) -> &'static str {
    if open {
        "The window of the plugin is open. Click to bring it to the front"
    } else {
        "Open the window of the plugin with its own controls"
    }
}

/// Show the button "Open window" for a running plugin that has its own window.
/// While the window is open, the button is lit.
pub fn window_button(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    if !controller.plugin_can_open_window(owner) {
        return;
    }
    let open = controller.plugin_window_open(owner);
    if ui
        .add(Button::new("Open window").selected(open))
        .hint(window_hint(open))
        .clicked()
    {
        actions.push(PluginAction::OpenWindow(owner).into());
    }
}

/// Show the state of a plugin: the window button, "missing" or "crashed" with
/// the reason, or the process mark.
pub fn plugin_status(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    window_button(ui, controller, owner, actions);
    if let Some(plugin) = controller.plugin_ref(owner) {
        format_badge(ui, plugin, owner, actions);
    }
    crash_count(ui, controller.plugin_crashes(owner));
    match controller.plugin_status(owner) {
        Some(PluginStatus::Missing(_)) if controller.plugin_scan_running() => {
            ui.weak("waiting for the scan").hint(
                "The plugin is not in the last plugin scan. It loads when the running scan \
                 finds it. The project keeps the plugin state.",
            );
        }
        Some(PluginStatus::Missing(reason)) => {
            ui.colored_label(ui.visuals().error_fg_color, "missing")
                .hint_with(|| {
                    format!(
                        "{reason}\nThe project keeps the plugin state. Install the plugin, or \
                         add its folder in Settings → Plugins."
                    )
                });
        }
        Some(PluginStatus::Crashed(reason)) => crashed(ui, owner, &reason, actions),
        Some(PluginStatus::Running) => {
            if let Some(dropouts) = controller.plugin_dropouts(owner) {
                process_mark(ui, dropouts);
            }
            if !synth_header::has_header(controller, owner) {
                preset_bar(ui, controller, owner, actions);
            }
        }
        None => {}
    }
}

/// Show the format of a plugin, and the button of the parameter window for many parameters.
fn format_badge(ui: &mut Ui, plugin: &PluginRef, owner: Owner, actions: &mut Vec<Action>) {
    let (badge, hint) = match plugin.format {
        PluginFormat::Clap => ("CLAP", "A CLAP plugin"),
        PluginFormat::Vst3 => ("VST3", "A VST3 plugin"),
    };
    ui.label(RichText::new(badge).small().weak()).hint(hint);
    if plugin.params.len() > PARAMS_WINDOW_MIN
        && ui
            .small_button("Parameters…")
            .hint("Show all parameters with a search field")
            .clicked()
    {
        actions.push(ShowAction::PluginParams(owner).into());
    }
}

/// Show how many times the process of a plugin stopped, if it did.
fn crash_count(ui: &mut Ui, crashes: u32) {
    if crashes > 0 {
        ui.colored_label(ui.visuals().warn_fg_color, format!("⚠ {crashes}"))
            .hint_with(|| {
                format!(
                    "The plugin process stopped {crashes} {} since Sounder started.",
                    if crashes == 1 { "time" } else { "times" }
                )
            });
    }
}

/// Show the reason of a crash and the two buttons that start the plugin again.
fn crashed(ui: &mut Ui, owner: Owner, reason: &str, actions: &mut Vec<Action>) {
    ui.colored_label(ui.visuals().error_fg_color, "crashed")
        .hint_with(|| format!("{reason}\nThe project keeps the last state of the plugin."));
    if ui
        .button("Restart")
        .hint("Start the plugin process again with the last state")
        .clicked()
    {
        actions.push(PluginAction::Restart(owner).into());
    }
    if ui
        .button("Restart with defaults")
        .hint(
            "Start the plugin again with the default values and without its state. \
             Use this when the last values crash the plugin again.",
        )
        .clicked()
    {
        actions.push(PluginAction::RestartDefaults(owner).into());
    }
}

/// Show that a plugin runs in its own process, and its late blocks.
fn process_mark(ui: &mut Ui, dropouts: u64) {
    let text = if dropouts == 0 {
        "own process".to_owned()
    } else {
        format!("own process · {dropouts} dropouts")
    };
    ui.weak(text).hint(
        "The plugin runs in its own process: a crash does not stop Sounder. \
         A dropout is a block that came too late.",
    );
}

/// Show the preset menu of a device (a running plugin or a built-in device),
/// the previous and next buttons, "Save" and the buttons of the preset files.
pub fn preset_bar(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
    preset_menu(ui, controller, owner, actions);
    action_button(
        ui,
        "◀",
        "Previous preset",
        PluginAction::StepPreset(owner, -1),
        actions,
    );
    action_button(
        ui,
        "▶",
        "Next preset",
        PluginAction::StepPreset(owner, 1),
        actions,
    );
    action_button(
        ui,
        "Save…",
        "Save the state of the device as a user preset",
        AskNameAction::Preset(owner),
        actions,
    );
    let plugin = controller.plugin_ref(owner);
    if plugin.is_some_and(|p| p.format == PluginFormat::Vst3) {
        action_button(
            ui,
            "Load .vstpreset…",
            "Load a VST3 preset file into the plugin (one undo step)",
            DialogAction::VstPreset(owner, false),
            actions,
        );
        action_button(
            ui,
            "Save .vstpreset…",
            "Save the state of the plugin as a VST3 preset file",
            DialogAction::VstPreset(owner, true),
            actions,
        );
    }
    if controller.is_fm6(owner) {
        action_button(
            ui,
            "Import .syx…",
            "Import a SysEx voice or a bank of 32 voices as user presets",
            DialogAction::Sysex(owner, false),
            actions,
        );
        action_button(
            ui,
            "Export .syx…",
            "Save the current voice as a SysEx file",
            DialogAction::Sysex(owner, true),
            actions,
        );
    }
}

/// Show a small button with a hint. A click adds `action`.
fn action_button(
    ui: &mut Ui,
    text: &str,
    hint: &str,
    action: impl Into<Action>,
    actions: &mut Vec<Action>,
) {
    if ui.small_button(text).hint(hint).clicked() {
        actions.push(action.into());
    }
}

/// Show the menu of the presets of a device: the factory presets, then the ones of the user.
fn preset_menu(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
    let current = controller.preset_name(owner).unwrap_or("Presets");
    ui.menu_button(current, |ui| {
        let list = controller.presets(owner);
        if list.is_empty() {
            ui.weak("No presets");
        }
        let mut user = false;
        for entry in list {
            if !entry.factory && !user {
                ui.separator();
                user = true;
            }
            if ui.button(&entry.name).clicked() {
                actions.push(PluginAction::LoadPreset(owner, entry.path).into());
                ui.close();
            }
        }
    })
    .response
    .hint("Load a preset of the device");
}
