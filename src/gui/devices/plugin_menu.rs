//! The menu of the plugins of the catalog.

use eframe::egui::{Button, RichText, Ui};

use crate::controller::Controller;
use crate::gui::actions::{Action, PluginAction};
use crate::gui::info::Hint;
use crate::gui::{menus, ui_driver};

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
    // Agents cannot start a plugin scan, as in the console.
    ui_driver::person_only(ui, |ui| rescan_button(ui, controller, actions));
}

/// Show the button that searches the plugin folders again, or the progress of the scan.
fn rescan_button(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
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
            Button::new(text),
        )
        .why("A plugin scan runs. Wait for it to end")
        .hint("Search the CLAP and VST3 folders again. Settings → Plugins lists the files that failed.")
        .clicked()
    {
        actions.push(PluginAction::Rescan.into());
    }
}
