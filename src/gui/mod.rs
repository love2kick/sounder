//! The window interface (`eframe` and `egui`).
//!
//! At each frame, the window:
//!
//! 1. Calls [`Controller::tick`]: reads the engine status, finished imports and
//!    device events. This never waits for the audio thread.
//! 2. Updates the meter displays.
//! 3. Shows the views: the transport bar, the view tab bar (see [`tabs`]),
//!    the Session view, the Arrangement view, the mixer or the content of
//!    another tab, and the detail area at the bottom with two tabs: the
//!    device panel (instrument and effects) of the selected channel and the
//!    clip editor of the selected clip. A wide window can show both side by
//!    side. The views give a list of [`Action`] values. The computer keyboard
//!    gives note actions.
//! 4. Applies the actions to the controller.
//! 5. Asks for the next frame: at 60 frames per second when something moves.
//!
//! The module [`app`] has the state of the window and the list of these steps.

mod actions;
mod again;
mod agents;
mod analyzer_panel;
mod app;
mod arrangement;
mod audio_panel;
mod automation_chooser;
mod browser;
mod chain_patch;
mod chooser;
mod clip_editor;
mod commands;
mod compressor_panel;
mod control_lane;
mod convolution_panel;
mod curves;
mod delay_panel;
mod detail;
mod device_panels;
mod devices;
mod distortion_panel;
mod dnd;
mod drawn_points;
mod drawn_steps;
mod drums;
mod edge_scroll;
mod engine_load;
mod envelope;
mod eq_panel;
mod file;
mod filter_delay_panel;
mod filter_panel;
mod fm_envelopes;
mod fm_routing;
mod fonts;
mod frame_stats;
mod grain_panel;
mod groups;
mod hardware;
mod help;
mod history_picture;
mod info;
mod instrument;
mod keyboard;
mod knob_link;
mod knob_routes;
mod large_view;
#[cfg(test)]
mod layout_lint;
mod layouts;
mod learn;
mod level_panel;
mod lfo_panel;
mod lfo_picture;
mod line_light;
mod loudness_panel;
mod main_loop;
mod mdrc_panel;
mod menus;
mod messages;
mod midi;
mod midi_panel;
mod midi_ports;
mod mixer;
mod mod_card;
mod mod_colors;
mod mod_connect;
mod mod_kit;
mod mod_page;
mod mod_steps;
mod modulator_panel;
mod modulators;
mod monitor;
mod multiband_panel;
mod notes;
mod open_event;
mod pack_window;
mod palette;
mod panel_parts;
mod panel_window;
mod params;
mod patch_editor;
mod patch_panel;
mod patch_samples;
mod patch_window;
mod picture;
mod plugin_params;
mod point_editor;
mod program_buttons;
mod project_view;
mod racks;
mod redux_panel;
mod repeat_panel;
mod reverb_panel;
mod route_page;
mod routing;
mod saturator_panel;
mod scope_choice;
mod screenshot;
mod session;
mod settings;
mod shape_picture;
mod shaper_panel;
mod shortcut_sheet;
mod shortcuts;
mod sketch_filter;
mod sound_chooser;
mod source_rail;
mod step_sequencer;
mod synth_displays;
mod synth_header;
mod synth_hero;
mod synth_layouts;
mod synth_panel;
mod synth_skin;
mod synth_ui;
mod synth_view;
mod synth_voices;
mod synth_window;
mod table_buttons;
mod tabs;
mod text;
mod theme;
mod time_axis;
mod time_grid;
mod tools;
mod track_controls;
mod track_name;
mod transfer_picture;
mod transport;
mod tuner_panel;
mod ui_driver;
mod updates;
mod utility_panel;
mod versions;
mod vocoder_panel;
mod wake_watch;
mod warp_view;
mod wave_editor;
mod window_state;
#[cfg(test)]
mod window_tests;
mod work;
mod zone_waves;
mod zones_page;

use std::path::PathBuf;

use app::SounderApp;
use app::{
    MAX_PANEL_PART, Toast, ToastUndo, View, first_clip, hold_tab_keys, key_events, status_spinner,
    window_size_from_env,
};
use settings::SettingsUi;
use text::{button_width, label_font, label_mono, small_font, small_mono};

use crate::controller::Controller;

/// Open the window and run it until the user closes it.
///
/// `saved` are the settings of the settings file at `settings_path`. The
/// Settings window changes them. `online` tells if the window can check for a new version.
///
/// # Errors
///
/// Gives an error if the window cannot open, for example without a display.
pub fn run(
    controller: Controller,
    saved: crate::settings::Settings,
    settings_path: Option<PathBuf>,
    online: bool,
) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: window_state::main_builder(saved.window.as_ref(), window_size_from_env()),
        ..Default::default()
    };
    let settings = SettingsUi::new(saved, settings_path);
    main_loop::run(options, move |context| {
        settings::apply_look(&context.egui_ctx, settings.saved());
        fonts::add_symbol_font(&context.egui_ctx);
        settings::apply_interface(&context.egui_ctx, settings.saved());
        let ctx = context.egui_ctx.clone();
        crate::stop_watch::start(move || ctx.request_repaint());
        let mut app = SounderApp::new(controller, settings);
        app.updates = updates::UpdatesUi::for_run(online);
        app
    })
    .map_err(|error| anyhow::anyhow!("cannot open the window: {error}. Try `--console`."))
}
