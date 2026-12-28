//! Text views of the plugins and the MIDI ports.

use sounder_model::PluginFormat;

use crate::controller::{Controller, midi_inputs, midi_outputs};

/// Show the plugin folders of each format with the number of their plugins.
pub fn print_plugin_folders(controller: &Controller) {
    for format in [PluginFormat::Vst3, PluginFormat::Clap] {
        say!("{} folders:", format.label());
        for line in controller.plugin_folder_lines(format) {
            let kind = if line.standard { " (standard)" } else { "" };
            say!("  {}{kind}: {}", line.path.display(), line.state_text());
            for text in line.warnings() {
                say!("     {text}");
            }
        }
    }
    say!("Settings → Plugins in the window changes the folders.");
}

/// Show the known plugins with their numbers, and the files that the scan could not read.
pub fn print_plugins(catalog: &sounder_plugin::Catalog) {
    if catalog.plugins().is_empty() {
        say!(
            "No plugins found. Type `pluginfolders` to see the folders, put plugins there and type `rescan`."
        );
    }
    for (index, plugin) in catalog.plugins().iter().enumerate() {
        let kind = if plugin.is_instrument() {
            "instrument"
        } else {
            "effect"
        };
        say!(
            "{:>3}  {}  ({} {kind}, {} {})  {}",
            index + 1,
            plugin.name,
            plugin.format.label(),
            plugin.vendor,
            plugin.version,
            plugin.id
        );
    }
    for error in catalog.errors() {
        say!(
            "     not loaded: {} ({})",
            error.path.display(),
            error.message
        );
    }
}

/// Show the MIDI ports with their numbers, and the open ports.
pub fn print_midi_ports(controller: &Controller) -> Result<(), String> {
    let inputs = midi_inputs()?;
    let outputs = midi_outputs()?;
    say!("MIDI inputs:");
    for (index, port) in inputs.iter().enumerate() {
        say!("{:>3}  {}", index + 1, port.label());
    }
    say!("MIDI outputs:");
    for (index, port) in outputs.iter().enumerate() {
        say!("{:>3}  {}", index + 1, port.label());
    }
    let names = |ports: Vec<sounder_io::midi::MidiPort>| {
        let names: Vec<String> = ports.into_iter().map(|p| p.name).collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    say!(
        "Open inputs: {}. Open outputs: {}.",
        names(controller.midi_input_ports()),
        names(controller.midi_output_ports()),
    );
    if !controller.clock_outputs().is_empty() {
        say!("MIDI clock to: {}.", controller.clock_outputs().join(", "));
    }
    if let Some(port) = controller.clock_follow() {
        say!("Follows the MIDI clock of: {port}.");
    }
    Ok(())
}
