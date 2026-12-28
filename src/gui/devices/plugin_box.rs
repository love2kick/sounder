//! The parts of the box of a plugin: the menu of the plugins, the state and the presets.

use eframe::egui::{RichText, Ui};
use sounder_model::PluginFormat;
use sounder_plugin::{Owner, PluginStatus};

use crate::controller::Controller;
use crate::gui::actions::{Action, AskNameAction, DialogAction, PluginAction, ShowAction};
use crate::gui::info::Hint;
use crate::gui::menus;

/// Show the plugins of the catalog (effects, or `instruments`) as menu buttons, and a rescan button.
///
/// Only plugins whose name or vendor contains `filter` show. A click adds the
/// action that `action` makes from the plugin ID.
pub fn plugin_menu(
    ui: &mut Ui,
    controller: &Controller,
    instruments: bool,
    filter: &str,
    action: impl Fn(String) -> Action,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new("Plugins").weak());
    let catalog = controller.plugin_catalog();
    let plugins: Vec<_> = if instruments {
        catalog.instruments().collect()
    } else {
        catalog.effects().collect()
    };
    let plugins: Vec<_> = plugins
        .into_iter()
        .filter(|p| menus::matches(filter, &p.name) || menus::matches(filter, &p.vendor))
        .collect();
    if plugins.is_empty() {
        ui.weak("No plugins found.");
    }
    for plugin in plugins {
        let button = ui.button(&plugin.name).hint_with(|| {
            format!(
                "{} {}\n{}",
                plugin.vendor,
                plugin.version,
                plugin.path.display()
            )
        });
        if button.clicked() {
            actions.push(action(plugin.id.clone()));
            ui.close();
        }
    }
    ui.separator();
    let progress = controller
        .plugin_scan_progress()
        .map(|p| format!("Scanning… {} of {}", p.done + 1, p.total));
    let text = match (controller.plugin_scan_running(), &progress) {
        (true, Some(progress)) => progress.as_str(),
        (true, None) => "Scanning…",
        (false, _) => "Rescan plugins",
    };
    if ui
        .add_enabled(
            !controller.plugin_scan_running(),
            eframe::egui::Button::new(text),
        )
        .why("A plugin scan runs. Wait for it to end")
        .hint("Search the CLAP and VST3 folders again. Settings → Plugins lists the files that failed.")
        .clicked()
    {
        actions.push(PluginAction::Rescan.into());
    }
}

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
        .add(eframe::egui::Button::new("Open window").selected(open))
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
    let crashes = controller.plugin_crashes(owner);
    if crashes > 0 {
        ui.colored_label(ui.visuals().warn_fg_color, format!("⚠ {crashes}"))
            .hint_with(|| {
                format!(
                    "The plugin process stopped {crashes} {} since Sounder started.",
                    if crashes == 1 { "time" } else { "times" }
                )
            });
    }
    match controller.plugin_status(owner) {
        Some(PluginStatus::Missing(_)) if controller.plugin_scan_running() => {
            ui.weak("waiting for the scan").hint(
                "The plugin is not in the last plugin scan. It loads when the running scan \
                 finds it. The project keeps the plugin state.",
            );
        }
        Some(PluginStatus::Missing(reason)) => {
            ui.colored_label(ui.visuals().error_fg_color, "missing")
                .hint_with(|| format!(
                    "{reason}\nThe project keeps the plugin state. Install the plugin, or add its folder in Settings → Plugins."
                ));
        }
        Some(PluginStatus::Crashed(reason)) => {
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
        Some(PluginStatus::Running) => {
            if let Some(dropouts) = controller.plugin_dropouts(owner) {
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
            if !crate::gui::synth_header::has_header(controller, owner) {
                preset_bar(ui, controller, owner, actions);
            }
        }
        None => {}
    }
}

/// Show the preset menu of a device (a running plugin or a built-in device),
/// the previous and next buttons and "Save".
pub fn preset_bar(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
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
    if ui.small_button("◀").hint("Previous preset").clicked() {
        actions.push(PluginAction::StepPreset(owner, -1).into());
    }
    if ui.small_button("▶").hint("Next preset").clicked() {
        actions.push(PluginAction::StepPreset(owner, 1).into());
    }
    if ui
        .small_button("Save…")
        .hint("Save the state of the device as a user preset")
        .clicked()
    {
        actions.push(AskNameAction::Preset(owner).into());
    }
    if controller
        .plugin_ref(owner)
        .is_some_and(|p| p.format == PluginFormat::Vst3)
    {
        if ui
            .small_button("Load .vstpreset…")
            .hint("Load a VST3 preset file into the plugin (one undo step)")
            .clicked()
        {
            actions.push(DialogAction::VstPreset(owner, false).into());
        }
        if ui
            .small_button("Save .vstpreset…")
            .hint("Save the state of the plugin as a VST3 preset file")
            .clicked()
        {
            actions.push(DialogAction::VstPreset(owner, true).into());
        }
    }
    if controller.is_fm6(owner) {
        if ui
            .small_button("Import .syx…")
            .hint("Import a SysEx voice or a bank of 32 voices as user presets")
            .clicked()
        {
            actions.push(DialogAction::Sysex(owner, false).into());
        }
        if ui
            .small_button("Export .syx…")
            .hint("Save the current voice as a SysEx file")
            .clicked()
        {
            actions.push(DialogAction::Sysex(owner, true).into());
        }
    }
}
