//! Window tests: the real Sounder window in `egui_kittest`, without an audio
//! device and without a display.
//!
//! A test makes the window with [`window`], then clicks, drags and presses
//! keys like a person, and reads the result from the controller, the window
//! state or the AccessKit tree (widgets by their label). Nothing is written to
//! the home folder: the settings have no file, the autosave is off, and the
//! demo project opens as a template. The browser reads the user presets.
//!
//! Run them with `cargo test window_tests`.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Key};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sounder_engine::{ChannelTarget, DeviceId, InstrumentKind, TrackId};
use sounder_model::{AutomationTarget, ClipId};
use sounder_modkit::Source;

use super::app::{DialogTarget, WHATS_NEW, WHATS_NEW_SHORT, whats_new_title, window_id};
use super::sound_chooser::SoundGoal;
use super::*;
use crate::controller::{
    ArrangePlace, ClipRef, NewTrack, NotePlace, Notice, NoticeKind, Place, TrySound, TryView,
    offline_controller,
};
use crate::mcp::{Answer, Call};
use crate::settings::{DetailTab, LightMode, Theme, ViewTab};

mod add_instrument;
mod again;
mod agent_limits;
mod agent_tools;
mod arrangement_clips;
mod arrangement_input;
mod arrangement_view;
mod ask_agent;
mod automation;
mod automation_chooser;
mod automation_lanes;
mod browser_input;
mod browser_panel;
mod browser_sort;
mod browser_walk;
mod candidates;
mod cells;
mod chain_patch;
mod clip_edge;
mod clip_envelope;
mod clip_repeat;
mod compare;
mod compressor_panel;
mod convolution_panel;
mod delay_panel;
mod device_panel;
mod distortion_panel;
mod drag_ends;
mod draw_lanes;
mod drum_header;
mod edge_scroll;
mod edge_scroll_notes;
mod edit_sound;
mod eq_panel;
mod file_drops;
mod filter_delay_panel;
mod filter_panel;
mod grain_panel;
mod grid_play;
mod groups;
mod input_order;
mod keys_scale;
mod knob_wheel;
mod layout_rules;
mod level_panel;
mod lfo_panel;
mod line_light;
mod lines;
mod mdrc;
mod mdrc_large;
mod mdrc_pages;
mod menu_keys;
mod midi_learn;
mod midi_panel;
mod midi_ports;
mod mixer;
mod mixer_input;
mod mixer_strips;
mod mixer_width;
mod mod_menus;
mod mod_page_input;
mod mod_routes;
mod modulator_control;
mod modulator_panel;
mod monitor;
mod multiband_panel;
mod names;
mod notes;
mod notes_editor;
mod notes_input;
mod overload;
mod packing;
mod pad_editor;
mod pad_handles;
mod pad_lights;
mod pad_mutes;
mod pad_names;
mod panel_sizes;
mod patch_graph;
mod patch_menus;
mod patch_zoom;
mod pause;
mod pictures;
#[cfg(windows)]
mod plugin_real_window;
#[cfg(any(target_os = "linux", windows))]
mod plugin_windows;
mod program_buttons;
mod record_target;
mod redux_panel;
mod repairs;
mod repeat_panel;
mod reverb_panel;
mod sample_drops;
mod saturator_panel;
mod sections_tempo;
mod session_grid;
mod session_input;
mod session_record;
mod settings_tabs;
mod shaper_panel;
mod shapers;
mod shortcut_sheet;
mod snap;
mod space;
#[cfg(target_os = "linux")]
mod spikes;
mod start_files;
mod step_input;
mod support;
mod synth_pictures;
mod synth_plugins;
mod synth_support;
mod synth_times;
mod system_events;
mod tabs_views;
mod tool_panels;
mod transport_bar;
mod try_sample;
mod try_sound;
mod updates;
mod value_texts;
mod versions;
mod vocoder_panel;
mod warp_quality;
mod wave_pages;
mod workflow;
mod zone_drag;

use support::*;
use synth_support::*;
