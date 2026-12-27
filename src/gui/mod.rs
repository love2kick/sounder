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

mod actions;
mod again;
mod agents;
mod analyzer_panel;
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
mod large_view;
#[cfg(test)]
mod layout_lint;
mod layouts;
mod level_panel;
mod lfo_panel;
mod lfo_picture;
mod line_light;
mod loudness_panel;
mod main_loop;
mod menus;
mod messages;
mod midi;
mod midi_panel;
mod mixer;
mod mod_card;
mod mod_colors;
mod mod_kit;
mod mod_steps;
mod modulator_panel;
mod modulators;
mod monitor;
mod multiband_panel;
mod notes;
mod open_event;
mod palette;
mod panel_parts;
mod params;
mod patch_editor;
mod patch_panel;
mod patch_samples;
mod patch_window;
mod picture;
mod plugin_params;
mod point_editor;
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
mod shortcuts;
mod sketch_filter;
mod sound_chooser;
mod source_rail;
mod step_sequencer;
mod synth_header;
mod synth_hero;
mod synth_layouts;
mod synth_panel;
mod synth_skin;
mod synth_ui;
mod tabs;
mod theme;
mod time_grid;
mod tools;
mod track_controls;
mod track_name;
mod transfer_picture;
mod transport;
mod tuner_panel;
mod ui_driver;
mod utility_panel;
mod vocoder_panel;
mod wake_watch;
mod warp_view;
mod wave_editor;
mod window_state;
#[cfg(test)]
mod window_tests;
mod zone_waves;
mod zones_page;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Key, Label, LayerId, Layout, Order, RichText, Ui};
use messages::notice_text;
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::{ChannelTarget, DeviceId, Source, TrackId};
use sounder_model::{AutomationOwner, AutomationTarget, PROJECT_EXTENSION};
use sounder_ui::level::METER_MIN_DB;
use sounder_ui::wheel;

use crate::browser::BrowserItem;
use crate::browser::uses::Uses;
use crate::candidates::Candidates;
use crate::controller::{
    ArrangeError, ArrangePlace, ClipRef, Controller, GridPart, NewTrack, NotePlace, Notice,
    NoticeKind, Place, TrySound, TryView, bars_text, clips_word, percent,
};
use crate::project_io::{ExportContent, ExportRequest};
use crate::project_views::ProjectViews;
use crate::settings::{DetailTab, LightMode, SpaceStart, ViewTab, ZOOM_STEP};
use actions::{AUDIO_EXTENSIONS, Action, EditAction, RangeEdit};
use arrangement::ArrangementUi;
use clip_editor::ClipEditorUi;
use engine_load::EngineFix;
use file::{Answer, FileRequest, FileUi, MissingAnswer, Pending};
use info::Hint;
use keyboard::{ComputerKeyboard, KeyNote};
use midi::MidiPorts;
use mixer::{MeterDisplay, MixerUi};
use monitor::MonitorAction;
use patch_editor::ZoomRequest;
use session::SessionUi;
use settings::SettingsUi;
use shortcuts::Shortcut;
use sound_chooser::SoundGoal;

/// The frame time when something moves: 60 frames per second.
const ACTIVE_FRAME: Duration = Duration::from_millis(16);

/// The frame time when nothing moves: the controller checks the default
/// output device and the plugins. A note, a meter or a recording wakes the
/// window at once through the wake signal (see [`wake_watch`]).
const IDLE_FRAME: Duration = Duration::from_secs(2);

/// The seconds that a toast with a link to a clip or an error stays.
const TOAST_SECONDS: f64 = 8.0;

/// The seconds that the message after "Replace the arrangement" stays, with its "Undo".
const REPLACE_TOAST_SECONDS: f64 = 15.0;

/// The seconds after a click in which a message belongs to the clicked widget.
const ACTION_SECONDS: f64 = 0.5;

/// The seconds of the status bar text for an edit key that did nothing.
const KEY_NOTE_SECONDS: f64 = 2.0;

/// The seconds of the status bar text after an undo or a redo.
const UNDO_NOTE_SECONDS: f64 = 6.0;

/// The width of an error beside such a text in points, at least.
const ERROR_NOTE_WIDTH: f32 = 90.0;

/// The seconds of the red frame around the widget of an error.
const FLASH_SECONDS: f64 = 0.5;

/// The space between a toast and the edges of the view, in points.
const TOAST_MARGIN: f32 = 6.0;

/// The largest width of the text of a toast, in points.
const TOAST_WIDTH: f32 = 420.0;

/// The room for the buttons of a toast beside its text, in points.
const TOAST_BUTTONS: f32 = 90.0;

/// The seconds that a toast with information stays.
const INFO_TOAST_SECONDS: f64 = 4.0;

/// The time that "Note saved" shows, in seconds: the person goes on with the work.
const NOTE_TOAST_SECONDS: f64 = 2.0;

/// The "What's new" text: the first line names the version, each other line is one change.
const WHATS_NEW: &str = include_str!("whats_new.txt");

/// The lines of the "What's new" window before "More…".
const WHATS_NEW_SHORT: usize = 5;

/// The rise speed of the limiter display after a gain reduction, in dB for each second.
const LIMITER_RELEASE_DB_PER_SECOND: f32 = 20.0;

/// The default width of the browser in points.
const BROWSER_WIDTH: f32 = 260.0;

/// The smallest width of the browser in points.
const MIN_BROWSER_WIDTH: f32 = 180.0;

/// The largest height of the device panel as a part of the window height.
const MAX_PANEL_PART: f32 = 0.8;

/// Open the window and run it until the user closes it.
///
/// `saved` are the settings of the settings file at `settings_path`. The
/// Settings window changes them.
///
/// # Errors
///
/// Gives an error if the window cannot open, for example without a display.
pub fn run(
    controller: Controller,
    saved: crate::settings::Settings,
    settings_path: Option<PathBuf>,
) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: window_state::main_builder(saved.window.as_ref(), window_size_from_env()),
        ..Default::default()
    };
    let settings = SettingsUi::new(saved, settings_path);
    main_loop::run(options, |context| {
        settings::apply_look(&context.egui_ctx, settings.saved());
        fonts::add_symbol_fonts(&context.egui_ctx);
        settings::apply_interface(&context.egui_ctx, settings.saved());
        let ctx = context.egui_ctx.clone();
        crate::stop_watch::start(move || ctx.request_repaint());
        SounderApp::new(controller, settings)
    })
    .map_err(|error| anyhow::anyhow!("cannot open the window: {error}. Try `--console`."))
}

/// Read the start size of the window from `SOUNDER_WINDOW_SIZE`
/// (`<width>x<height>` in points, for example `1920x1080`), for reviews and
/// screenshots. Gives `None` without the variable or for a wrong value.
fn window_size_from_env() -> Option<[f32; 2]> {
    parse_window_size(&std::env::var("SOUNDER_WINDOW_SIZE").ok()?)
}

/// Read a window size `<width>x<height>`. Each side is 320 to 8000 points.
fn parse_window_size(text: &str) -> Option<[f32; 2]> {
    let (width, height) = text.trim().split_once(['x', 'X'])?;
    let side = |s: &str| {
        s.trim()
            .parse::<f32>()
            .ok()
            .filter(|v| (320.0..=8000.0).contains(v))
    };
    Some([side(width)?, side(height)?])
}

/// Give the width of a button with `text` in points.
fn button_width(ui: &Ui, text: &str, style: egui::TextStyle) -> f32 {
    let font = style.resolve(ui.style());
    let galley = (ui.painter()).layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    galley.size().x + 2.0 * ui.spacing().button_padding.x
}

/// Give the font of small painted labels: the size of the `Small` text
/// style, so that "Larger text" makes the labels larger too.
fn small_font(style: &egui::Style) -> egui::FontId {
    egui::TextStyle::Small.resolve(style)
}

/// Give the font of painted labels and values: one point larger than the
/// `Small` text style (10 points at the default text size).
fn label_font(style: &egui::Style) -> egui::FontId {
    egui::FontId::proportional(small_font(style).size + 1.0)
}

/// Give the monospace font of painted labels and values (see [`label_font`]).
fn label_mono(style: &egui::Style) -> egui::FontId {
    egui::FontId::monospace(label_font(style).size)
}

/// Give the monospace font of small painted labels (see [`small_font`]).
fn small_mono(style: &egui::Style) -> egui::FontId {
    egui::FontId::monospace(small_font(style).size)
}

/// Give the newest recent projects for the buttons of an empty Session view.
fn recent_buttons() -> Vec<PathBuf> {
    let mut recent = crate::project_io::recent_projects();
    recent.truncate(session::RECENT_BUTTONS);
    recent
}

/// The view in the center of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    /// The grid of clip slots.
    Session,
    /// The timeline with the clips of each track.
    Arrangement,
    /// The channel strips.
    Mixer,
}

impl View {
    /// Give the view of the start: `SOUNDER_VIEW` (`session`, `arrangement`
    /// or `mixer`) for screenshots of the live checks, else the Session view.
    /// `clip` opens the clip of `SOUNDER_CLIP` as a tab (see [`screenshot::Startup`]).
    fn from_env() -> Self {
        match std::env::var("SOUNDER_VIEW").as_deref() {
            Ok("arrangement") => Self::Arrangement,
            Ok("mixer") => Self::Mixer,
            _ => Self::Session,
        }
    }

    /// The next view for the Tab key.
    fn next(self) -> Self {
        match self {
            Self::Session => Self::Arrangement,
            Self::Arrangement => Self::Mixer,
            Self::Mixer => Self::Session,
        }
    }

    /// The tab of the view in the view tab bar.
    fn tab(self) -> ViewTab {
        match self {
            Self::Session => ViewTab::Session,
            Self::Arrangement => ViewTab::Arrangement,
            Self::Mixer => ViewTab::Mixer,
        }
    }

    /// The view of a main tab, or `None` for a clip, device or agent tab.
    fn of(tab: ViewTab) -> Option<Self> {
        match tab {
            ViewTab::Session => Some(Self::Session),
            ViewTab::Arrangement => Some(Self::Arrangement),
            ViewTab::Mixer => Some(Self::Mixer),
            _ => None,
        }
    }
}

/// Give the device of `large:<device>` in `SOUNDER_WINDOWS`, for example `large:3`.
fn large_from_env() -> Option<DeviceId> {
    let names = std::env::var("SOUNDER_WINDOWS").ok()?;
    let number = (names.split(',')).find_map(|name| name.trim().strip_prefix("large:"))?;
    number.parse().ok().map(DeviceId)
}

/// Tell if `SOUNDER_WINDOWS` (names with commas, for example
/// `mappings,history` or `settings:plugins`) opens the window `name` at the start, for screenshots
/// of the live checks.
fn window_from_env(name: &str) -> bool {
    std::env::var("SOUNDER_WINDOWS").is_ok_and(|names| names.split(',').any(|n| n.trim() == name))
}

/// What a file dialog is for.
#[derive(Debug, Clone, PartialEq)]
enum DialogTarget {
    /// New tracks.
    Tracks,
    /// A clip slot (track, scene index).
    Slot(TrackId, usize),
    /// The sample of a sampler track (index 0) or of a drum pad.
    Sample(TrackId, usize),
    /// The reference of the monitor. `true` also turns "Ref" on.
    Reference(bool),
    /// The sample of the sampler of a rack chain (track, chain index).
    ChainSample(TrackId, usize),
    /// A sample (from 0) of a Sounder Patch instrument.
    PatchSample(crate::controller::PatchOwner, usize),
    /// A folder of samples for the zones of a sampler.
    SampleFolder(TrackId),
    /// The impulse file of a convolution reverb.
    Impulse(DeviceId),
    /// A drum kit file to load (`false`) or to save (`true`).
    Kit(TrackId, bool),
    /// A project file to open.
    OpenProject,
    /// A new project file. With `collect`, the audio files go next to it.
    /// `then` is the action that waits for the save.
    SaveProject {
        /// Copy the audio files into the project folder.
        collect: bool,
        /// The action after the save.
        then: Option<Pending>,
    },
    /// The WAV file of an export with these settings.
    Export(ExportRequest),
    /// A new file for a missing file.
    Relink(PathBuf),
    /// A MIDI file for the export of a MIDI clip.
    MidiExport(ClipRef),
    /// A MIDI file for the export of the arrangement.
    ArrangementMidi,
    /// A SysEx file to import into (`false`) or to export from (`true`) an FM6 plugin.
    Sysex(sounder_plugin::Owner, bool),
    /// A `.vstpreset` file to load into (`false`) or to save from (`true`) a VST3 plugin.
    VstPreset(sounder_plugin::Owner, bool),
    /// A WAV file for the user wavetable of an oscillator (from 0) of a Synth v2.
    Wavetable(TrackId, usize),
    /// WAV files for new sample zones of a Workstation, from a key.
    Zones(TrackId, u8),
}

/// The result of a file dialog: the files and the target.
type DialogResult = (Option<Vec<PathBuf>>, DialogTarget);

/// The object of the rename window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RenameTarget {
    Track(TrackId),
    Scene(usize),
    Clip(ClipRef),
    /// The name of a new user preset of a plugin.
    Preset(sounder_plugin::Owner),
    /// The name of a new track preset.
    TrackPreset(TrackId),
}

/// A text that shows at the end of the status bar for some seconds.
struct StatusNote {
    text: String,
    /// Tells if the text has the color of a warning.
    warns: bool,
    /// The time when the text goes away.
    until: f64,
}

/// What the "Undo" button of a message takes back.
#[derive(Debug, Clone, PartialEq)]
enum ToastUndo {
    /// The edit with this number (see [`Controller::last_edit`]). The button goes away
    /// when another edit comes.
    Edit(u64),
    /// The removal of these candidates of the browser. It is not an edit of the project.
    Candidates(Vec<String>),
    /// The removal of these use counts of the browser items.
    BrowserUses(Uses),
    /// The removal of these notes. The undo history has no notes.
    Notes(Vec<sounder_model::ProjectNote>),
}

impl ToastUndo {
    /// Give the action of the button.
    fn action(self) -> Action {
        match self {
            Self::Edit(edit) => Action::UndoEdit(edit),
            Self::Candidates(keys) => Action::RestoreCandidates(keys),
            Self::BrowserUses(uses) => Action::RestoreBrowserUses(uses),
            Self::Notes(notes) => Action::RestoreNotes(notes),
        }
    }
}

/// A short message in the view for some seconds.
#[derive(Debug, Clone)]
struct Toast {
    text: String,
    kind: NoticeKind,
    /// The clip that the "Open" link opens, or `None`: then a click opens the messages.
    clip: Option<ClipRef>,
    /// What the "Undo" button takes back, or `None` for no button.
    undo: Option<ToastUndo>,
    /// Tells if other messages wait until this toast ends: the "Undo" of a "Replace".
    hold: bool,
    /// The time when the toast goes away, set in its first frame.
    until: Option<f64>,
    /// The widget that the action came from, set in the first frame: the toast
    /// shows next to it. `None`: the toast shows at the bottom right of the view.
    near: Option<egui::Rect>,
}

impl Toast {
    /// The seconds that the toast stays.
    fn seconds(&self) -> f64 {
        if self.hold {
            REPLACE_TOAST_SECONDS
        } else if self.clip.is_some() || self.undo.is_some() || self.kind == NoticeKind::Error {
            TOAST_SECONDS
        } else {
            INFO_TOAST_SECONDS
        }
    }
}

/// The question of "Make song".
struct MakeSong {
    /// The chosen place.
    place: ArrangePlace,
    /// Why the copy before a "Replace" cannot be written: the window then asks again.
    no_copy: Option<String>,
}

/// The state of the window.
struct SounderApp {
    /// The controller. `None` after the window closed.
    controller: Option<Controller>,
    /// The key presses of an Edit menu item for the next frame: the place
    /// that has the edit keys handles them as if the user pressed them.
    menu_keys: Vec<egui::Event>,
    /// The floating window that Escape closes, or `None`.
    window_focus: Option<&'static str>,
    /// The floating windows that were open in the last frame.
    open_windows: Vec<&'static str>,
    /// Tells if Ctrl+C or Ctrl+X came in this frame: the frame then puts a
    /// text on the system clipboard, so the next Ctrl+V comes as a key.
    copy_key: bool,
    meters: MeterDisplay,
    /// The warning about the engine load and its popup.
    engine_load: engine_load::EngineLoadUi,
    /// The limiter gain that the display shows.
    limiter_gain: f32,
    last_frame: Instant,
    /// The start of the window: the zero of the time of `light`.
    start: Instant,
    /// The lines that move with the music.
    light: line_light::LightShow,
    /// All messages for the user, grouped, the newest last.
    log: messages::Log,
    show_log: bool,
    /// The last console line of the palette with a printed answer, and the answer.
    console_answer: Option<(String, String)>,
    /// The result of an open file dialog.
    dialog: Option<Receiver<DialogResult>>,
    /// The last main view. It shows when no clip, device or agent tab is active.
    view: View,
    /// The tabs of the view tab bar.
    tabs: tabs::Tabs,
    /// The project loads of the controller when the clip and device tabs
    /// opened: a new project closes them.
    project_loads: u64,
    /// The saved views of the projects.
    views: ProjectViews,
    /// The file of the open project whose view the window shows, or `None`.
    view_path: Option<PathBuf>,
    /// Tells if the input of this frame comes from the window tools of an
    /// agent: a tab that opens gets the agent mark.
    agent_input: bool,
    session: SessionUi,
    arrangement: ArrangementUi,
    editor: ClipEditorUi,
    keyboard: ComputerKeyboard,
    show_midi: bool,
    midi_ports: MidiPorts,
    /// The device panel: its channel and the selected device.
    devices: devices::DevicePanelUi,
    /// The part of the detail area with the clip editor in the last frame, or
    /// `None` if the editor did not show.
    editor_rect: Option<egui::Rect>,
    /// The area of the view (Session, Arrangement, Mixer) and of the detail
    /// area in the last frame, for the window tests.
    #[cfg(test)]
    layout_rects: (egui::Rect, egui::Rect),
    /// What the window does at the start for the live checks (`SOUNDER_CLIP`, `SOUNDER_PLAY`).
    startup: Option<screenshot::Startup>,
    /// The track that a click on its header selected: the target of the Delete key.
    selected_track: Option<TrackId>,
    /// The return track or the master that a click in the mixer selected. Then no
    /// track is selected: Delete removes nothing.
    selected_bus: Option<ChannelTarget>,
    /// The tracks of the last frame. A track that comes new selects itself.
    known_tracks: Vec<TrackId>,
    /// The mouse work on the detail area and its state in the last frame.
    detail: detail::DetailUi,
    /// The state of the mixer.
    mixer: MixerUi,
    /// The track or scene that the rename window changes, and the new name.
    rename: Option<(RenameTarget, String)>,
    /// The question of "Make song" with the chosen place, if it is open.
    make_song: Option<MakeSong>,
    /// The tags of the preset that the save window saves, separated by commas.
    preset_tags: String,
    file: FileUi,
    /// The project file that the system asked to open (see [`open_event`]).
    system_file: Option<PathBuf>,
    settings: SettingsUi,
    help: help::HelpUi,
    palette: palette::PaletteUi,
    /// The window "Add automation".
    automation: automation_chooser::AutomationChooser,
    /// The window "Add instrument".
    sounds: sound_chooser::SoundChooser,
    /// The new tracks of this window with the track that was selected before.
    /// An undo selects it again.
    added: Vec<(TrackId, Option<TrackId>)>,
    /// The choice of `SOUNDER_ADD_INSTRUMENT` until the views have a frame.
    sound_start: Option<String>,
    /// `SOUNDER_AUTOMATION` until the headers of the Arrangement show (see
    /// [`Self::start_automation`]).
    automation_start: Option<String>,
    /// The device whose large view `SOUNDER_WINDOWS=large:<device>` opens at the start.
    large_start: Option<DeviceId>,
    /// Tells if the "What's new" window is open.
    show_whats_new: bool,
    /// Tells if the "What's new" window shows all lines, not only the first ones.
    whats_new_all: bool,
    /// Tells if the window of the MIDI connections and key mappings is open.
    show_mappings: bool,
    /// Tells if the undo history window is open.
    show_history: bool,
    /// The notes: the button, the field and the window.
    notes: notes::NotesUi,
    /// "Dim", "Mono", "Ref" and the window "Reference".
    monitor: monitor::MonitorUi,
    /// The short message at the bottom right or next to the widget of the action.
    toast: Option<Toast>,
    /// The message that waits for the end of a toast with `hold`.
    next_toast: Option<Toast>,
    /// The widget that got the last click and the time of the click.
    last_click: Option<(egui::Rect, f64)>,
    /// The red frame around the widget of an error and the time when it goes.
    flash: Option<(egui::Rect, f64)>,
    /// The text at the end of the status bar for some seconds.
    status_note: Option<StatusNote>,
    /// The last command, for F4.
    again: again::Again,
    /// The text of the info view: from a control in the last frame, or `None`.
    info_text: Option<String>,
    /// The part of the window under the pointer in the last frame.
    info_area: Option<info::Area>,
    /// The browser panel.
    browser: browser::BrowserUi,
    /// The screenshot that `SOUNDER_SCREENSHOT` asks for, or `None`.
    screenshot: Option<screenshot::Screenshot>,
    /// The frame time log that `SOUNDER_FRAME_STATS` asks for, or `None`.
    frame_stats: Option<frame_stats::FrameStats>,
    /// The frame rate and the UI time for the info view.
    frame_meter: frame_stats::FrameMeter,
    /// The time of the Sounder code of the last frame: eframe gives the full
    /// CPU time of a frame one frame later.
    last_ui: Duration,
    /// The MCP server for AI agents and its log.
    agents: agents::AgentsUi,
    /// The window with all parameters of a plugin.
    plugin_params: plugin_params::PluginParamsUi,
    /// The wavetable editor window of Synth v2.
    wave_editor: wave_editor::WaveEditorUi,
    /// The thread that wakes the window for the news of the engine, or
    /// `None` before the first frame.
    wake_watch: Option<wake_watch::WakeWatch>,
    /// The state of the main window for the settings.
    window_watch: window_state::WindowWatch,
    /// The state of the browser window for the settings, or `None` while it is closed.
    browser_watch: Option<window_state::WindowWatch>,
}

impl SounderApp {
    fn new(mut controller: Controller, mut settings: SettingsUi) -> Self {
        *controller.candidates_mut() = Candidates::new(settings.saved().candidates.clone());
        controller.set_monitor_choices(settings.saved().monitor_choices());
        // The very first start (no title seen yet) shows no list of changes:
        // the demo and the info line are the welcome.
        let seen = &settings.saved().whats_new_seen;
        let show_whats_new = window_from_env("whats_new")
            || (!seen.is_empty()
                && *seen != whats_new_title()
                && std::env::var_os("SOUNDER_SCREENSHOT").is_none());
        let mut agents = agents::AgentsUi::new(settings.saved());
        agents.show_panel = window_from_env("agent");
        settings.open |= window_from_env("settings");
        for tab in settings::Tab::ALL {
            if window_from_env(&format!("settings:{}", tab.label().to_lowercase())) {
                settings.open = true;
                settings.tab = tab;
            }
        }
        let saved = settings.saved();
        let same_project = saved.view_tabs_project.as_deref() == controller.project_path();
        let tabs = tabs::Tabs::new(&saved.view_tabs, same_project);
        let window_watch =
            window_state::WindowWatch::new(window_size_from_env().is_none(), saved.window, true);
        let mixer = MixerUi::new(saved);
        let browser = browser::BrowserUi::new(saved);
        let mut session = SessionUi::default();
        session.recent_projects = recent_buttons();
        session.mixer_row = saved.session_mixer_row;
        let mut app = Self {
            project_loads: controller.project_loads(),
            views: ProjectViews::new(),
            view_path: controller.project_path().map(Path::to_path_buf),
            controller: Some(controller),
            meters: MeterDisplay::new(),
            engine_load: engine_load::EngineLoadUi::default(),
            limiter_gain: 1.0,
            last_frame: Instant::now(),
            start: Instant::now(),
            light: line_light::LightShow::default(),
            log: messages::Log::default(),
            show_log: window_from_env("messages"),
            console_answer: None,
            dialog: None,
            view: View::from_env(),
            tabs,
            agent_input: false,
            session,
            arrangement: ArrangementUi::default(),
            editor: ClipEditorUi::default(),
            keyboard: ComputerKeyboard::default(),
            show_midi: false,
            midi_ports: MidiPorts::default(),
            devices: devices::DevicePanelUi::default(),
            editor_rect: None,
            #[cfg(test)]
            layout_rects: (egui::Rect::NOTHING, egui::Rect::NOTHING),
            menu_keys: Vec::new(),
            window_focus: None,
            open_windows: Vec::new(),
            copy_key: false,
            startup: screenshot::Startup::from_env(),
            selected_track: None,
            selected_bus: None,
            known_tracks: Vec::new(),
            detail: detail::DetailUi::default(),
            mixer,
            rename: None,
            make_song: None,
            preset_tags: String::new(),
            file: FileUi::default(),
            system_file: None,
            settings,
            help: help::HelpUi::with_open(window_from_env("help")),
            palette: palette::PaletteUi::from_env(window_from_env("palette")),
            automation: automation_chooser::AutomationChooser::default(),
            sounds: sound_chooser::SoundChooser::default(),
            added: Vec::new(),
            sound_start: std::env::var("SOUNDER_ADD_INSTRUMENT").ok(),
            automation_start: std::env::var("SOUNDER_AUTOMATION").ok(),
            large_start: large_from_env(),
            show_whats_new,
            whats_new_all: false,
            show_mappings: window_from_env("mappings"),
            show_history: window_from_env("history"),
            notes: notes::NotesUi::with_open(window_from_env("notes")),
            monitor: monitor::MonitorUi::with_open(window_from_env("reference")),
            toast: None,
            next_toast: None,
            last_click: None,
            flash: None,
            status_note: None,
            again: again::Again::default(),
            info_text: None,
            info_area: None,
            browser,
            screenshot: screenshot::Screenshot::from_env(),
            frame_stats: frame_stats::FrameStats::from_env(),
            frame_meter: frame_stats::FrameMeter::default(),
            last_ui: Duration::ZERO,
            agents,
            plugin_params: plugin_params::PluginParamsUi::default(),
            wave_editor: wave_editor::WaveEditorUi::default(),
            wake_watch: None,
            window_watch,
            browser_watch: None,
        };
        if let Some(mut controller) = app.controller.take() {
            app.restore_project_view(&mut controller);
            app.controller = Some(controller);
        }
        app
    }

    /// The active tab of the view tab bar.
    fn active_tab(&self) -> ViewTab {
        self.tabs.active(self.view.tab())
    }

    /// The main view in the central area, or `None` while a clip, device or
    /// agent tab is active.
    fn shown_view(&self) -> Option<View> {
        self.tabs.extra().is_none().then_some(self.view)
    }

    /// Make a tab active and show its content: the view, the clip in the
    /// editor, the channel in the device panel. A tab that is not open opens.
    fn activate_tab(&mut self, controller: &Controller, tab: ViewTab) {
        if let Some(view) = View::of(tab) {
            self.view = view;
        } else if let Some(clip) = tabs::tab_clip(tab) {
            self.editor.open(clip);
            self.follow_clip_track(controller, clip);
        } else if let ViewTab::Devices(target) = tab {
            self.devices.show_channel(target);
        }
        self.tabs.set_active(tab, self.agent_input);
    }

    /// Keep the tabs in step with the project: a new project closes the clip
    /// and device tabs, a deleted clip or track closes its tab, and the
    /// active tab follows its editor or device panel to another clip or
    /// channel. Save a changed tab list with the window layout.
    fn sync_tabs(&mut self, controller: &Controller) {
        let loads = controller.project_loads();
        if loads != self.project_loads {
            self.project_loads = loads;
            self.tabs.retain(|_| false);
            self.session.recent_projects = recent_buttons();
        }
        self.tabs
            .retain(|tab| project_view::tab_exists(controller, tab));
        if self.agents.show_panel && self.tabs.contains(ViewTab::Agent) {
            self.agents.show_panel = false;
            self.activate_tab(controller, ViewTab::Agent);
        }
        let followed = match self.tabs.extra() {
            Some(ViewTab::Devices(_)) => self.devices.channel().map(ViewTab::Devices),
            Some(tab) if tabs::tab_clip(tab).is_some() => self.editor.clip().map(tabs::clip_tab),
            _ => None,
        };
        if let (Some(old), Some(new)) = (self.tabs.extra(), followed)
            && old != new
        {
            self.tabs.retarget(old, new);
        }
        let path = controller.project_path();
        let moved = self.settings.saved().view_tabs_project.as_deref() != path;
        if let Some(list) = self
            .tabs
            .take_changed()
            .or_else(|| moved.then(|| self.tabs.list().collect()))
        {
            let path = path.map(Path::to_path_buf);
            self.update_settings(move |s| {
                s.view_tabs.clone_from(&list);
                s.view_tabs_project.clone_from(&path);
            });
        }
    }

    /// Give the names of the open tabs in their order: "Session", "✎ Chords",
    /// "Bass devices", "Agent".
    fn tab_labels(&self, controller: &Controller) -> Vec<String> {
        self.tabs
            .list()
            .map(|tab| match tab {
                ViewTab::Devices(target) => {
                    format!("{} devices", controller.project().channel_label(target))
                }
                ViewTab::Patch(patch) => patch_editor::tab_label(controller, patch),
                tab => tabs::tab_clip(tab)
                    .and_then(|clip| clip_editor::clip_label(controller, clip))
                    .map_or_else(
                        || tabs::fallback_label(tab).to_owned(),
                        |name| format!("✎ {name}"),
                    ),
            })
            .collect()
    }

    /// Show the view tab bar at the top of the central area: the tabs from
    /// the left, "☰ Browser" and "?" at the right end.
    fn tab_bar(&mut self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        let fill = tabs::bar_fill(ui.visuals());
        let frame = egui::Frame::new().fill(fill).inner_margin(egui::Margin {
            left: 6,
            right: 6,
            top: 4,
            bottom: 0,
        });
        let labels = self.tab_labels(controller);
        let active = self.active_tab();
        let plays = controller
            .settings()
            .playing
            .then(|| match controller.source() {
                Source::Arrangement => ViewTab::Arrangement,
                Source::Grid => ViewTab::Session,
            });
        let bar = egui::Panel::top("view tabs")
            .frame(frame)
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(tabs::TAB_HEIGHT);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let place = match active {
                            ViewTab::Devices(_) | ViewTab::Patch(_) => "Device panel",
                            ViewTab::Agent => "Global",
                            tab => View::of(tab).map_or("Clip editor", view_name),
                        };
                        if ui
                            .small_button("?")
                            .hint("The keys of the active tab (Help window)")
                            .clicked()
                        {
                            self.help.open_at(place);
                        }
                        let shown = self.settings.saved().show_browser;
                        if ui
                            .selectable_label(shown, "☰ Browser")
                            .hint("Show or hide the browser (Ctrl+Alt+B)")
                            .clicked()
                        {
                            actions.push(Action::ShowBrowser(!shown));
                        }
                        if active == ViewTab::Mixer {
                            let routing = self.settings.saved().mixer_routing;
                            if ui
                                .selectable_label(routing, "Routing")
                                .hint(
                                    "Show the routing in all mixer strips: the output, the \
                                     monitor, the inputs, the track delay, the crossfader side \
                                     and the CPU load. An arrow at the instrument marks a strip \
                                     with a changed routing.",
                                )
                                .clicked()
                            {
                                self.update_settings(move |s| s.mixer_routing = !routing);
                            }
                            mixer::width_controls(ui, &mut self.mixer);
                        }
                        let room = ui.available_size();
                        ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Max), |ui| {
                            self.tabs.show(ui, active, plays, &labels, |tab| match tab {
                                ViewTab::Session | ViewTab::Arrangement | ViewTab::Mixer => ", Tab",
                                ViewTab::Agent => ", Ctrl+Shift+G",
                                _ => "",
                            })
                        })
                        .inner
                    })
                    .inner
                })
                .inner
            });
        tabs::paint_bar_line(ui, bar.response.rect);
        if let Some(tab) = bar.inner {
            self.activate_tab(controller, tab);
        }
    }

    /// Show the content of the active clip, device or agent tab.
    fn tab_content(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        tab: ViewTab,
        actions: &mut Vec<Action>,
    ) {
        match tab {
            ViewTab::Devices(_) => {
                self.devices.set_favorites(&self.settings.saved().favorites);
                ui.horizontal(|ui| devices::title(ui, controller, &mut self.devices, actions));
                devices::show(
                    ui,
                    controller,
                    &mut self.devices,
                    self.keyboard.enabled,
                    actions,
                );
            }
            ViewTab::Agent => self.agents.body(ui, controller, actions),
            ViewTab::Patch(patch) => patch_editor::tab_content(ui, controller, patch, actions),
            _ => {
                if let Some((track, name)) = clip_editor::title(controller, &self.editor) {
                    ui.horizontal(|ui| devices::clip_title(ui, controller, track, &name));
                }
                self.editor_rect = Some(self.show_editor(ui, controller, actions));
            }
        }
    }

    /// Show the clip editor in the room of `ui` and give its rectangle.
    fn show_editor(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) -> egui::Rect {
        let rect = ui.available_rect_before_wrap();
        let mut follow = self.arrangement.follow();
        let saved_lane_height = self.settings.saved().lane_height;
        let mut lane_height = saved_lane_height;
        (self.editor).set_piano(self.keyboard.enabled, self.keyboard.lowest_note());
        // A row that is too long must not make the editor wider: it would go
        // over the devices at its side.
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        content.shrink_clip_rect(rect);
        clip_editor::show(
            &mut content,
            controller,
            &mut self.editor,
            &mut follow,
            self.settings.saved().play_steps,
            &mut lane_height,
            actions,
        );
        ui.advance_cursor_after_rect(rect);
        self.arrangement.set_follow(follow);
        if lane_height != saved_lane_height {
            self.update_settings(move |s| s.lane_height = lane_height);
        }
        rect
    }

    /// Show the notes of a clip of `track` in the "Clip" tab (the button
    /// "✎ Notes" of the instrument box), or tell that the track has no clip.
    fn edit_notes(&mut self, controller: &Controller, track: TrackId) {
        match clip_editor::track_clip(controller.project(), track, self.editor.clip()) {
            Some(clip) => {
                self.editor.open(clip);
                self.show_detail(DetailTab::Clip);
            }
            None => {
                let name = controller
                    .project()
                    .track(track)
                    .map_or_else(String::new, |t| t.name.clone());
                self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text: format!(
                        "{name} has no clip. Click \"+ 4 bars\" in an empty slot or \
                         double-click a timeline row of the track to make one."
                    ),
                });
            }
        }
    }

    /// Select a track and show its first timeline clip in the "Clip" tab.
    fn open_track_clip(&mut self, controller: &Controller, track: TrackId) {
        self.select_track(track);
        if let Some(clip) = controller
            .project()
            .track(track)
            .and_then(|t| t.clips.first())
        {
            self.editor.open(ClipRef::Timeline(clip.id));
            self.show_detail(DetailTab::Clip);
        }
    }

    /// Give the open flag of the floating window with the title `title`.
    fn window_flag(&mut self, title: &str) -> Option<&mut bool> {
        match title {
            "Help" => Some(&mut self.help.open),
            "Messages" => Some(&mut self.show_log),
            "Settings" => Some(&mut self.settings.open),
            "Undo history" => Some(&mut self.show_history),
            notes::TITLE => Some(&mut self.notes.open),
            monitor::TITLE => Some(&mut self.monitor.open),
            "Mappings" => Some(&mut self.show_mappings),
            "MIDI" => Some(&mut self.show_midi),
            _ => None,
        }
    }

    /// Close the floating window with the focus on Escape. The focus is on
    /// the window that opened last, or that got the last click. A click
    /// outside the floating windows takes the focus away from them.
    fn escape_closes_window(&mut self, ctx: &egui::Context) {
        let open: Vec<&'static str> = FLOATING_WINDOWS
            .into_iter()
            .filter(|title| self.window_flag(title).is_some_and(|open| *open))
            .collect();
        if let Some(new) = open.iter().find(|title| !self.open_windows.contains(title)) {
            self.window_focus = Some(new);
        }
        let press = ctx.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        // "Undo" in a message is an answer to the window: its keys must not go to a view.
        let toast = egui::Id::unique("toast");
        if let Some(position) = press
            && let layer = ctx.layer_id_at(position)
            && layer.is_none_or(|l| l.id != toast)
        {
            self.window_focus = open
                .iter()
                .copied()
                .find(|title| layer.is_some_and(|l| l.id == window_id(title)));
        }
        self.window_focus = self.window_focus.filter(|title| open.contains(title));
        if let Some(title) = self.window_focus
            && !text_field_focused(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
            && let Some(flag) = self.window_flag(title)
        {
            *flag = false;
            self.window_focus = None;
        }
        self.open_windows = FLOATING_WINDOWS
            .into_iter()
            .filter(|title| self.window_flag(title).is_some_and(|open| *open))
            .collect();
    }

    /// Show the track of `clip` in the Devices tab when no track is selected,
    /// so that the Clip tab and the Devices tab show the same track.
    fn follow_clip_track(&mut self, controller: &Controller, clip: ClipRef) {
        if self.selected_track.is_some() {
            return;
        }
        let track = match clip {
            ClipRef::Slot(track, _) => Some(track),
            ClipRef::Timeline(id) => controller.project().clip(id).map(|(track, _)| track),
        };
        if let Some(track) = track {
            self.selected_bus = None;
            self.devices.show_channel(ChannelTarget::Track(track));
        }
    }

    /// Select a track that came since the last frame (from a menu, the
    /// browser, an agent or a duplicate), so that its device panel shows at
    /// once. A new project with many tracks selects nothing.
    fn follow_new_tracks(&mut self, controller: &mut Controller) {
        let mut ids = track_ids(controller);
        let kept = self.known_tracks.iter().any(|id| ids.contains(id));
        // The track of a try is selected when the person keeps it.
        let tried = controller.trying().filter(|t| t.adds()).map(|t| t.track());
        ids.retain(|id| Some(*id) != tried);
        let new: Vec<TrackId> = ids
            .iter()
            .copied()
            .filter(|id| !self.known_tracks.contains(id))
            .collect();
        if let Some(&track) = new.last()
            && (kept || new.len() == 1)
        {
            self.select_with_keys(controller, track);
            if self.added.iter().any(|(id, _)| *id == track) {
                // The person goes on at the same time and in the same scene.
                self.arrangement.follow_track(track);
                self.session.follow_track(track);
            }
            // The device panel of the new track: its instrument, its pads. A
            // new track with an open clip (a slice) keeps the Clip tab.
            let clip_here = self.editor.clip().is_some_and(|clip| match clip {
                ClipRef::Slot(t, _) => t == track,
                ClipRef::Timeline(id) => controller
                    .project()
                    .clip(id)
                    .is_some_and(|(t, _)| t == track),
            });
            if !clip_here {
                self.show_detail(DetailTab::Devices);
            }
        }
        self.known_tracks = ids;
    }

    /// Keep the sound that the person tries, and go on with its track like after
    /// [`Action::UseItem`].
    fn keep_try(&mut self, controller: &mut Controller) {
        let Some(kept) = controller.keep_try() else {
            return;
        };
        if let TrySound::Item(item) = &kept.request.sound {
            self.item_added(item);
        }
        if kept.adds {
            let mut before = track_ids(controller);
            before.retain(|id| *id != kept.track);
            let start = match kept.request.place {
                Place::After(track) => Some(track),
                _ => None,
            };
            self.note_added(controller, &before, start);
        }
        if self.settings.saved().open_plugin_windows && !self.agent_input {
            let mut plugins = controller.plugin_list();
            plugins.retain(|(o, _)| *o != sounder_plugin::Owner::Instrument(kept.track));
            controller.open_new_plugin_window(&plugins);
        }
        if matches!(kept.request.sound, TrySound::Item(BrowserItem::Sample(_))) {
            self.browser.end_hot_swap();
        }
        if kept.request.view == TryView::Browser {
            self.browser.end_compare();
        }
        self.show_done(controller, kept.done);
    }

    /// Select the device or the pad at `place` for the next item of the browser. For a
    /// sample, the list gets the keys: Up and Down try the samples at the place.
    fn hot_swap(&mut self, controller: &mut Controller, place: Place, name: String) {
        let other = |t: &crate::controller::Try| t.sample().is_some() && t.request().place != place;
        if controller.trying().is_some_and(other) {
            controller.stop_try();
        }
        self.update_settings(|s| s.show_browser = true);
        self.browser
            .set_hot_swap(place, name, controller.project_loads());
        if let Some((track, index)) = controller.sample_place(place) {
            self.browser
                .walk_samples(controller.sample_file(track, index));
        }
    }

    /// End a try whose view is gone: the window closed, or the browser is hidden.
    fn end_lost_try(&self, controller: &Controller, actions: &mut Vec<Action>) {
        let lost = match controller.trying().map(|t| t.request().view) {
            Some(TryView::Window) => !self.sounds.is_open(),
            Some(TryView::Browser) => !self.settings.saved().show_browser,
            None => false,
        };
        if lost {
            actions.push(Action::DropTry);
        }
    }

    /// Remember the new track of an edit that came after the tracks `before`, and
    /// the track `start` from which the person added it.
    fn note_added(&mut self, controller: &Controller, before: &[TrackId], start: Option<TrackId>) {
        let mut tracks = controller.project().tracks().iter().map(|t| t.id);
        if let Some(new) = tracks.find(|id| !before.contains(id)) {
            let start = start.or(self.selected_track);
            // The ID of a track that an undo took away can come again.
            self.added.retain(|(id, _)| *id != new);
            self.added.push((new, start));
        }
    }

    /// Show `text` at the end of the status bar for some seconds.
    fn tell(&mut self, ctx: &egui::Context, text: String, warns: bool) {
        let until = ctx.input(|input| input.time) + UNDO_NOTE_SECONDS;
        self.status_note = Some(StatusNote { text, warns, until });
    }

    /// Undo or redo with `action`, tell in the status bar what changed, and select
    /// the track of a step that added or removed one.
    fn step_history(&mut self, ctx: &egui::Context, controller: &mut Controller, action: &Action) {
        let before = track_ids(controller);
        match actions::step_history(controller, action) {
            Ok(text) => {
                match text {
                    Some(text) => self.tell(ctx, text, false),
                    None => self.status_note = None,
                }
                self.select_after_step(controller, &before);
            }
            Err(text) => self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            }),
        }
    }

    /// The clip that a clip command of "Again" changes: the selected clip of the shown
    /// view, or the clip of the editor if it has the keys or no other view shows clips.
    fn work_clip(&self, controller: &Controller) -> Option<ClipRef> {
        let clip = match self.shown_view() {
            _ if self.editor.takes_keys() => self.editor.clip(),
            Some(View::Arrangement) => self.arrangement.selected_clip().map(ClipRef::Timeline),
            Some(View::Session) => {
                let slot = self.session.selected_slot();
                slot.map(|(track, scene)| ClipRef::Slot(track, scene))
            }
            _ => self.editor.clip(),
        };
        clip.filter(|&clip| match clip {
            ClipRef::Timeline(id) => controller.project().clip(id).is_some(),
            ClipRef::Slot(track, scene) => controller.project().slot(track, scene).is_some(),
        })
    }

    /// Select a clip and scroll its view to it.
    fn show_clip(&mut self, controller: &Controller, clip: ClipRef) {
        match clip {
            ClipRef::Timeline(id) => {
                if let Some((track, model)) = controller.project().clip(id) {
                    self.arrangement.select_clip(id);
                    self.arrangement.reveal_tick(model.start());
                    self.arrangement.reveal_track(track);
                }
            }
            ClipRef::Slot(track, scene) => self.session.show_slot((track, scene)),
        }
        self.editor.open(clip);
        self.follow_clip_track(controller, clip);
    }

    /// Select the next clip of the track of the selected clip in the Arrangement view,
    /// or the clip before. Without a selected clip: the first clip of the selected
    /// track after the play position.
    fn go_to_clip(&mut self, ctx: &egui::Context, controller: &Controller, next: bool) {
        let word = if next { "next" } else { "previous" };
        if self.shown_view() != Some(View::Arrangement) {
            let text = format!("Select the {word} clip: show the Arrangement view first.");
            self.tell(ctx, text, true);
            return;
        }
        let selected = self.arrangement.selected_clip();
        let place = selected.and_then(|id| controller.project().clip(id));
        let (track, found, none) = if let Some((track, clip)) = place {
            let found = again::clip_beside(controller, track, clip.start(), next);
            (track, found, format!("No {word} clip"))
        } else if let Some(track) = self.selected_track {
            let position = controller.settings().position;
            let model = controller.project().track(track);
            let clip = model.and_then(|t| t.clips.iter().find(|c| c.start() >= position));
            let none = "No clip after the play position".to_owned();
            (track, clip.map(|clip| clip.id), none)
        } else {
            self.tell(ctx, "Select a clip or a track first.".into(), true);
            return;
        };
        match found {
            Some(id) => self.show_clip(controller, ClipRef::Timeline(id)),
            None => {
                let text = format!("{none} on {}.", again::track_name(controller, track));
                self.tell(ctx, text, true);
            }
        }
    }

    /// Select the next object for the command `repeat` and scroll to it.
    ///
    /// # Errors
    ///
    /// Gives a text if there is no next object.
    fn next_object(
        &mut self,
        controller: &mut Controller,
        repeat: &again::Repeat,
    ) -> Result<again::Object, String> {
        match repeat {
            again::Repeat::Console(_) => {
                Err("A console line has no next object. F4 runs the line again.".into())
            }
            again::Repeat::Device(_) => Err("Select the next device first.".into()),
            again::Repeat::PasteClips | again::Repeat::PasteSlots => {
                Err("Click the next place first, then press F4 to paste there.".into())
            }
            again::Repeat::Track(_) => {
                let track = self.selected_track.ok_or("Select a track first.")?;
                let next = again::track_below(controller, track).ok_or_else(|| {
                    format!(
                        "No next track after {}.",
                        again::track_name(controller, track)
                    )
                })?;
                self.select_with_keys(controller, next);
                self.arrangement.reveal_track(next);
                Ok(again::Object::Track(next))
            }
            again::Repeat::Clip(_) => {
                let (track, next) = match self.work_clip(controller) {
                    Some(ClipRef::Slot(track, scene)) => {
                        let next = again::slot_below(controller, (track, scene));
                        (
                            track,
                            next.map(|(track, scene)| ClipRef::Slot(track, scene)),
                        )
                    }
                    clip => {
                        let selected = clip.and_then(|clip| match clip {
                            ClipRef::Timeline(id) => controller.project().clip(id),
                            ClipRef::Slot(..) => None,
                        });
                        let place = selected.map(|(track, clip)| (track, clip.start()));
                        // The last command can put a new clip in the place of its clip.
                        let last = || {
                            let shown = self.shown_view() == Some(View::Arrangement);
                            let track = self.selected_track;
                            let place = self.again.place().filter(|_| shown);
                            place.filter(|(of, _)| track.is_none_or(|track| track == *of))
                        };
                        let (track, start) = place.or_else(last).ok_or("Select a clip first.")?;
                        let next = again::clip_beside(controller, track, start, true);
                        (track, next.map(ClipRef::Timeline))
                    }
                };
                let next = next.ok_or_else(|| {
                    format!("No next clip on {}.", again::track_name(controller, track))
                })?;
                self.show_clip(controller, next);
                Ok(again::Object::Clip(next))
            }
        }
    }

    /// Paste clips on the timeline or copy them as Ctrl+drag does, and select the new clips.
    ///
    /// # Errors
    ///
    /// Gives a message if the clips cannot go there.
    fn put_copies(&mut self, controller: &mut Controller, action: &Action) -> Result<(), String> {
        match *action {
            Action::CopyClipsBy(ref clips, ticks, rows) => {
                let ids = controller.copy_clips_by(clips, ticks, rows)?;
                self.arrangement.select_copies(controller, &ids);
                let count = clips_word(ids.len());
                self.show_done(controller, format!("{count} copied."));
            }
            Action::PasteClip(track, at) => {
                let ids = controller.paste_clip(track, at)?;
                let settings = controller.settings();
                let places: Vec<_> = ids
                    .iter()
                    .filter_map(|id| controller.project().clip(*id))
                    .map(|(track, clip)| (track, clip.id, clip.start(), clip.end(settings.tempo)))
                    .collect();
                self.arrangement.select_pasted(&places);
                if let Some(&first) = ids.first() {
                    self.editor.open(ClipRef::Timeline(first));
                    let bar = sounder_core::time::MusicalPosition::from_ticks(
                        at,
                        settings.time_signature,
                    )
                    .bar;
                    let what = if ids.len() == 1 {
                        String::from("Pasted")
                    } else {
                        format!("Pasted {} clips", ids.len())
                    };
                    self.show_toast(format!("{what} at bar {bar}"), ClipRef::Timeline(first));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The object of `repeat` in the selection of the window.
    fn again_object(
        &self,
        controller: &Controller,
        repeat: &again::Repeat,
    ) -> Option<again::Object> {
        match repeat {
            again::Repeat::Clip(_) => self.work_clip(controller).map(again::Object::Clip),
            again::Repeat::Track(_) => self.selected_track.map(again::Object::Track),
            again::Repeat::Device(_) => again::device_object(self.devices.selected_device()),
            again::Repeat::PasteClips => {
                let shown = self.shown_view() == Some(View::Arrangement);
                let play = controller.settings().position;
                let place = self.arrangement.paste_place(play).filter(|_| shown);
                place.map(|(track, at)| again::Object::Insert(track, at))
            }
            again::Repeat::PasteSlots => {
                let shown = self.shown_view() == Some(View::Session);
                let (track, scene) = self.session.selected_slot().filter(|_| shown)?;
                Some(again::Object::Cell(track, scene))
            }
            again::Repeat::Console(_) => None,
        }
    }

    /// Run the last command again for the selected object, or select the next object
    /// (`next`) and run it there. The status bar tells what ran, or why nothing ran.
    fn run_again(&mut self, ctx: &egui::Context, controller: &mut Controller, next: bool) {
        let Some(repeat) = self.again.last().cloned() else {
            self.tell(ctx, again::NOTHING_YET.into(), true);
            return;
        };
        let object = if next {
            match self.next_object(controller, &repeat) {
                Ok(object) => Some(object),
                Err(text) => {
                    self.tell(ctx, text, true);
                    return;
                }
            }
        } else {
            self.again_object(controller, &repeat)
        };
        let step = match repeat.step(controller, object) {
            Ok(step) => step,
            Err(need) => {
                let text = format!("Again: '{}' needs {need}.", repeat.name());
                self.tell(ctx, text, true);
                return;
            }
        };
        let place = object.map(|object| again::object_name(controller, object));
        let place = place.map_or_else(String::new, |name| format!(" on {name}"));
        if let Some(again::Object::Clip(clip)) = object {
            self.again.keep_place(controller, clip);
        }
        // Each run is one undo step, also directly after the command.
        controller.end_edit();
        let before = (controller.last_edit(), controller.project().revision());
        let action = match step {
            again::Step::Action(action) => Some(action),
            again::Step::Notes(clip, command) => {
                controller.midi_clip(clip).and_then(|(_, midi)| {
                    let seed = ctx.input(|input| input.time.to_bits());
                    self.editor.again(clip, &midi, command, seed)
                })
            }
            again::Step::Nothing => None,
        };
        // All selected clips, as the first run did. The clip of the editor can be another one.
        let all = self.arrangement.selection();
        let action = match action {
            Some(Action::DuplicateClip(id)) if all.contains(&id) => {
                Some(Action::DuplicateClips(all))
            }
            Some(Action::CopyClipsBy(ids, ticks, rows)) if all.contains(&ids[0]) => {
                Some(Action::CopyClipsBy(all, ticks, rows))
            }
            action => action,
        };
        let result = match (&repeat, action) {
            (again::Repeat::Console(line), _) => {
                crate::console_app::run_window_line(controller, line).map(|_| ())
            }
            (_, Some(action @ (Action::PasteClip(..) | Action::CopyClipsBy(..)))) => {
                self.put_copies(controller, &action)
            }
            (_, Some(action)) => actions::apply(controller, action),
            (_, None) => Ok(()),
        };
        controller.end_edit();
        let after = (controller.last_edit(), controller.project().revision());
        match result {
            Err(text) => self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            }),
            Ok(()) if before == after && !repeat.may_wait() => {
                let text = format!("Again: '{}' changes nothing{place}.", repeat.name());
                self.tell(ctx, text, true);
            }
            Ok(()) => {
                let text = format!("Again: {}{place}", repeat.name());
                self.tell(ctx, text, false);
            }
        }
    }

    /// Select a track after a step in the undo history. `before` has the tracks from
    /// before it.
    ///
    /// The next frame selects a track that came back (see [`Self::follow_new_tracks`]):
    /// here the view scrolls to it. When the selected track went away, the track
    /// from which the person added it is next, else the track above its place.
    fn select_after_step(&mut self, controller: &mut Controller, before: &[TrackId]) {
        let exists = |id: &TrackId| controller.project().track(*id).is_some();
        let now = track_ids(controller);
        if let Some(&back) = now.iter().rfind(|id| !before.contains(id)) {
            self.arrangement.reveal_track(back);
        }
        let Some(selected) = self.selected_track.filter(|id| !exists(id)) else {
            return;
        };
        let start = self.added.iter().find(|(id, _)| *id == selected);
        if let Some(start) = start.and_then(|(_, start)| *start).filter(exists) {
            self.select_with_keys(controller, start);
            self.arrangement.follow_track(start);
            self.session.follow_track(start);
            return;
        }
        let place = before.iter().position(|id| *id == selected).unwrap_or(0);
        let (above, below) = before.split_at(place);
        let near = above.iter().rev().chain(below).find(|id| exists(id));
        if let Some(&near) = near {
            self.select_with_keys(controller, near);
            self.arrangement.reveal_track(near);
        }
    }

    /// Open the window "Add instrument" or "Replace instrument" beside the header
    /// of its track in the Arrangement view, else at the click.
    fn choose_sound(&mut self, ctx: &egui::Context, goal: SoundGoal) {
        let track = match goal {
            SoundGoal::Add(track) => track,
            SoundGoal::Replace(track) => Some(track),
        };
        let header = track
            .filter(|_| self.shown_view() == Some(View::Arrangement))
            .and_then(|id| self.arrangement.header_rect(ChannelTarget::Track(id)));
        let click = || {
            ctx.input(|i| {
                let at = i.pointer.interact_pos().filter(|_| i.pointer.any_click());
                at.map(|at| egui::Rect::from_min_size(at, egui::Vec2::ZERO))
            })
        };
        self.sounds.open(goal, header.or_else(click));
    }

    /// Open the window "Add instrument" at the start for a screenshot of the live
    /// checks. `choice` is the place of a track, from 1, with the text for the
    /// search after a colon: `3:pad`. `3:pad:try` plays the first result.
    fn start_sounds(&mut self, ctx: &egui::Context, controller: &Controller, choice: &str) {
        let (number, text) = choice.split_once(':').unwrap_or((choice, ""));
        let number = number.trim().parse::<usize>().ok();
        let tracks = controller.project().tracks();
        let Some(track) = number.and_then(|n| tracks.get(n.checked_sub(1)?)) else {
            return;
        };
        self.choose_sound(ctx, SoundGoal::Add(Some(track.id)));
        let (text, tries) = match text.strip_suffix(":try") {
            Some(text) => (text, true),
            None => (text, false),
        };
        self.sounds.search_for(text);
        if tries {
            self.sounds.try_selected();
        }
    }

    /// Select a track like a click on its header. The computer keyboard and the
    /// MIDI inputs then play a MIDI track, unless the keys are pinned. The
    /// selection does not arm the track.
    fn select_with_keys(&mut self, controller: &mut Controller, track: TrackId) {
        self.select_track(track);
        // An audio track does not take the keys: they stay on their track.
        let _ = controller.set_keys_track(track);
    }

    /// Select a track: the Delete key and the device panel use it, and the Session view scrolls to it.
    fn select_track(&mut self, track: TrackId) {
        if self.selected_track != Some(track) {
            self.session.scroll_to(track);
        }
        self.selected_track = Some(track);
        self.selected_bus = None;
        self.arrangement.select_track(Some(track));
        self.devices.show_channel(ChannelTarget::Track(track));
    }

    /// Select a channel of the mixer. A track gets the keys like in
    /// [`Self::select_with_keys`]. With a return track or the master no track is
    /// selected, and the keys stay on their track.
    fn select_channel(&mut self, controller: &mut Controller, target: ChannelTarget) {
        if let ChannelTarget::Track(track) = target {
            self.select_with_keys(controller, track);
            return;
        }
        self.selected_track = None;
        self.selected_bus = Some(target);
        self.arrangement.select_track(None);
        self.devices.show_channel(target);
    }

    /// Keep a new width of the mixer strips in the settings, after the drag or
    /// the turn of the wheel: not in each frame of it.
    fn save_strip_size(&mut self, ctx: &egui::Context) {
        let strips = self.mixer.strips;
        if strips == mixer::StripSize::of(self.settings.saved()) {
            return;
        }
        if ctx.input(|i| i.pointer.any_down() || i.zoom_delta() != 1.0) {
            ctx.request_repaint();
        } else {
            self.update_settings(move |s| strips.store(s));
        }
    }

    /// Give the selected channel: a track, a return track or the master.
    fn selected_channel(&self) -> Option<ChannelTarget> {
        self.selected_bus
            .or_else(|| self.selected_track.map(ChannelTarget::Track))
    }

    /// Open the window "Add automation" at the start for a screenshot of the live
    /// checks. `choice` is the place of a track, from 1, with the text for the search
    /// after a colon: `3:cutoff`. With `:add` at the end, the first result is added.
    fn start_automation(
        &mut self,
        controller: &Controller,
        choice: &str,
        actions: &mut Vec<Action>,
    ) {
        let mut parts = choice.split(':');
        let number = parts.next().and_then(|n| n.trim().parse::<usize>().ok());
        let tracks = controller.project().tracks();
        let Some(track) = number.and_then(|n| tracks.get(n.checked_sub(1)?)) else {
            return;
        };
        let channel = ChannelTarget::Track(track.id);
        if self.arrangement.header_rect(channel).is_none() {
            // The view has no frame yet, or the track is below it.
            let above = number.map_or(0, |n| n.saturating_sub(2));
            self.arrangement.track_scroll = above as f32 * arrangement::ROW_HEIGHT;
            self.automation_start = Some(choice.to_owned());
            return;
        }
        self.choose_automation(controller, channel);
        self.automation
            .search_for(controller, parts.next().unwrap_or_default());
        if parts.next() == Some("add") {
            actions.extend(self.automation.take_selected());
        }
    }

    /// Open the window "Add automation" for `channel`, beside its track header in
    /// the Arrangement view.
    fn choose_automation(&mut self, controller: &Controller, channel: ChannelTarget) {
        let anchor = (self.shown_view() == Some(View::Arrangement))
            .then(|| self.arrangement.header_rect(channel))
            .flatten();
        self.automation.open(controller, channel, anchor);
    }

    /// Go to the lane of `target` in the Arrangement view, and add it if it is
    /// missing. The groups around a hidden track and the lanes of the channel unfold.
    fn show_automation(
        &mut self,
        controller: &mut Controller,
        channel: ChannelTarget,
        target: AutomationTarget,
    ) {
        let owner = AutomationOwner::of_channel(channel);
        if let Err(text) = controller.add_automation_lane(owner, target) {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
            return;
        }
        let project = controller.project();
        let mut folded = Vec::new();
        let mut group = owner.track().and_then(|track| project.group_of(track));
        while let Some(id) = group.filter(|id| !folded.contains(id)) {
            folded.push(id);
            group = project.group_of(id);
        }
        for id in folded {
            // `group_of` gives only group tracks: the call has no error.
            let _ = controller.set_folded(id, false);
        }
        // The channel has the new lane: the call has no error.
        let _ = controller.set_lanes_folded(channel, false);
        self.activate_tab(controller, View::Arrangement.tab());
        self.arrangement.reveal_lane(owner, target);
    }

    /// Give the place that gets the edit keys (see [`key_owner`]).
    fn edit_key_owner(&self, ctx: &egui::Context) -> &'static str {
        let browser_keys = self.browser.takes_keys() && !self.settings.saved().browser_window;
        key_owner(
            ctx.egui_wants_keyboard_input(),
            [notes::TITLE, monitor::TITLE]
                .iter()
                .any(|title| self.window_focus == Some(title)),
            browser_keys,
            self.editor.takes_keys(),
            self.devices.has_selection(),
            self.view,
        )
    }

    /// Show the browser in its own window. Closing the window puts the
    /// browser back at the left of the main window.
    fn browser_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let saved = self.settings.saved().browser_window_state;
        let enabled = window_size_from_env().is_none();
        let watch = self
            .browser_watch
            .get_or_insert_with(|| window_state::WindowWatch::new(enabled, saved, false));
        // The builder stays the same while the window is open: another
        // builder would resize the window.
        let builder = window_state::builder("Sounder browser");
        let builder = match watch.opened() {
            Some(state) => window_state::restore(builder, &state, window_state::BROWSER_SIZE),
            None => builder.with_inner_size(window_state::BROWSER_SIZE),
        };
        let settings = self.settings.saved();
        let (track, channel) = (self.selected_track, self.devices.channel());
        let browser = &mut self.browser;
        let mut save = None;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("sounder browser window"),
            builder,
            |ui, _| {
                // The window has its own keys: the list always has them there.
                browser.set_keys(true);
                egui::CentralPanel::default().show(ui, |ui| {
                    browser::show(
                        ui, controller, browser, settings, track, channel, true, actions,
                    );
                });
                save = watch.update(ui.ctx());
                if ui.input(|i| i.viewport().close_requested()) {
                    save = save.or_else(|| watch.take_unsaved());
                    actions.push(Action::BrowserWindow(false));
                }
            },
        );
        if let Some(state) = save {
            self.update_settings(move |s| s.browser_window_state = Some(state));
        }
    }

    /// Make the engine lighter as the user chose in the popup of the load
    /// warning. A new number of threads or block size goes into the settings.
    fn fix_engine(&mut self, controller: &mut Controller, fix: EngineFix) {
        let result = match fix {
            EngineFix::Threads(threads) => {
                self.update_settings(move |s| s.threads = threads);
                controller.set_threads(threads)
            }
            EngineFix::BlockSize(size) => {
                self.update_settings(move |s| s.block_size = Some(size));
                controller.set_block_size(size);
                Ok(())
            }
            EngineFix::StopAllSound => {
                controller.stop_all_sound();
                Ok(())
            }
        };
        self.engine_load.open = false;
        if let Err(text) = result {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }

    /// Keep a message in the log and show it as a toast. A result that no
    /// person waits for goes into the log only.
    fn add_notice(&mut self, notice: Notice) {
        if notice.kind == NoticeKind::Log {
            self.log.push(notice);
            return;
        }
        if notice.kind == NoticeKind::Error {
            // The status bar shows the new error, not the text of an undo.
            self.status_note = None;
        }
        self.put_toast(Toast {
            text: notice.text.clone(),
            kind: notice.kind,
            clip: None,
            undo: None,
            hold: false,
            until: None,
            near: None,
        });
        self.log.push(notice);
    }

    /// Keep the search, the selected row and the "Preview" switch of the browser in
    /// the settings, for the next start.
    fn save_browser(&mut self) {
        let result = self.settings.update(|s| self.browser.save(s));
        if let Err(text) = result {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }

    /// Run an action for the candidates. A full list tells its reason in the browser.
    fn change_candidates(&mut self, controller: &mut Controller, action: Action) {
        let list = controller.candidates_mut();
        let result = match action {
            Action::AddCandidate(key) => list.add(vec![key]),
            Action::RemoveCandidate(key) => list.remove(&key).map(|_| ()),
            Action::RestoreCandidates(keys) => list.restore(keys),
            Action::ClearCandidates => list.clear().map(|old| {
                let noun = if old.len() == 1 {
                    "candidate"
                } else {
                    "candidates"
                };
                self.put_toast(Toast {
                    text: format!("{} {noun} removed", old.len()),
                    kind: NoticeKind::Info,
                    clip: None,
                    undo: Some(ToastUndo::Candidates(old)),
                    hold: false,
                    until: None,
                    near: None,
                });
            }),
            _ => Ok(()),
        };
        if let Err(text) = result {
            self.browser.tell(text);
        }
        self.keep_candidates(controller);
    }

    /// The place of the work now, for a new note: the position that plays, else the start
    /// marker or the stop position, and the selected track. The grid of the Session view
    /// has no place in the song.
    fn work_place(&self, controller: &Controller) -> NotePlace {
        let grid =
            controller.source() == Source::Grid && self.shown_view() != Some(View::Arrangement);
        let marker = self.arrangement.start_marker();
        let position = controller.settings().position;
        let stopped = self.notes.stopped_place(marker, position);
        controller.note_place((!grid).then_some(stopped), self.selected_track)
    }

    /// Run an action for the monitor. Nothing here is an edit of the project.
    fn change_monitor(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        action: MonitorAction,
    ) {
        match action {
            MonitorAction::Dim(on) => controller.set_dim(on),
            MonitorAction::DimLevel(db) => controller.set_dim_db(db),
            MonitorAction::Mono(on) => controller.set_mono(on),
            MonitorAction::Reference(true) if controller.reference_file().is_none() => {
                self.open_file_dialog(ctx, DialogTarget::Reference(true));
            }
            MonitorAction::Reference(on) => {
                if let Err(text) = controller.hear_reference(on) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text,
                    });
                }
            }
            MonitorAction::ChooseFile => {
                self.open_file_dialog(ctx, DialogTarget::Reference(false));
            }
            MonitorAction::File(path) => controller.choose_reference(path),
            MonitorAction::Load => controller.load_reference(),
            MonitorAction::Seek(seconds) => controller.seek_reference(seconds),
            MonitorAction::Match(on) => controller.set_reference_match(on),
        }
    }

    /// Keep the choices of the monitor in the settings after a change, also from the
    /// console line of the palette or from a file that loaded.
    fn keep_monitor_choices(&mut self, controller: &Controller) {
        let choices = controller.monitor_choices();
        if *choices != self.settings.saved().monitor_choices() {
            self.update_settings(|s| s.set_monitor_choices(choices));
        }
    }

    /// Run an action for the notes of the project.
    fn change_notes(&mut self, ctx: &egui::Context, controller: &mut Controller, action: Action) {
        let result = match action {
            Action::AddNote(text, mut place) => {
                // The track can go away while the person types.
                place.track = place
                    .track
                    .filter(|id| controller.project().track(*id).is_some());
                controller.add_note(&text, place).map(|_| {
                    if self.notes.saved(ctx, &text) {
                        self.put_toast(Toast {
                            text: "Note saved".into(),
                            kind: NoticeKind::Info,
                            clip: None,
                            undo: None,
                            hold: false,
                            until: Some(ctx.input(|i| i.time) + NOTE_TOAST_SECONDS),
                            near: None,
                        });
                    }
                })
            }
            Action::NoteDone(id, done) => controller.set_note_done(id, done),
            Action::NoteText(id, text) => controller.set_note_text(id, &text),
            Action::RemoveNote(id) => controller
                .remove_note(id)
                .map(|note| self.show_removed_notes(vec![note])),
            Action::RemoveDoneNotes => {
                let removed = controller.remove_done_notes();
                self.show_removed_notes(removed);
                Ok(())
            }
            Action::RestoreNotes(notes) => controller.restore_notes(notes),
            Action::GoToNote(id) => controller.go_to_note(id).map(|place| {
                if let Some(track) = place.track {
                    self.select_with_keys(controller, track);
                }
                if self.shown_view() == Some(View::Arrangement) {
                    if let Some(tick) = place.position {
                        self.arrangement.reveal_tick(tick);
                    }
                    if let Some(track) = place.track {
                        self.arrangement.reveal_track(track);
                    }
                }
            }),
            _ => Ok(()),
        };
        if let Err(text) = result {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }

    /// Tell that notes are gone, with an "Undo": the undo history has no notes.
    fn show_removed_notes(&mut self, notes: Vec<sounder_model::ProjectNote>) {
        let text = match notes.len() {
            1 => "Note removed".to_owned(),
            count => format!("{count} notes removed"),
        };
        self.put_toast(Toast {
            text,
            kind: NoticeKind::Info,
            clip: None,
            undo: Some(ToastUndo::Notes(notes)),
            hold: false,
            until: None,
            near: None,
        });
    }

    /// Put changed candidates into the settings: a person, an agent or the console
    /// changed them.
    fn keep_candidates(&mut self, controller: &Controller) {
        let keys = controller.candidates().keys();
        if self.settings.saved().candidates != keys {
            self.update_settings(|s| s.candidates = keys.to_vec());
        }
    }

    /// Change the saved settings (browser state) and show an error if the file cannot be written.
    fn update_settings(&mut self, change: impl Fn(&mut crate::settings::Settings)) {
        if let Err(text) = self.settings.update(change) {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }

    /// Open the file dialog in a separate thread. The dialog blocks, the window must not.
    fn open_file_dialog(&mut self, ctx: &egui::Context, target: DialogTarget) {
        if self.dialog.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let project =
                rfd::FileDialog::new().add_filter("Sounder project", &[PROJECT_EXTENSION]);
            let audio = rfd::FileDialog::new()
                .add_filter("Audio files", AUDIO_EXTENSIONS)
                .add_filter("All files", &["*"]);
            let dialog = audio.clone();
            let files = match &target {
                DialogTarget::OpenProject => project
                    .set_title("Open a project")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::SaveProject { collect, .. } => project
                    .set_title(if *collect {
                        "Collect and save: the audio files go into the audio folder next to the project"
                    } else {
                        "Save the project"
                    })
                    .set_file_name(format!("song.{PROJECT_EXTENSION}"))
                    .save_file()
                    .map(|file| vec![file]),
                DialogTarget::Export(request) => {
                    let extension = request.file_type.extension();
                    rfd::FileDialog::new()
                        .add_filter(request.file_type.to_string(), &[extension])
                        .set_title(match request.content {
                            ExportContent::Mix | ExportContent::Track => "Export the mix",
                            ExportContent::Stems => "Export stems: the files get the track names",
                            ExportContent::SessionClips => {
                                "Export the session clips: the files get the track and clip names"
                            }
                        })
                        .set_file_name(format!("export.{extension}"))
                        .save_file()
                        .map(|file| vec![file])
                }
                DialogTarget::Relink(old) => audio
                    .set_title(format!("Find {}", old.display()))
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Slot(..) => dialog
                    .set_title("Load an audio file or a MIDI file into the clip slot")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Sample(..)
                | DialogTarget::ChainSample(..)
                | DialogTarget::PatchSample(..) => dialog
                    .set_title("Load a sample")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::SampleFolder(_) => rfd::FileDialog::new()
                    .set_title("Load a folder of samples: the file names give the notes (C3 or 60)")
                    .pick_folder()
                    .map(|folder| vec![folder]),
                DialogTarget::Impulse(_) => dialog
                    .set_title("Load an impulse response")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Kit(_, save) => {
                    let kit = rfd::FileDialog::new()
                        .add_filter("Drum kit", &[crate::kit::KIT_EXTENSION]);
                    if *save {
                        kit.set_title("Save the drum kit")
                            .set_file_name(format!("kit.{}", crate::kit::KIT_EXTENSION))
                            .save_file()
                    } else {
                        kit.set_title("Load a drum kit").pick_file()
                    }
                    .map(|file| vec![file])
                }
                DialogTarget::Reference(_) => rfd::FileDialog::new()
                    .add_filter("Songs", &["wav", "flac", "mp3"])
                    .set_title("Choose a reference song")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Tracks => dialog.set_title("Load audio and MIDI files").pick_files(),
                DialogTarget::ArrangementMidi => rfd::FileDialog::new()
                    .add_filter("MIDI file", &crate::midi_file::EXTENSIONS)
                    .set_title("Export the arrangement as a MIDI file")
                    .set_file_name("song.mid")
                    .save_file()
                    .map(|file| vec![file]),
                DialogTarget::MidiExport(_) => rfd::FileDialog::new()
                    .add_filter("MIDI file", &crate::midi_file::EXTENSIONS)
                    .set_title("Export the clip as a MIDI file")
                    .set_file_name("clip.mid")
                    .save_file()
                    .map(|file| vec![file]),
                DialogTarget::Sysex(_, export) => {
                    let sysex = rfd::FileDialog::new().add_filter("SysEx file", &["syx"]);
                    if *export {
                        sysex
                            .set_title("Export the FM6 voice as a SysEx file")
                            .set_file_name("voice.syx")
                            .save_file()
                    } else {
                        sysex
                            .set_title("Import a SysEx voice or bank as FM6 presets")
                            .pick_file()
                    }
                    .map(|file| vec![file])
                }
                DialogTarget::Wavetable(..) => rfd::FileDialog::new()
                    .add_filter("WAV wavetable", &["wav", "wave"])
                    .set_title("Import a wavetable: frames of 256 to 4096 samples, one cycle or a sample")
                    .pick_file()
                    .map(|file| vec![file]),
                DialogTarget::Zones(..) => rfd::FileDialog::new()
                    .add_filter("WAV sample", &["wav", "wave"])
                    .set_title("Import samples as zones: one file spans an octave, more files get one key each")
                    .pick_files(),
                DialogTarget::VstPreset(_, save) => {
                    let preset = rfd::FileDialog::new().add_filter("VST3 preset", &["vstpreset"]);
                    if *save {
                        preset
                            .set_title("Save the plugin state as a .vstpreset file")
                            .set_file_name("preset.vstpreset")
                            .save_file()
                    } else {
                        preset.set_title("Load a .vstpreset file").pick_file()
                    }
                    .map(|file| vec![file])
                }
            };
            // The receiver is gone only when the window closed.
            let _ = tx.send((files, target));
            ctx.request_repaint();
        });
        self.dialog = Some(rx);
    }

    /// Give the result of a closed file dialog, or `None` while it is open.
    fn poll_file_dialog(&mut self) -> Option<DialogResult> {
        let result = self.dialog.as_ref()?.try_recv();
        match result {
            Ok(result) => {
                self.dialog = None;
                Some(result)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.dialog = None;
                None
            }
        }
    }

    /// Use the files of a closed file dialog: give actions, or call the controller for project files.
    fn dialog_done(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        (files, target): DialogResult,
        actions: &mut Vec<Action>,
    ) {
        let Some(mut files) = files.filter(|f| !f.is_empty()) else {
            return;
        };
        let first = files.swap_remove(0);
        let result = match target {
            DialogTarget::Tracks => {
                files.insert(0, first);
                actions.push(Action::Load(files));
                Ok(())
            }
            DialogTarget::Slot(track, scene) => {
                actions.push(Action::LoadSlot(first, track, scene));
                Ok(())
            }
            DialogTarget::Sample(track, index) => {
                actions.push(Action::LoadSample(first, track, index));
                Ok(())
            }
            DialogTarget::Reference(hear) => {
                actions.push(Action::Listen(MonitorAction::File(first)));
                if hear {
                    actions.push(Action::Listen(MonitorAction::Reference(true)));
                }
                Ok(())
            }
            DialogTarget::ChainSample(track, chain) => {
                actions.push(Action::ChainSample(track, chain, first));
                Ok(())
            }
            DialogTarget::PatchSample(owner, slot) => {
                actions.push(Action::PatchSample(owner, slot, first));
                Ok(())
            }
            DialogTarget::SampleFolder(track) => {
                actions.push(Action::LoadSampleFolder(track, first));
                Ok(())
            }
            DialogTarget::Impulse(device) => {
                actions.push(Action::Impulse(device, Some(first)));
                Ok(())
            }
            DialogTarget::Kit(track, save) => {
                actions.push(if save {
                    Action::SaveKit(first, track)
                } else {
                    Action::LoadKit(first, track)
                });
                Ok(())
            }
            DialogTarget::OpenProject => controller.open_project(&first),
            DialogTarget::SaveProject { collect, then } => {
                let saved = if collect {
                    controller.collect_and_save(first)
                } else {
                    controller.save_project(Some(first))
                };
                saved.map(|_| {
                    if let Some(pending) = then {
                        self.run_pending(ctx, controller, pending);
                    }
                })
            }
            DialogTarget::Export(request) => {
                let path = first.with_extension(request.file_type.extension());
                controller.start_export(ExportRequest { path, ..request })
            }
            DialogTarget::Relink(old) => controller.relink(&old, first),
            DialogTarget::MidiExport(clip) => controller.export_midi_clip(clip, &first).map(|_| ()),
            DialogTarget::ArrangementMidi => controller.export_arrangement_midi(&first).map(|_| ()),
            DialogTarget::Sysex(owner, true) => controller.export_sysex(owner, &first),
            DialogTarget::Sysex(owner, false) => {
                // The new user presets show in the browser.
                self.browser.rescan();
                controller.import_sysex(owner, &first).map(|_| ())
            }
            DialogTarget::VstPreset(owner, true) => {
                controller.export_vstpreset(owner, &first.with_extension("vstpreset"))
            }
            DialogTarget::VstPreset(owner, false) => controller.import_vstpreset(owner, &first),
            DialogTarget::Wavetable(track, osc) => {
                actions.push(Action::ImportWavetable(track, osc, first));
                Ok(())
            }
            DialogTarget::Zones(track, key) => {
                files.insert(0, first);
                actions.push(Action::AddZoneFiles(track, files, key));
                Ok(())
            }
        };
        if let Err(text) = result {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
    }

    /// Do a File menu request. New and Open ask about unsaved changes first.
    fn file_request(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        request: FileRequest,
    ) {
        match request {
            FileRequest::New => self.ask_unsaved(ctx, controller, Pending::New),
            FileRequest::Open => self.ask_unsaved(ctx, controller, Pending::Open(None)),
            FileRequest::OpenPath(path) => {
                self.ask_unsaved(ctx, controller, Pending::Open(Some(path)));
            }
            FileRequest::Save if controller.project_path().is_some() => {
                if let Err(text) = controller.save_project(None) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
            FileRequest::Save | FileRequest::SaveAs => self.open_file_dialog(
                ctx,
                DialogTarget::SaveProject {
                    collect: false,
                    then: None,
                },
            ),
            FileRequest::Collect => self.open_file_dialog(
                ctx,
                DialogTarget::SaveProject {
                    collect: true,
                    then: None,
                },
            ),
            FileRequest::ExportWindow => self.file.export.open = true,
            FileRequest::NewFromTemplate(path) => {
                self.ask_unsaved(ctx, controller, Pending::Template(path));
            }
            FileRequest::SaveTemplate => self.file.template_name = Some(String::new()),
            FileRequest::LoadFiles => self.open_file_dialog(ctx, DialogTarget::Tracks),
            FileRequest::MidiWindow => self.toggle_midi_window(),
            FileRequest::Versions => {
                self.file.versions = Some(file::Versions {
                    saves: controller.versions(),
                    copies: controller.replace_copies(),
                });
            }
        }
    }

    /// Open or close the MIDI window. Opening reads the ports again.
    fn toggle_midi_window(&mut self) {
        self.show_midi = !self.show_midi;
        if self.show_midi {
            self.midi_ports = MidiPorts::read();
        }
    }

    /// Do `pending` now, or first ask about unsaved changes.
    fn ask_unsaved(&mut self, ctx: &egui::Context, controller: &mut Controller, pending: Pending) {
        if controller.is_dirty() {
            self.file.pending = Some(pending);
        } else {
            self.run_pending(ctx, controller, pending);
        }
    }

    /// Use the answer about unsaved changes.
    fn answer_unsaved(&mut self, ctx: &egui::Context, controller: &mut Controller, answer: Answer) {
        let Some(pending) = self.file.pending.take() else {
            return;
        };
        match answer {
            Answer::Cancel => {}
            Answer::Discard => self.run_pending(ctx, controller, pending),
            Answer::Save if controller.project_path().is_some() => {
                match controller.save_project(None) {
                    Ok(_) => self.run_pending(ctx, controller, pending),
                    Err(text) => self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    }),
                }
            }
            Answer::Save => self.open_file_dialog(
                ctx,
                DialogTarget::SaveProject {
                    collect: false,
                    then: Some(pending),
                },
            ),
        }
    }

    fn run_pending(&mut self, ctx: &egui::Context, controller: &mut Controller, pending: Pending) {
        match pending {
            Pending::Close => {
                self.file.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Pending::New => controller.new_default_project(),
            Pending::Version(path) => {
                if let Err(text) = controller.open_version(&path) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
            Pending::Template(path) => {
                if let Err(text) = controller.new_from_template(&path) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
            Pending::Open(None) => self.open_file_dialog(ctx, DialogTarget::OpenProject),
            Pending::Open(Some(path)) => {
                if let Err(text) = controller.open_project(&path) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
        }
    }

    /// Show the windows of the project file: export, unsaved changes, recovery and missing files.
    fn file_windows(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let default_file = if self.file.export.open {
            controller.default_export_path(self.file.export.file_type.extension())
        } else {
            PathBuf::new()
        };
        let click = file::export_window(
            ctx,
            &mut self.file.export,
            controller.export_progress(),
            controller.last_export_loudness(),
            controller.last_export_target(),
            crate::project_io::silent_pads_warning(controller.project()).as_deref(),
            &default_file,
            controller.last_export_file(),
            crate::project_io::export_threads(),
        );
        if click == Some(file::ExportClick::ShowFolder)
            && let Some(folder) = controller.last_export_file().and_then(Path::parent)
            && let Err(error) = open_folder(folder)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text: format!(
                    "Cannot open the folder {}: {error}. Open it in your file manager.",
                    folder.display()
                ),
            });
        }
        if click == Some(file::ExportClick::Midi) {
            self.open_file_dialog(ctx, DialogTarget::ArrangementMidi);
        }
        if click == Some(file::ExportClick::Cancel) {
            controller.cancel_export();
        }
        if matches!(
            click,
            Some(file::ExportClick::Start | file::ExportClick::Export)
        ) {
            let form = &self.file.export;
            let request = ExportRequest {
                path: default_file.clone(),
                file_type: form.file_type,
                format: form.format,
                dither: form.dither,
                range: form.range(),
                tail_seconds: form.tail_seconds,
                content: form.content,
                mp3: form.mp3.clone(),
                target: form.target(),
            };
            if click == Some(file::ExportClick::Export) {
                if let Some(folder) = default_file.parent()
                    && let Err(error) = std::fs::create_dir_all(folder)
                {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text: format!(
                            "Cannot make the folder {}: {error}. Use \"Choose a file…\".",
                            folder.display()
                        ),
                    });
                } else if let Err(text) = controller.start_export(request) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            } else {
                self.open_file_dialog(ctx, DialogTarget::Export(request));
            }
        }
        if let Some(version) = file::versions_window(ctx, &mut self.file.versions) {
            self.ask_unsaved(ctx, controller, Pending::Version(version));
        }
        if let Some(name) = file::template_window(ctx, &mut self.file.template_name)
            && let Err(text) = controller.save_template(&name)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
        if self.file.pending.is_some() {
            let name = controller.project_name().to_owned();
            if let Some(answer) = file::unsaved_modal(ctx, &name) {
                self.answer_unsaved(ctx, controller, answer);
            }
        }
        if let Some((project, pid)) = controller
            .open_elsewhere()
            .map(|(path, pid)| (path.to_path_buf(), pid))
            && let Some(copy) = file::elsewhere_modal(ctx, &project, pid)
            && let Err(text) = controller.answer_open_elsewhere(copy)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
        if let Some(autosave) = controller.recovery().map(PathBuf::from) {
            match file::recovery_modal(ctx, &autosave) {
                Some(true) => {
                    if let Err(text) = controller.recover() {
                        self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        });
                    }
                }
                Some(false) => controller.discard_recovery(),
                None => {}
            }
        }
        if !controller.missing_files().is_empty() {
            match file::missing_window(ctx, controller.missing_files()) {
                Some(MissingAnswer::Relink(old)) => {
                    self.open_file_dialog(ctx, DialogTarget::Relink(old));
                }
                Some(MissingAnswer::Skip) => controller.skip_missing(),
                None => {}
            }
        }
    }

    /// Ask about unsaved changes before the window closes, and keep the title up to date.
    fn watch_close_and_title(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let close = ctx.input(|input| input.viewport().close_requested());
        if close && !self.file.allow_close && controller.is_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.file.pending = Some(Pending::Close);
        }
        let dirty = controller.is_dirty();
        let title = file::title(controller.project_name(), dirty);
        if title != self.file.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.file.title = title;
        }
    }

    /// Move the meter displays to the newest engine values.
    fn update_meters(&mut self, controller: &mut Controller, seconds: f32) {
        let project = controller.project();
        let targets: Vec<ChannelTarget> = project
            .tracks()
            .iter()
            .map(|t| ChannelTarget::Track(t.id))
            .chain(
                project
                    .returns()
                    .iter()
                    .map(|r| ChannelTarget::Return(r.id)),
            )
            .chain([ChannelTarget::Master])
            .collect();
        // A removed channel leaves one meter more than channels: only then the scan.
        if self.meters.len() > targets.len() {
            self.meters.retain(|target, _| targets.contains(target));
        }
        for target in targets {
            let levels = controller
                .meters()
                .levels
                .get(&target)
                .copied()
                .unwrap_or_default();
            let sides = self.meters.entry(target).or_default();
            for (index, side) in sides.iter_mut().enumerate() {
                side.peak.update(levels.peak[index], seconds);
                side.rms.update(levels.rms[index], seconds);
            }
        }

        let newest = controller.take_recent_limiter_gain();
        let released =
            db_to_gain(gain_to_db(self.limiter_gain) + LIMITER_RELEASE_DB_PER_SECOND * seconds);
        self.limiter_gain = newest.min(released.min(1.0));
    }

    /// Give the lines between the parts of the window their color for this
    /// frame (see [`line_light`]). Tell if a count-in moves them: it needs
    /// frames, and the transport does not play yet.
    fn move_lines(&mut self, ctx: &egui::Context, controller: &Controller) -> bool {
        let saved = self.settings.saved();
        let light = saved.line_light;
        let hidden = ctx.input(|i| i.viewport().visible() == Some(false));
        let on = light.mode != LightMode::Off && !hidden;
        let heard = on.then(|| controller.heard()).flatten();
        let master = self.meters.get(&ChannelTarget::Master);
        let level = master.map_or(METER_MIN_DB, |sides| {
            sides[0].rms.level_db.max(sides[1].rms.level_db)
        });
        let now = self.start.elapsed().as_secs_f64();
        let glow = self.light.update(now, heard.as_ref(), level, &light);
        line_light::set_color(ctx, glow.map(|glow| line_light::color(glow, saved)));
        on && controller.count_in_beats() > 0
    }

    /// Turn the moving lines on or off.
    fn toggle_line_light(&mut self, ctx: &egui::Context) {
        // An agent must not change the settings of the user.
        if ui_driver::busy(ctx) {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text:
                    "Agents cannot change the settings. Turn the moving lines on or off yourself."
                        .into(),
            });
            return;
        }
        self.update_settings(|s| s.line_light.toggle());
        let on = self.settings.saved().line_light.mode != LightMode::Off;
        let text = if on {
            "The lines of the window move with the music."
        } else {
            "The lines of the window stand still."
        };
        self.add_notice(Notice {
            kind: NoticeKind::Info,
            text: text.into(),
        });
    }

    /// Tell if a meter or the limiter display moves.
    fn meters_move(&self) -> bool {
        self.limiter_gain < 1.0
            || self
                .meters
                .values()
                .flatten()
                .any(|side| side.peak.is_active() || side.rms.is_active())
    }

    /// Tell if the Delete key removes the selected track in this frame.
    ///
    /// The Delete key removes the selected track in the Session view and the
    /// mixer, and in the Arrangement view when nothing else is selected there
    /// (else it removes that). A text field with the focus gets the key first.
    fn delete_key_removes_track(&self, ctx: &egui::Context) -> bool {
        let view_allows = match self.shown_view() {
            Some(View::Session) => !self.session.has_selected_slot(),
            Some(View::Mixer) => true,
            Some(View::Arrangement) => !self.arrangement.takes_delete(),
            None => false,
        };
        view_allows
            && self.rename.is_none()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|input| input.key_pressed(Key::Delete))
    }

    /// Show the window that renames a track or a scene. Enter or OK applies the name.
    fn rename_window(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some((target, name)) = &mut self.rename else {
            return;
        };
        let mut done = false;
        let mut apply = false;
        egui::Modal::new(egui::Id::unique("rename")).show(ctx, |ui| {
            ui.heading(match target {
                RenameTarget::Track(track) => format!("Rename track {track}"),
                RenameTarget::Scene(scene) => format!("Rename scene {}", *scene + 1),
                RenameTarget::Clip(_) => "Rename clip".to_owned(),
                RenameTarget::Preset(_) => "Save preset".to_owned(),
                RenameTarget::TrackPreset(track) => format!("Save track {track} as a preset"),
            });
            let field = ui.text_edit_singleline(name);
            if matches!(target, RenameTarget::Preset(_)) {
                ui.horizontal(|ui| {
                    ui.label("Tags");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.preset_tags)
                            .hint_text("bass, warm"),
                    )
                    .hint("Words for the browser, separated by commas. The first tag is the category.");
                });
            } else {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if let RenameTarget::Scene(scene) = *target {
                ui.horizontal(|ui| {
                    for line in sounder_model::LINE_NAMES {
                        let hint = "Take this name. A name that another line has gets a number.";
                        if ui.small_button(line).hint(hint).clicked() {
                            actions.push(Action::NameScene(scene, line.to_owned()));
                            done = true;
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                apply = ui.button("OK").clicked() || enter;
                done |= ui.button("Cancel").clicked()
                    || ui.input(|input| input.key_pressed(Key::Escape));
            });
        });
        if apply {
            actions.push(match *target {
                RenameTarget::Track(track) => Action::RenameTrack(track, name.clone()),
                RenameTarget::Scene(scene) => Action::RenameScene(scene, name.clone()),
                RenameTarget::Clip(clip) => Action::RenameClip(clip, name.clone()),
                RenameTarget::TrackPreset(track) => Action::SaveTrackPreset(track, name.clone()),
                RenameTarget::Preset(owner) => Action::SavePreset(
                    owner,
                    name.clone(),
                    self.preset_tags
                        .split(',')
                        .map(|tag| tag.trim().to_lowercase())
                        .filter(|tag| !tag.is_empty())
                        .collect(),
                ),
            });
        }
        if apply || done {
            self.rename = None;
        }
    }

    /// Copy a part of the grid into the arrangement, show the Arrangement view
    /// with the new clips selected, and tell what was made.
    fn copy_grid_part(
        &mut self,
        controller: &mut Controller,
        part: &GridPart,
        place: ArrangePlace,
    ) {
        let had_song = controller.arrangement_content().is_some();
        match controller.copy_to_arrangement(part, place) {
            Ok(arranged) => {
                // A new result ends the message of the last Replace.
                self.toast = None;
                self.activate_tab(controller, View::Arrangement.tab());
                self.arrangement.clear_selection();
                self.arrangement.select_pasted(&arranged.clips);
                if arranged.lines > 0 {
                    self.arrangement
                        .show_range_soon(arranged.start, arranged.end);
                }
                let mut text = arranged.text;
                if arranged.copy.is_some() {
                    text += " The arrangement from before is in File → Versions….";
                }
                self.show_done(controller, text);
                // The message of a Replace stays longer than all others.
                let replaces = matches!(place, ArrangePlace::Replace | ArrangePlace::ReplaceNoCopy);
                if let Some(toast) = self.toast.as_mut().filter(|_| replaces && had_song) {
                    toast.hold = true;
                }
            }
            Err(ArrangeError::NoCopy(text)) => {
                self.make_song = Some(MakeSong {
                    place,
                    no_copy: Some(text),
                });
            }
            Err(ArrangeError::Other(text)) => self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            }),
        }
    }

    /// Show the question of "Make song" for a song with an arrangement: at the
    /// end, or in place of the arrangement. Enter or OK does it. A "Replace" without its
    /// copy needs a second click: Enter does not do it.
    fn make_song_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let Some(question) = &mut self.make_song else {
            return;
        };
        let Some(content) = controller.arrangement_content() else {
            self.make_song = None;
            return;
        };
        let bar = controller.tick_bar(controller.song_end());
        let (mut ok, mut done) = (false, false);
        egui::Modal::new(egui::Id::unique("make song")).show(ctx, |ui| {
            ui.set_max_width(640.0);
            let (enter, escape) =
                ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if let Some(error) = &question.no_copy {
                ui.heading("Replace without a copy?");
                ui.label(format!(
                    "Nothing changed. Sounder cannot keep a copy of the project. {error}."
                ));
                ui.label(format!(
                    "Replace removes {content}. Then only Undo brings it back, until you \
                     close the project."
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Replace without a copy").clicked() {
                        question.place = ArrangePlace::ReplaceNoCopy;
                        ok = true;
                    }
                    done = ui.button("Cancel").clicked() || escape;
                });
                return;
            }
            let place = &mut question.place;
            ui.heading("Make the song from the lines");
            ui.label("The lines go into the arrangement one after the other, each with its repeats and a locator.");
            ui.add_space(6.0);
            ui.radio_value(place, ArrangePlace::End, format!("At the end, from bar {bar}"))
                .hint("The arrangement stays. The lines come after it.");
            ui.radio_value(place, ArrangePlace::Replace, "Replace the arrangement")
                .hint("The lines start at bar 1. The clips in the Session stay.");
            // The text always has its place: a choice moves no control.
            let text = format!(
                "Replace removes {content}. Undo or File → Versions… brings it back."
            );
            if *place == ArrangePlace::Replace {
                ui.label(text);
            } else {
                ui.weak(text);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ok = ui.button("Make song").clicked() || enter;
                done = ui.button("Cancel").clicked() || escape;
            });
        });
        if ok {
            actions.push(Action::ToArrangement(GridPart::AllLines, question.place));
        }
        if ok || done {
            self.make_song = None;
        }
    }

    /// Show the Help window. A click on a key runs its shortcut.
    fn help_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        if let Some(shortcut) = self.help.show(ctx) {
            self.shortcut(ctx, shortcut, controller, actions, file_request);
        }
    }

    /// Show the "What's new" window. Closing it keeps its title in the settings.
    fn whats_new_window(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.help.whats_new) {
            self.show_whats_new = true;
            self.whats_new_all = true;
        }
        if self.settings.saved().whats_new_seen.is_empty() {
            let title = whats_new_title().to_owned();
            self.update_settings(move |s| s.whats_new_seen = title.clone());
        }
        if !self.show_whats_new {
            return;
        }
        let all = self.whats_new_all;
        let mut more = false;
        let mut open = true;
        let mut ok = ctx.input(|i| i.key_pressed(Key::Escape));
        // The window fits in the main window: the list scrolls, the OK button stays.
        let height = (ctx.content_rect().height() - 80.0).max(160.0);
        egui::Window::new("What's new")
            .open(&mut open)
            .collapsible(false)
            .default_width(520.0)
            .max_height(height)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.heading(whats_new_title());
                egui::ScrollArea::vertical()
                    .max_height(height - 90.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let lines = WHATS_NEW.lines().skip(1).filter(|l| !l.trim().is_empty());
                        let count = if all { usize::MAX } else { WHATS_NEW_SHORT };
                        for line in lines.take(count) {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("•");
                                ui.label(line);
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    if !all {
                        more = ui
                            .button("More…")
                            .hint("Show all changes. Help (F1) → \"What's new\" shows them later.")
                            .clicked();
                    }
                });
            });
        self.whats_new_all |= more;
        if !open || ok {
            self.show_whats_new = false;
            self.whats_new_all = false;
            let title = whats_new_title().to_owned();
            if self.settings.saved().whats_new_seen != title {
                self.update_settings(move |s| s.whats_new_seen = title.clone());
            }
        }
    }

    /// Show the command palette and run the command that the user chose.
    fn palette(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        let list = if self.palette.is_open() {
            let selection = commands::Selection {
                clip: self.editor.clip(),
                timeline_clip: self.arrangement.selected_clip(),
                track: self.selected_track,
                device: self.devices.selected_device(),
            };
            let mut list = commands::all(controller, selection);
            self.again.show_in(&mut list);
            list
        } else {
            Vec::new()
        };
        match self.palette.show(ctx, &list) {
            Some(palette::Choice::Run(commands::Run::Shortcut(shortcut))) => {
                self.shortcut(ctx, shortcut, controller, actions, file_request);
            }
            Some(palette::Choice::Run(commands::Run::Action(action))) => actions.push(action),
            Some(palette::Choice::Run(commands::Run::Editor(command))) => {
                self.editor.run(command);
                self.show_detail(DetailTab::Clip);
            }
            Some(palette::Choice::Console(line)) => {
                let edit = controller.last_edit();
                let result = crate::console_app::run_window_line(controller, &line);
                if result.is_ok() && controller.last_edit() != edit {
                    let label = controller.undo_label().unwrap_or_default();
                    if let Some(repeat) = again::repeat_of_line(&line, label) {
                        self.again.keep(repeat);
                    }
                }
                match result {
                    Ok(answer) if !answer.trim().is_empty() => {
                        self.console_answer = Some((line, answer));
                    }
                    Ok(_) => self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text: format!("Console: {line}"),
                    }),
                    Err(text) => self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    }),
                }
            }
            Some(palette::Choice::Run(commands::Run::Console(_))) | None => {}
        }
    }

    /// Give the loop range of "Loop this" (start and end in ticks): the
    /// selected slot clip in the Session view, else the time selection or
    /// the selected clips of the Arrangement view.
    ///
    /// # Errors
    ///
    /// Gives a message if nothing that can loop is selected.
    fn loop_this(&self, controller: &Controller) -> Result<(f64, f64), String> {
        if self.shown_view() == Some(View::Session) {
            let (track, scene) = self
                .session
                .selected_slot()
                .ok_or("Loop this: select a slot with a clip first.")?;
            let slot = controller
                .project()
                .slot(track, scene)
                .ok_or("Loop this: the selected slot is empty.")?;
            return Ok(session::slot_loop(controller, &slot.clip));
        }
        self.arrangement.loop_this(controller).ok_or_else(|| {
            "Loop this: select a time range or a clip in the Arrangement first.".to_owned()
        })
    }

    /// Give what Space plays in the shown view.
    fn view_source(&self, controller: &Controller) -> Source {
        match self.shown_view() {
            Some(View::Arrangement) => Source::Arrangement,
            Some(View::Session) => Source::Grid,
            _ => controller.source(),
        }
    }

    /// Go back to the start of the section or of the song (Shift+Space). The song
    /// plays on from there, a stopped song stays stopped. A recording keeps its place.
    fn jump_back(&mut self, controller: &Controller, actions: &mut Vec<Action>) {
        if controller.is_arrangement_recording() || controller.count_in_beats() > 0 {
            self.add_notice(Notice {
                kind: NoticeKind::Info,
                text: "Shift+Space goes to no other place during a recording. Space stops it."
                    .into(),
            });
            return;
        }
        let position = controller.settings().position;
        let plays = controller.settings().playing && controller.source() == Source::Arrangement;
        let place = if plays {
            position
        } else {
            (self.notes).stopped_place(self.arrangement.start_marker(), position)
        };
        actions.push(Action::Locate(controller.jump_back(place, plays)));
    }

    /// Give the action of a play from stop (Space and "▶ Play") in the shown
    /// view: the Arrangement view plays the arrangement, the Session view the
    /// grid, and the other views what played last. `go_on` continues from the
    /// stop position (Shift).
    fn play_action(&self, controller: &mut Controller, go_on: bool) -> Action {
        if self.view_source(controller) == Source::Grid {
            return Action::PlayGrid;
        }
        if !go_on {
            self.go_to_start_marker(controller);
        }
        Action::Play
    }

    /// Give what "●" of the transport bar and Ctrl+R do in the shown view.
    fn record_press(&self, controller: &Controller) -> session::RecordPress {
        let session = self.shown_view() == Some(View::Session);
        session::record_press(controller, &self.session, session)
    }

    /// Go to the start marker before a play or a recording from stop. The Session view
    /// does not show the marker: there the song goes on from the song position.
    fn go_to_start_marker(&self, controller: &mut Controller) {
        let stopped = !controller.wants_play() && controller.count_in_beats() == 0;
        let start = self.arrangement.start_marker();
        let shown = self.shown_view() != Some(View::Session);
        if stopped && shown && start != controller.settings().position {
            controller.locate(start);
        }
    }

    /// Do the action of a global shortcut.
    fn shortcut(
        &mut self,
        ctx: &egui::Context,
        shortcut: Shortcut,
        controller: &Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        let settings = controller.settings();
        match shortcut {
            // During a count-in the engine does not play yet: a stop ends it.
            Shortcut::PlayStop if controller.wants_play() || controller.count_in_beats() > 0 => {
                actions.push(Action::Stop);
            }
            Shortcut::PlayStop => actions.push(Action::PlayStart),
            Shortcut::JumpBack if self.view_source(controller) == Source::Grid => {
                self.shortcut(ctx, Shortcut::PlayStop, controller, actions, file_request);
            }
            Shortcut::JumpBack => self.jump_back(controller, actions),
            Shortcut::ToStart => actions.push(Action::ToStart),
            Shortcut::Record => actions.push(Action::Record),
            Shortcut::AutomationWrite => {
                actions.push(Action::AutomationWrite(!controller.automation_write()));
            }
            Shortcut::AddAutomation => match self.selected_channel() {
                Some(channel) => actions.push(Action::ChooseAutomation(channel)),
                None => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text: "Select a track first (click its header), then add the automation."
                        .into(),
                }),
            },
            Shortcut::Metronome => actions.push(Action::Metronome(!settings.metronome)),
            Shortcut::Loop => actions.push(Action::LoopEnabled(!settings.loop_enabled)),
            Shortcut::LoopThis => match self.loop_this(controller) {
                Ok((start, end)) => actions.push(Action::LoopTicks(start, end)),
                Err(text) => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text,
                }),
            },
            Shortcut::NextView => self.activate_tab(controller, self.view.next().tab()),
            Shortcut::NextTab | Shortcut::PreviousTab => {
                let step = if shortcut == Shortcut::NextTab { 1 } else { -1 };
                let tab = self.tabs.next(self.active_tab(), step);
                self.activate_tab(controller, tab);
            }
            Shortcut::Tab(number) => {
                if let Some(tab) = self.tabs.nth(usize::from(number)) {
                    self.activate_tab(controller, tab);
                }
            }
            Shortcut::CloseTab => {
                if let Some(next) = self.tabs.extra().and_then(|tab| self.tabs.close(tab)) {
                    self.activate_tab(controller, next);
                }
            }
            Shortcut::ClipEditor => {
                self.show_detail(DetailTab::Clip);
                self.editor.set_focus(true);
            }
            Shortcut::DevicesTab => self.show_detail(DetailTab::Devices),
            Shortcut::ClipSettings => {
                // The clip editor shows the selected clip: a click selects it.
                if let Some(id) = self.arrangement.selected_clip()
                    && self.shown_view() == Some(View::Arrangement)
                {
                    self.editor.open(ClipRef::Timeline(id));
                }
                self.show_detail(DetailTab::Clip);
            }
            Shortcut::NextDetailTab => {
                self.next_detail_tab();
            }
            Shortcut::DetailArea => {
                let hidden = self.detail_state().hidden;
                self.set_detail_hidden(!hidden);
            }
            Shortcut::KeyboardPiano => self.keyboard.enabled = !self.keyboard.enabled,
            Shortcut::KeysInScale => match controller.keys_scale() {
                Ok(_) => self.update_settings(|s| s.keys_in_scale = !s.keys_in_scale),
                Err(reason) => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text: reason.into(),
                }),
            },
            Shortcut::Undo => actions.push(Action::Undo),
            Shortcut::Redo => actions.push(Action::Redo),
            Shortcut::New => *file_request = Some(FileRequest::New),
            Shortcut::Open => *file_request = Some(FileRequest::Open),
            Shortcut::Save => *file_request = Some(FileRequest::Save),
            Shortcut::SaveAs => *file_request = Some(FileRequest::SaveAs),
            Shortcut::Export => *file_request = Some(FileRequest::ExportWindow),
            Shortcut::LoadFiles => actions.push(Action::OpenFileDialog),
            Shortcut::AddAudioTrack => {
                actions.push(Action::AddTrack(NewTrack::Audio, self.selected_track));
            }
            Shortcut::AddSynthTrack => {
                actions.push(Action::AddDefaultMidiTrack(self.selected_track));
            }
            Shortcut::AddInstrument => {
                let goal = SoundGoal::Add(self.selected_track);
                actions.push(Action::ChooseSound(goal));
            }
            Shortcut::AddReturn => actions.push(Action::AddReturn),
            Shortcut::AddScene => actions.push(Action::AddScene),
            Shortcut::StopAllClips => actions.push(Action::StopClips(None)),
            Shortcut::BackToArrangement => actions.push(Action::BackToArrangement),
            // The zoom keys belong to the patch graph under the pointer.
            Shortcut::ZoomIn if patch_editor::ask_zoom(ctx, ZoomRequest::In) => {}
            Shortcut::ZoomOut if patch_editor::ask_zoom(ctx, ZoomRequest::Out) => {}
            Shortcut::ZoomToFit if patch_editor::ask_zoom(ctx, ZoomRequest::Fit) => {}
            Shortcut::ZoomToSelection if patch_editor::ask_zoom(ctx, ZoomRequest::Selection) => {}
            Shortcut::ZoomIn => self.arrangement.zoom_in(),
            Shortcut::ZoomOut => self.arrangement.zoom_out(),
            Shortcut::ZoomToFit => self.arrangement.zoom_to_fit(controller),
            Shortcut::ZoomToSelection => self.arrangement.zoom_to_selection(controller),
            Shortcut::CaptureMidi => actions.push(Action::CaptureMidi),
            Shortcut::AddLocator => {
                actions.push(Action::AddLocator(controller.settings().position))
            }
            Shortcut::NextLocator => actions.push(Action::JumpLocator(true)),
            Shortcut::PreviousLocator => actions.push(Action::JumpLocator(false)),
            Shortcut::NextClip => self.go_to_clip(ctx, controller, true),
            Shortcut::PreviousClip => self.go_to_clip(ctx, controller, false),
            Shortcut::Again => actions.push(Action::Again(false)),
            Shortcut::AgainNext => actions.push(Action::Again(true)),
            Shortcut::Browser => {
                let show = !self.settings.saved().show_browser;
                self.update_settings(move |s| s.show_browser = show);
            }
            Shortcut::Search => {
                self.update_settings(|s| s.show_browser = true);
                self.browser.focus_search();
            }
            Shortcut::Settings => self.settings.toggle(controller),
            Shortcut::Help => self.help.open = !self.help.open,
            Shortcut::Palette => self.palette.toggle(),
            Shortcut::InfoView => {
                let show = !self.settings.saved().show_info;
                self.update_settings(move |s| s.show_info = show);
            }
            Shortcut::Mappings => self.show_mappings = !self.show_mappings,
            Shortcut::History => self.show_history = !self.show_history,
            Shortcut::ParkNote => self.notes.park(ctx, self.work_place(controller)),
            Shortcut::Notes => self.notes.open = !self.notes.open,
            Shortcut::Dim => actions.push(Action::Listen(MonitorAction::Dim(!controller.dim()))),
            Shortcut::Mono => {
                actions.push(Action::Listen(MonitorAction::Mono(!controller.mono())));
            }
            Shortcut::Reference => {
                let on = !controller.hears_reference();
                actions.push(Action::Listen(MonitorAction::Reference(on)));
            }
            Shortcut::AgentPanel => {
                if self.tabs.contains(ViewTab::Agent) {
                    self.activate_tab(controller, ViewTab::Agent);
                } else {
                    self.agents.show_panel = !self.agents.show_panel;
                }
            }
            Shortcut::FullScreen => window_state::toggle_fullscreen(ctx),
            Shortcut::LineLight => self.toggle_line_light(ctx),
            Shortcut::InterfaceLarger => self.set_zoom(ctx, |zoom| zoom + ZOOM_STEP),
            Shortcut::InterfaceSmaller => self.set_zoom(ctx, |zoom| zoom - ZOOM_STEP),
            Shortcut::InterfaceReset => self.set_zoom(ctx, |_| 1.0),
        }
    }

    /// Change the interface size, use it in the window and save it.
    fn set_zoom(&mut self, ctx: &egui::Context, change: impl Fn(f32) -> f32) {
        let zoom = crate::settings::clamp_zoom(change(self.settings.saved().zoom));
        self.update_settings(move |s| s.zoom = zoom);
        settings::apply_interface(ctx, self.settings.saved());
        self.add_notice(Notice {
            kind: NoticeKind::Info,
            text: format!("Interface size {:.0} %.", zoom * 100.0),
        });
    }

    fn status_bar(&mut self, ui: &mut Ui, controller: &mut Controller) {
        // The buttons first, from the right: they stay in the window, and the
        // texts on the left are cut when the window is narrow.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.status_buttons(ui, controller);
            line_light::separator(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                // A text that does not fit ends at the buttons, not under them.
                ui.shrink_clip_rect(ui.max_rect());
                self.status_texts(ui, controller);
            });
        });
    }

    /// Show the texts of the status bar: the device, the load, the keys, the
    /// tool, the selection and the last message.
    fn status_texts(&mut self, ui: &mut Ui, controller: &mut Controller) {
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
                            device.name,
                            device.id,
                            device.sample_rate,
                            device.format,
                            device.channels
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
        line_light::separator(ui);
        let load = controller.cpu_load();
        let threads = controller.threads();
        let text = load.status_text(threads);
        let color =
            engine_load::level_color(ui, load.level(Instant::now()), ui.visuals().text_color());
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
        line_light::separator(ui);
        engine_load::underruns(ui, controller, &mut self.engine_load);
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
        distortion_panel::solo_status(ui, controller);
        compressor_panel::listen_status(ui, controller);
        line_light::separator(ui);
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
                if let Some(track) = self.selected_track.filter(|_| !pinned) {
                    let _ = controller.set_keys_track(track);
                }
                ui.close();
            }
        });
        let now = ui.input(|input| input.time);
        self.status_note = self.status_note.take().filter(|note| note.until > now);
        // A note takes the place of the texts at the end: a window of a usual width
        // has no room for both.
        if self.status_note.is_none() {
            self.edit_key_texts(ui, controller);
        }
        let tool = if controller.learn_waiting().is_some() {
            Some("MIDI learn: move a controller")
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
    fn status_buttons(&mut self, ui: &mut Ui, controller: &Controller) {
        if ui.button("Help").hint("F1").clicked() {
            self.help.open = !self.help.open;
        }
        if ui.button("Settings").hint("Ctrl+,").clicked() {
            self.settings.toggle(controller);
        }
        self.agents.status(ui);
        if ui.button("Messages").clicked() {
            self.show_log = !self.show_log;
        }
        let show_info = self.settings.saved().show_info;
        if ui
            .selectable_label(show_info, "Info")
            .hint("Show or hide the info view (F2)")
            .clicked()
        {
            self.update_settings(move |s| s.show_info = !show_info);
        }
        if ui
            .selectable_label(self.show_history, "History")
            .hint("The undo history: go back to an earlier state (Ctrl+H)")
            .clicked()
        {
            self.show_history = !self.show_history;
        }
        let mapping =
            controller.learn_waiting().is_some() || controller.key_learn_waiting().is_some();
        let label = if mapping { "Mappings …" } else { "Mappings" };
        if ui
            .selectable_label(self.show_mappings, label)
            .hint("All MIDI connections and key mappings (Ctrl+Shift+M)")
            .clicked()
        {
            self.show_mappings = !self.show_mappings;
        }
        if ui
            .button("Commands")
            .hint("Find and run any command (Ctrl+Shift+P)")
            .clicked()
        {
            self.palette.toggle();
        }
    }

    /// Show a short message with an "Open" link to a clip for some seconds.
    fn show_toast(&mut self, text: String, clip: ClipRef) {
        self.put_toast(Toast {
            text,
            kind: NoticeKind::Info,
            clip: Some(clip),
            undo: None,
            hold: false,
            until: None,
            near: None,
        });
    }

    /// Select a new device in the device panel and scroll to it, if it is in a channel chain.
    fn select_new_device(&mut self, controller: &Controller, id: DeviceId) {
        if let Some((sounder_model::ChainRef::Channel(target), _)) =
            controller.project().device_place(id)
        {
            self.devices.select_device(target, id);
        }
    }

    /// Show the result of an edit with an "Undo" button for exactly this edit.
    fn show_done(&mut self, controller: &Controller, text: String) {
        self.put_toast(Toast {
            text,
            kind: NoticeKind::Info,
            clip: None,
            undo: controller.last_edit().map(ToastUndo::Edit),
            hold: false,
            until: None,
            near: None,
        });
    }

    /// Show a toast now, or after the toast that holds its place.
    fn put_toast(&mut self, toast: Toast) {
        if self.toast.as_ref().is_some_and(|now| now.hold) {
            self.next_toast = Some(toast);
        } else {
            self.toast = Some(toast);
        }
    }

    /// Run a copy, a cut or a time range edit and show its result.
    fn run_clipboard(&mut self, controller: &mut Controller, action: Action) {
        let signature = controller.settings().time_signature;
        let result = match action {
            Action::CopyClips(ids) => controller.copy_clips(&ids).map(|n| {
                format!(
                    "Copied {}. Ctrl+V pastes at the insert marker.",
                    clips_word(n)
                )
            }),
            Action::CutClips(ids) => controller.cut_clips(&ids).map(|n| {
                self.arrangement.clear_selection();
                format!("Cut {}. Ctrl+V pastes at the insert marker.", clips_word(n))
            }),
            Action::Range(edit, tracks, start, end) => {
                let bars = format!("({})", bars_text(end - start, signature));
                match edit {
                    RangeEdit::Copy => controller
                        .copy_range(&tracks, start, end)
                        .map(|n| format!("Copied {} {bars}. Ctrl+V pastes them.", clips_word(n))),
                    RangeEdit::Cut => controller.cut_range(&tracks, start, end).map(|n| {
                        self.arrangement.clear_selection();
                        format!("Cut {} {bars}. Ctrl+V pastes them.", clips_word(n))
                    }),
                    RangeEdit::Delete => {
                        controller.delete_range(&tracks, start, end);
                        self.arrangement.clear_selection();
                        Ok(format!("Deleted the time selection {bars}."))
                    }
                    RangeEdit::InsertTime => {
                        controller.insert_time(&tracks, start, end - start);
                        Ok(format!("Inserted silence {bars}."))
                    }
                    RangeEdit::DeleteTime => {
                        if controller.delete_time(start, end) {
                            self.arrangement.clear_selection();
                            Ok(format!(
                                "Deleted the time {bars} on all tracks. The later clips, \
                                 automation and locators moved earlier."
                            ))
                        } else {
                            Err(format!(
                                "Delete time: nothing comes after the time selection {bars}."
                            ))
                        }
                    }
                    RangeEdit::Duplicate => {
                        controller.duplicate_range(&tracks, start, end).map(|ids| {
                            self.arrangement.move_range(end - start);
                            format!("Duplicated {} {bars}.", clips_word(ids.len()))
                        })
                    }
                }
            }
            Action::CutDevice(id) => controller
                .cut_device(id)
                .map(|name| format!("Cut {name}. Ctrl+V pastes it into a device chain.")),
            _ => return,
        };
        match result {
            Ok(text) => self.show_done(controller, text),
            Err(text) => self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            }),
        }
    }

    /// Show a status bar text for an edit key that did nothing in this frame:
    /// the frame made no action and a view or the device panel has the keys.
    fn note_idle_keys(&mut self, ctx: &egui::Context, controller: &Controller) {
        let browser_keys = self.browser.takes_keys() && !self.settings.saved().browser_window;
        if ctx.egui_wants_keyboard_input() || browser_keys || self.editor.takes_keys() {
            return;
        }
        let pressed = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => edit_key(*key, modifiers.command),
                _ => None,
            })
        });
        let full = controller.clipboard_text().is_some() || controller.has_slot_clipboard();
        let text = pressed.and_then(|key| match (key, self.selected_bus) {
            (EditKey::Delete, Some(ChannelTarget::Return(_))) => {
                Some("Delete: right-click the return track to delete it.")
            }
            (EditKey::Delete, Some(_)) => Some("Delete: the master stays."),
            _ => idle_key_text(key, full),
        });
        if let Some(text) = text {
            self.status_note = Some(StatusNote {
                text: text.to_owned(),
                warns: true,
                until: ctx.input(|input| input.time) + KEY_NOTE_SECONDS,
            });
        }
    }

    /// Keep the widget that got a click in this frame, for the place of a toast.
    fn note_click(&mut self, ctx: &egui::Context) {
        let clicked = ctx.interaction_snapshot(|snapshot| snapshot.clicked);
        if let Some(response) = clicked.and_then(|id| ctx.read_response(id)) {
            self.last_click = Some((response.rect, ctx.input(|input| input.time)));
        }
    }

    /// Show the toast in the `view`, next to the widget of its action or at the bottom
    /// right. It never leaves the view, so it covers no device panel, transport or status
    /// bar. The "Open" link opens its clip, the "Undo" button takes back its edit. A click
    /// on a toast without them opens the messages. An error gets a red frame around its
    /// widget for a short time.
    fn toast_area(
        &mut self,
        ctx: &egui::Context,
        view: egui::Rect,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let now = ctx.input(|input| input.time);
        self.flash_frame(ctx, now);
        // An "Undo" takes back only its own edit: it goes away with the next edit.
        if let Some(toast) = &mut self.toast
            && let Some(ToastUndo::Edit(edit)) = toast.undo
            && Some(edit) != controller.last_edit()
        {
            toast.undo = None;
            if toast.hold {
                self.toast = None;
            }
        }
        self.toast = self.toast.take().or_else(|| self.next_toast.take());
        let Some(toast) = &mut self.toast else {
            return;
        };
        if toast.until.is_none() {
            toast.near = self
                .last_click
                .filter(|(_, time)| now - time <= ACTION_SECONDS)
                .map(|(rect, _)| rect);
            if let (Some(rect), NoticeKind::Error) = (toast.near, toast.kind) {
                self.flash = Some((rect, now + FLASH_SECONDS));
            }
        }
        let until = *toast.until.get_or_insert(now + toast.seconds());
        if until <= now {
            self.toast = None;
            return;
        }
        let toast = toast.clone();
        let mut close = false;
        let mut open_log = false;
        let room = view.shrink(TOAST_MARGIN);
        let (pivot, position) = match toast.near {
            Some(rect) => toast_place(rect, room),
            None => (egui::Align2::RIGHT_BOTTOM, room.right_bottom()),
        };
        let area = egui::Area::new(egui::Id::unique("toast"))
            .order(Order::Foreground)
            .pivot(pivot)
            .fixed_pos(position)
            .constrain_to(room);
        area.show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style());
            let inner = room.size() - frame.total_margin().sum();
            frame.show(ui, |ui| {
                // A long text scrolls in a low view: the buttons stay in the view. No
                // `horizontal`: its height of one row is the most for a scroll area.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                    let notice = Notice {
                        kind: toast.kind,
                        text: toast.text.clone(),
                    };
                    let palette = theme::Palette::of_ui(ui);
                    let text = egui::Label::new(notice_text(&notice, &palette)).wrap();
                    let label = egui::ScrollArea::vertical()
                        .max_width(TOAST_WIDTH.min(inner.x - TOAST_BUTTONS))
                        .max_height(inner.y)
                        .min_scrolled_height(0.0)
                        .show(ui, |ui| ui.add(text.sense(egui::Sense::click())))
                        .inner;
                    match toast.clip {
                        Some(clip) => {
                            if ui.link("Open").clicked() {
                                actions.push(Action::OpenEditor(clip));
                                close = true;
                            }
                        }
                        None if toast.undo.is_some() => {
                            if ui.button("Undo").clicked() {
                                actions.extend(toast.undo.map(ToastUndo::action));
                                close = true;
                            }
                        }
                        None => {
                            if label.on_hover_text("Click to see all messages").clicked() {
                                open_log = true;
                                close = true;
                            }
                        }
                    }
                    close |= ui.small_button("×").clicked();
                });
            });
        });
        self.show_log |= open_log;
        if close {
            self.toast = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
        }
    }

    /// Paint the red frame around the widget of the last error while it lasts.
    fn flash_frame(&mut self, ctx: &egui::Context, now: f64) {
        let Some((rect, until)) = self.flash else {
            return;
        };
        if until <= now {
            self.flash = None;
            return;
        }
        let painter = ctx.layer_painter(LayerId::new(
            Order::Foreground,
            egui::Id::unique("error frame"),
        ));
        painter.rect_stroke(
            rect.expand(2.0),
            3.0,
            egui::Stroke::new(2.0, theme::Palette::of_ctx(ctx).error),
            egui::StrokeKind::Outside,
        );
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    }

    /// Show the printed answer of the last console line of the palette.
    fn console_window(&mut self, ctx: &egui::Context) {
        let Some((line, answer)) = &self.console_answer else {
            return;
        };
        let mut open = true;
        egui::Window::new(format!("> {line}"))
            .id(egui::Id::unique("console answer"))
            .open(&mut open)
            .default_size([560.0, 320.0])
            .show(ctx, |ui| {
                egui::ScrollArea::both().show(ui, |ui| {
                    ui.label(egui::RichText::new(answer).monospace());
                });
            });
        if !open {
            self.console_answer = None;
        }
    }

    /// Show the "Messages" window while it is open.
    fn log_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_log;
        self.log.window(ctx, &mut open);
        self.show_log = open;
    }
}

/// The titles of the floating windows that Escape closes.
const FLOATING_WINDOWS: [&str; 8] = [
    "Help",
    "Messages",
    "Settings",
    "Undo history",
    notes::TITLE,
    monitor::TITLE,
    "Mappings",
    "MIDI",
];

/// Give the ID of the area of the floating window `title`, as `egui::Window` makes it.
fn window_id(title: &str) -> egui::Id {
    egui::Id::unique(Some(title))
}

/// Give the plugin scan text of the status bar, for example "Plugins: 12 of 50 scanned".
fn plugin_scan_text(progress: Option<&crate::controller::ScanState>) -> String {
    progress.map_or_else(
        || "Plugins: finding the files…".to_owned(),
        |p| format!("Plugins: {} of {} scanned", p.done, p.total),
    )
}

/// Give the times of the transport bar and the state of the Play button.
fn play_state(controller: &Controller) -> transport::PlayState {
    let timeline = controller.tempo_timeline_48k();
    let seconds = |ticks: f64| timeline.ticks_to_samples(ticks) / 48_000.0;
    let settings = controller.settings();
    let (ticks, tempo) = (controller.play_position(), controller.play_tempo());
    let position = if controller.is_grid_playing() {
        // The grid has one tempo and no place on the timeline.
        ticks / f64::from(TICKS_PER_QUARTER) * 60.0 / tempo
    } else {
        seconds(ticks)
    };
    transport::PlayState {
        position,
        ticks,
        tempo,
        signature: controller.play_signature(),
        length: seconds(controller.project().arrangement_end(settings.tempo)),
        waits: controller.play_waits(Instant::now()),
    }
}

/// Give the short audio text of the status bar, for example "48 kHz · 240".
fn audio_text(sample_rate: u32, block_size: Option<u32>) -> String {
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

/// Tell if a text field has the keyboard focus.
fn text_field_focused(ctx: &egui::Context) -> bool {
    ctx.memory(|memory| memory.focused())
        .is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some())
}

fn tab_keys_id() -> egui::Id {
    egui::Id::unique("sounder held tab keys")
}

/// Hold the Tab keys of the next frame back from egui when no text field has
/// the focus, and remove the focus of another widget.
///
/// egui moves the keyboard focus with Tab, and then the next Tab does not
/// reach the views (D18 in the plan). The frame gives the keys back to the
/// input after egui moved the focus. The input hook of the app and the window
/// tools of agents call this function.
pub(super) fn hold_tab_keys(ctx: &egui::Context, events: &mut Vec<egui::Event>) {
    if text_field_focused(ctx)
        || !events
            .iter()
            .any(|event| matches!(event, egui::Event::Key { key: Key::Tab, .. }))
    {
        return;
    }
    let (tab, other): (Vec<_>, Vec<_>) = std::mem::take(events)
        .into_iter()
        .partition(|event| matches!(event, egui::Event::Key { key: Key::Tab, .. }));
    *events = other;
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<egui::Event>>(tab_keys_id())
            .extend(tab);
    });
    if let Some(id) = ctx.memory(|memory| memory.focused()) {
        ctx.memory_mut(|memory| memory.surrender_focus(id));
    }
}

impl eframe::App for SounderApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if !ctx.egui_wants_keyboard_input() {
            clipboard_events_to_keys(&mut raw_input.events);
        }
        raw_input.events.append(&mut self.menu_keys);
        hold_tab_keys(ctx, &mut raw_input.events);
        self.copy_key |= raw_input.events.iter().any(|event| {
            matches!(event, egui::Event::Key { key: Key::C | Key::X, pressed: true, modifiers, .. }
                if modifiers.command)
        });
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // The Tab keys come back after egui moved the focus (see `hold_tab_keys`).
        if let Some(mut keys) =
            ctx.data_mut(|data| data.remove_temp::<Vec<egui::Event>>(tab_keys_id()))
        {
            ctx.input_mut(|input| input.events.append(&mut keys));
        }
        wheel::watch(&ctx, self.settings.saved().wheel_knobs);
        self.notes.take_field_keys(&ctx);
        self.automation.take_keys(&ctx);
        self.sounds.take_keys(&ctx);
        track_name::take_escape(&ctx);
        let Some(mut controller) = self.controller.take() else {
            return;
        };

        let now = Instant::now();
        let seconds = now.duration_since(self.last_frame).as_secs_f32().min(0.5);
        self.last_frame = now;

        if !controller.has_surface_waker() {
            let waker = ctx.clone();
            controller.set_surface_waker(std::sync::Arc::new(move || waker.request_repaint()));
        }
        if self.wake_watch.is_none() {
            self.wake_watch = wake_watch::WakeWatch::start(ctx.clone(), controller.wake());
        }
        controller.note_selected_track(self.selected_track);
        controller.tick();
        for notice in controller.take_notices() {
            self.add_notice(notice);
        }
        self.agents.sync(&ctx, self.settings.saved());
        let polled = self.agents.poll(&ctx, &mut controller);
        for notice in polled.notices {
            self.add_notice(notice);
        }
        // The input of the window tools comes in the input hook of this frame.
        self.agent_input = ui_driver::busy(&ctx);
        if let Some(view) = polled.view {
            self.agent_input = true;
            self.activate_tab(&controller, view.tab());
        }
        let loaded = controller.project_loads() != self.project_loads;
        if loaded {
            self.save_project_view();
        }
        self.sync_tabs(&controller);
        self.follow_project_view(&mut controller, loaded);
        // A jump of the song moves the start marker: Space starts there.
        if let Some(position) = controller.take_located() {
            self.arrangement.set_start_marker(position);
        }
        let pauses = self.settings.saved().space_starts_at == SpaceStart::PlayPosition;
        self.arrangement.follow_song(&controller, pauses);
        let (playing, marker) = (
            controller.settings().playing,
            self.arrangement.start_marker(),
        );
        self.notes.follow_marker(playing, marker);
        if loaded {
            self.added.clear();
            track_name::close(&ctx);
            self.notes.new_project();
            self.again.new_project();
            // An "Undo" must not put the notes of the old project into this one.
            for toast in [&mut self.toast, &mut self.next_toast] {
                toast.take_if(|t| matches!(t.undo, Some(ToastUndo::Notes(_))));
            }
        }
        self.follow_new_tracks(&mut controller);
        // The window tools act like the mouse: an agent must not change the
        // settings, for example the folders that agents can use.
        if self.settings.open && ui_driver::busy(&ctx) {
            self.settings.open = false;
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text: "Agents cannot use the Settings window. Change the settings yourself.".into(),
            });
        }
        if let Some(&(track, scene)) = controller.take_recorded_slots().last()
            && self.settings.saved().open_recorded_clip
        {
            self.editor.open(ClipRef::Slot(track, scene));
            self.show_detail(DetailTab::Clip);
        }
        self.update_meters(&mut controller, seconds);
        let counts_in = self.move_lines(&ctx, &controller);
        self.escape_closes_window(&ctx);
        if let Some(state) = self.window_watch.update(&ctx) {
            self.update_settings(move |s| s.window = Some(state));
        }
        if self.browser.save_due(&ctx, self.settings.saved()) {
            self.save_browser();
        }
        self.keep_candidates(&controller);
        self.keep_monitor_choices(&controller);

        self.watch_close_and_title(&ctx, &mut controller);
        // A removed track (also by undo) is not selected.
        self.selected_track = self
            .selected_track
            .filter(|id| controller.project().track(*id).is_some());
        self.selected_bus = self
            .selected_bus
            .filter(|target| controller.project().channel(*target).is_some());
        let mut actions = Vec::new();
        if let Some(track) = controller.take_surface_select() {
            actions.push(Action::SelectTrack(track));
        }
        if let Some(result) = self.poll_file_dialog() {
            self.dialog_done(&ctx, &mut controller, result, &mut actions);
        }
        let mut file_request = self.system_file.take().map(FileRequest::OpenPath);
        let (mut dropped, drop_position) = ctx.input(|input| {
            let files: Vec<PathBuf> = input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .collect();
            (files, input.pointer.latest_pos())
        });
        // An idea comes at any time, also while another text field has the keys.
        if ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_shortcut(&shortcuts::PARK_NOTE))
        {
            self.notes.park(&ctx, self.work_place(&controller));
        }
        if !ctx.egui_wants_keyboard_input() {
            if self.window_focus == Some(notes::TITLE) {
                // Before the shortcuts: Space sets a note to done and starts no song.
                self.notes.take_window_keys(&ctx, &controller, &mut actions);
            }
            if self.window_focus == Some(monitor::TITLE) {
                self.monitor
                    .take_window_keys(&ctx, &controller, &mut actions);
            }
            patch_editor::hold_keys(&ctx);
            // Mapped keys and a waiting key mapping get the keys before the
            // shortcuts and the piano.
            for key in mapped_keys(&ctx, &controller) {
                actions.push(Action::PressKey(key));
            }
            // The clip editor with the keys takes Tab and Shift+Tab before the
            // views, and the browser list takes Space for its preview.
            let own: &[_] = if self.editor.takes_keys() {
                &clip_editor::OWN_KEYS
            } else if self.browser.takes_keys() && !self.settings.saved().browser_window {
                &browser::OWN_KEYS
            } else {
                &[]
            };
            for shortcut in ctx.input_mut(|input| shortcuts::pressed(input, own)) {
                self.shortcut(&ctx, shortcut, &controller, &mut actions, &mut file_request);
            }
            if ctx.input(|input| input.key_pressed(Key::Escape))
                && (controller.learn_waiting().is_some()
                    || controller.key_learn_waiting().is_some())
            {
                actions.push(Action::CancelLearn);
            }
        }
        if controller.modulation_mapping().is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            actions.push(Action::ModulationMap(None));
        }
        // The computer keyboard: notes for the keys track and the armed tracks. A text field gets
        // the keys first. Without the keys, the held notes end.
        let in_scale = self.settings.saved().keys_in_scale && !controller.keys_play_pads();
        self.keyboard.scale = controller.keys_scale().ok().filter(|_| in_scale);
        let focused = ctx.input(|input| input.focused);
        let notes = if let Some(keys) = self.sounds.note_keys().filter(|_| focused) {
            // The person plays the sound that the window "Add instrument" tries.
            self.keyboard.handle(keys)
        } else if !focused || !self.keyboard.enabled || ctx.egui_wants_keyboard_input() {
            self.keyboard.release_all()
        } else {
            let events = ctx.input(|input| input.events.clone());
            self.keyboard.handle(&events)
        };
        actions.extend(notes.into_iter().map(|note| match note {
            KeyNote::On(pitch, velocity) => Action::NoteOn(pitch, velocity),
            KeyNote::Off(pitch) => Action::NoteOff(pitch),
        }));
        // The piano strip of the instrument box shows the octave and the held keys.
        let keys_state = instrument::KeysState {
            octave: self.keyboard.octave(),
            octaves: self.keyboard.octaves(),
            scale: self.keyboard.scale.filter(|_| self.keyboard.enabled),
            velocity: self.keyboard.velocity(),
            held: self.keyboard.held_notes(),
        };
        ctx.data_mut(|d| d.insert_temp(instrument::keys_state_id(), keys_state));
        drums::set_open_clip(&ctx, self.editor.clip());

        let transport_rect = line_light::show_panel(egui::Panel::top("transport"), ui, |ui| {
            let mut menu_keys = Vec::new();
            let mut view_choice = None;
            let zoom = self.settings.saved().zoom;
            let detail_shown = !self.detail_state().hidden;
            let light = self.settings.saved().line_light.mode != LightMode::Off;
            let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            if let Some(request) = file::menu(ui, &mut self.file, |ui| {
                menu_keys = edit_menu(ui, self.again.last(), &mut actions);
                view_choice = view_menu(ui, zoom, (fullscreen, detail_shown, light));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.notes.button(ui, &controller);
                    self.monitor
                        .buttons(ui, &controller, self.settings.saved(), &mut actions);
                    engine_load::show(ui, &controller, &mut self.engine_load, &mut actions);
                });
            }) {
                file_request = Some(request);
            }
            self.menu_keys.extend(menu_keys);
            if let Some(shortcut) = view_choice {
                self.shortcut(&ctx, shortcut, &controller, &mut actions, &mut file_request);
            }
            let automation = transport::RecordButtons {
                arrangement: controller.is_arrangement_recording(),
                write: controller.automation_write(),
                latch: controller.automation_latch(),
                overrides: controller.has_automation_overrides(),
                overdub: controller.overdub(),
                count_in: controller.count_in(),
                count_in_beats: controller.count_in_beats(),
                punch: controller.punch(),
                can_capture: controller.can_capture(),
                quantization: controller.record_quantization(),
                all_passes: controller.loop_record_all_passes(),
                open_recorded_clip: self.settings.saved().open_recorded_clip,
            };
            transport::show(
                ui,
                controller.settings(),
                controller.project().song().scale,
                automation,
                &self.record_press(&controller),
                play_state(&controller),
                &mut actions,
            );
            ui.add_space(4.0);
        })
        .response
        .rect;
        self.notes.show_park(&ctx, &controller, &mut actions);
        let status = line_light::show_panel(egui::Panel::bottom("status"), ui, |ui| {
            self.status_bar(ui, &mut controller);
        });
        if self.settings.saved().show_info {
            let times = self.settings.saved().show_frame_times || self.frame_stats.is_some();
            let meter = times.then(|| self.frame_meter.text());
            info::panel(
                ui,
                self.info_text.as_deref(),
                self.info_area,
                meter.as_deref(),
            );
        }
        if let Some(startup) = self.startup.take() {
            if let Some((track, pad)) = startup.swap_pad {
                let place = Place::Pad(track, pad);
                let name = controller.chain_name(sounder_model::ChainRef::Pad(track, pad));
                self.devices
                    .show_channel(sounder_engine::ChannelTarget::Track(track));
                self.show_detail(DetailTab::Devices);
                self.hot_swap(&mut controller, place, name);
            }
            if startup.again
                && let Some(clip) = startup.find_clip(&controller)
            {
                self.show_clip(&controller, clip);
                self.again
                    .keep(again::Repeat::notes(clip_editor::NoteCommand::OCTAVE_UP));
                self.run_again(&ctx, &mut controller, false);
            }
            if let Some((minutes, file)) = &startup.monitor {
                controller.listen_for(*minutes);
                controller.set_dim(true);
                if let Some(file) = file {
                    controller.choose_reference(file.clone());
                }
            }
            if let Some(text) = &startup.browse {
                let search = text.strip_suffix(":try");
                if search.is_some() {
                    self.browser.try_first();
                }
                if let Some(search) = text.strip_suffix(":compare") {
                    self.browser.set_search(search);
                    self.browser.toggle_compare();
                } else {
                    self.browser.set_search(search.unwrap_or(text));
                    self.browser.select_first();
                }
            }
            let clip = startup.find_clip(&controller);
            if let Some(clip) = clip {
                self.editor.open(clip);
                self.show_detail(DetailTab::Clip);
                if let ClipRef::Timeline(id) = clip {
                    self.arrangement.select_clip(id);
                }
                if let (Some(page), ClipRef::Slot(track, _)) = (startup.synth_page, clip) {
                    synth_panel::set_page(&ctx, track, page);
                    synth_ui::set_plugin_page(&ctx, track, page);
                    self.devices
                        .show_channel(sounder_engine::ChannelTarget::Track(track));
                    self.show_detail(DetailTab::Devices);
                }
                if let (Some(rail), ClipRef::Slot(track, _)) = (&startup.kit_rail, clip) {
                    let owner = crate::controller::mods::ModOwner::Track(track);
                    match sounder_modkit::Source::parse(rail) {
                        Some(source) => source_rail::arm(&ctx, owner, source),
                        None => source_rail::set_folded(&ctx, owner, rail == "folded"),
                    }
                }
                if let (Some(search), ClipRef::Slot(track, _)) = (&startup.presets, clip) {
                    let owner = sounder_plugin::Owner::Instrument(track);
                    synth_header::open_browser(&ctx, owner, search);
                    self.devices
                        .show_channel(sounder_engine::ChannelTarget::Track(track));
                    self.show_detail(DetailTab::Devices);
                }
                if let (Some(osc), ClipRef::Slot(track, _)) = (startup.wave_editor, clip) {
                    self.wave_editor.open(track, osc);
                }
                if startup.clip_tab {
                    self.activate_tab(&controller, tabs::clip_tab(clip));
                }
            }
            if let Some((track, view, tab)) = startup.patch {
                let channel = sounder_engine::ChannelTarget::Track(track);
                patch_editor::set_view(&ctx, crate::controller::PatchOwner::Track(track), view);
                for device in controller.project().devices(channel).unwrap_or_default() {
                    let owner = crate::controller::PatchOwner::Device(device.id);
                    patch_editor::set_view(&ctx, owner, view);
                }
                if let Some(rack) = controller
                    .project()
                    .rack(sounder_model::RackOwner::Instrument(track))
                {
                    for id in (0..rack.chains.len()).filter_map(|i| rack.chain_patch_id(i)) {
                        let owner = crate::controller::PatchOwner::Device(id);
                        patch_editor::set_view(&ctx, owner, view);
                    }
                }
                let tab = if tab {
                    ViewTab::Patch(crate::settings::PatchTab::Track(track))
                } else {
                    ViewTab::Devices(channel)
                };
                self.activate_tab(&controller, tab);
            }
            if startup.play {
                actions.push(match clip {
                    Some(ClipRef::Slot(_, scene)) => Action::LaunchScene(scene),
                    _ => Action::Play,
                });
            }
        }
        let editor_rect = self.editor_rect;
        let press = ctx.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
                .filter(|position| !self.notes.park_covers(*position))
        });
        // A click gives the keys to the clip editor or to the other views.
        // The editor uses the keys before the views in this frame.
        if let Some(position) = press {
            self.editor
                .set_focus(editor_rect.is_some_and(|rect| rect.contains(position)));
            // The browser list keeps the keys only while the clicks are in it.
            // In its own window the browser has its own keys.
            let in_browser = self
                .browser
                .rect()
                .is_some_and(|rect| rect.contains(position));
            if !in_browser && !self.settings.saved().browser_window {
                self.browser.set_keys(false);
            }
        }
        if let Some(text) = controller.take_try_problem() {
            self.browser.tell(text);
        }
        // The browser takes the full height at the left: the list
        // shows more rows, and the detail area starts at its right side.
        let mut browser_rect = None;
        if let Some(item) = controller.take_kept_item() {
            self.item_added(&item);
        }
        let saved = self.settings.saved();
        if !saved.show_browser {
            // The next open of the browser sorts with the use counts of then.
            self.browser.renew_order();
        }
        if !(saved.show_browser && saved.browser_window) {
            // The next open of the browser window uses the saved state.
            self.browser_watch = None;
        }
        let saved = self.settings.saved();
        if saved.show_browser && saved.browser_window {
            self.browser_window(&ctx, &controller, &mut actions);
        } else if saved.show_browser {
            let panel = egui::Panel::left("browser")
                .resizable(true)
                .default_size(BROWSER_WIDTH)
                .size_range(MIN_BROWSER_WIDTH..=ctx.content_rect().width() * MAX_PANEL_PART);
            let browser = line_light::show_sized_panel(panel, ui, |ui| {
                browser::show(
                    ui,
                    &controller,
                    &mut self.browser,
                    self.settings.saved(),
                    self.selected_track,
                    self.devices.channel(),
                    false,
                    &mut actions,
                );
            });
            browser_rect = Some(browser.response.rect);
        }
        let panel_rect = self.detail_panel(ui, &controller, press, &mut actions);
        self.agents.proposal_bar(ui, &mut actions);
        let agent_tab = self.tabs.contains(ViewTab::Agent);
        self.agents.panel(ui, &controller, agent_tab, &mut actions);
        self.tab_bar(ui, &controller, &mut actions);
        // The part of the window that the bars leave free. In a small window, the view paints
        // more than this and the bars cover the rest.
        let free = ui.available_rect_before_wrap();
        let _view = egui::CentralPanel::default().show(ui, |ui| match self.shown_view() {
            Some(View::Session) => {
                self.session.keyboard_piano = self.keyboard.enabled;
                self.session.r_plays = self.keyboard.plays(Key::R);
                session::show(
                    ui,
                    &controller,
                    &mut self.session,
                    self.selected_track,
                    &mut actions,
                );
                let row = self.session.mixer_row;
                if row != self.settings.saved().session_mixer_row {
                    self.update_settings(move |s| s.session_mixer_row = row);
                }
            }
            Some(View::Arrangement) => {
                let dragged = egui::DragAndDrop::payload::<(TrackId, usize)>(ui.ctx());
                self.arrangement.dragged_cells = dragged.map_or(0, |cell| {
                    self.session.dragged_cells(&controller, *cell).len()
                });
                arrangement::show(
                    ui,
                    &controller,
                    &mut self.arrangement,
                    &self.meters,
                    self.keyboard.enabled,
                    &mut actions,
                );
            }
            Some(View::Mixer) => {
                self.mixer.routing = self.settings.saved().mixer_routing;
                let keys = self.edit_key_owner(ui.ctx()) == view_name(View::Mixer);
                // After a project opens, nothing is selected, but the device
                // panel shows a channel: its strip has the frame.
                let shown = || self.devices.shown_channel(&controller);
                let selected = Some(self.selected_channel().unwrap_or_else(shown));
                mixer::show(
                    ui,
                    &controller,
                    &mut self.mixer,
                    &self.meters,
                    self.limiter_gain,
                    selected,
                    keys,
                    &mut actions,
                );
                // The mark of a changed routing opens the rows.
                let routing = self.mixer.routing;
                if routing != self.settings.saved().mixer_routing {
                    self.update_settings(move |s| s.mixer_routing = routing);
                }
                self.save_strip_size(ui.ctx());
            }
            None => {
                let tab = self.active_tab();
                self.tab_content(ui, &controller, tab, &mut actions);
            }
        });
        #[cfg(test)]
        {
            self.layout_rects = (_view.response.rect, panel_rect);
        }

        // The label next to a dragged browser item or device.
        dnd::show_label(&ctx, || drag_name(&ctx, &controller));

        // A browser item or a device that no target took: say where it can go.
        // A drop back on the browser cancels the drag without a message.
        let over_browser = ctx
            .pointer_interact_pos()
            .is_some_and(|position| browser_rect.is_some_and(|rect| rect.contains(position)));
        if !over_browser && dnd::dropped_nowhere::<browser::BrowserDrag, devices::DeviceDrag>(&ctx)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Info,
                text: "Nothing takes the drop here. Drop the item on a track, a device chain, \
                       a slot or a pad."
                    .into(),
            });
        }

        // A file dropped on a clip slot goes into the slot. An audio file dropped
        // on an audio track of the timeline, or a MIDI file dropped on a MIDI
        // track, makes a clip there. Other files make new tracks.
        let signature = controller.settings().time_signature;
        let timeline_drop = drop_position
            .filter(|_| self.shown_view() == Some(View::Arrangement))
            .and_then(|position| self.arrangement.drop_target(position, signature))
            .and_then(|(track, at)| {
                let midi = controller.project().track(track)?.is_midi();
                Some((track, at, midi))
            });
        if let Some((track, at, midi)) = timeline_drop {
            let (fits, rest): (Vec<PathBuf>, Vec<PathBuf>) = dropped
                .drain(..)
                .partition(|path| crate::midi_file::is_midi_file(path) == midi);
            for path in fits {
                actions.push(Action::AddClipFromFile(track, path, at));
            }
            dropped = rest;
        }
        // A file dropped on a drum pad goes into the pad, on the sampler into the sampler.
        if let Some((track, pad)) = drop_position.and_then(|position| drums::pad_at(&ctx, position))
            && !dropped.is_empty()
        {
            actions.push(Action::LoadSample(dropped.remove(0), track, pad));
        }
        // A file dropped on a sample row of a Sounder Patch goes into this sample.
        if let Some((owner, slot)) =
            drop_position.and_then(|position| patch_samples::slot_at(&ctx, position))
            && !dropped.is_empty()
        {
            actions.push(Action::PatchSample(owner, slot, dropped.remove(0)));
        }
        // WAV files dropped on the zone map of a Workstation become zones.
        if let Some((track, key)) =
            drop_position.and_then(|position| zones_page::zones_at(&ctx, position))
            && !dropped.is_empty()
        {
            actions.push(Action::AddZoneFiles(
                track,
                std::mem::take(&mut dropped),
                key,
            ));
        }
        if let Some(track) =
            drop_position.and_then(|position| instrument::sampler_at(&ctx, position))
            && !dropped.is_empty()
        {
            // A folder gives the zones of the sampler, a file its one sample.
            let first = dropped.remove(0);
            actions.push(if first.is_dir() {
                Action::LoadSampleFolder(track, first)
            } else {
                Action::LoadSample(first, track, 0)
            });
        }
        if !dropped.is_empty() {
            let slot = drop_position
                .filter(|_| self.shown_view() == Some(View::Session))
                .and_then(|position| self.session.slot_at(position));
            match slot {
                Some((track, scene)) => {
                    let mut files = dropped.into_iter();
                    if let Some(file) = files.next() {
                        actions.push(Action::LoadSlot(file, track, scene));
                    }
                    let rest: Vec<PathBuf> = files.collect();
                    if !rest.is_empty() {
                        actions.push(Action::Load(rest));
                    }
                }
                None => actions.push(Action::Load(dropped)),
            }
        }
        // The view takes the selected points of a lane in this frame.
        let points = |action: &Action| matches!(action, Action::RemoveAutomationPoints(..));
        if self.delete_key_removes_track(&ctx)
            && !actions.iter().any(points)
            && let Some(track) = self.selected_track.take()
        {
            actions.push(Action::RemoveTrack(track));
        }
        track_name::keep_lost(&ctx, controller.project(), &mut actions);
        self.rename_window(&ctx, &mut actions);
        self.make_song_window(&ctx, &controller, &mut actions);
        if actions.is_empty() {
            self.note_idle_keys(&ctx, &controller);
        }
        self.note_click(&ctx);
        self.toast_area(&ctx, free, &controller, &mut actions);
        self.log_window(&ctx);
        self.console_window(&ctx);
        if let Some(id) = self.large_start.take() {
            large_view::open_device(&ctx, id);
        }
        large_view::show(&ctx, &controller, &mut actions);
        patch_window::show(&ctx, &controller, &mut actions);
        eq_panel::end_listening(&ctx, &controller, &mut actions);
        history_picture::send_asked(&ctx, &controller, &mut actions);
        scope_choice::send(&ctx, &controller, &mut actions);
        self.help_window(&ctx, &controller, &mut actions, &mut file_request);
        self.palette(&ctx, &mut controller, &mut actions, &mut file_request);
        if let Some(choice) = self.automation_start.take() {
            self.start_automation(&controller, &choice, &mut actions);
        }
        self.automation.show(&ctx, &controller, &mut actions);
        if let Some(choice) = self
            .sound_start
            .take_if(|_| !self.arrangement.rows_are_empty())
        {
            self.start_sounds(&ctx, &controller, &choice);
        }
        if self.sounds.is_open() {
            // The browser can be hidden: the window needs its catalog too.
            let saved = self.settings.saved();
            self.browser.update_catalog(&ctx, &controller, saved);
            let (catalog, recent) = (self.browser.catalog(), &saved.recent);
            self.sounds
                .show(&ctx, &controller, catalog, recent, &mut actions);
        }
        self.end_lost_try(&controller, &mut actions);
        self.whats_new_window(&ctx);
        if let Some(text) = self.editor.take_message() {
            match self.editor.clip() {
                Some(clip) => self.show_toast(text, clip),
                None => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text,
                }),
            }
        }
        tools::mappings_window(&ctx, &mut self.show_mappings, &controller, &mut actions);
        tools::history_window(&ctx, &mut self.show_history, &controller, &mut actions);
        let here = self.work_place(&controller);
        let keys = self.window_focus == Some(notes::TITLE);
        let last = self.settings.saved().show_last_work;
        self.notes
            .window(&ctx, &controller, here, (last, keys), &mut actions);
        self.monitor.window(&ctx, &controller, &mut actions);
        // The info view of the next frame: the text of the control under the
        // pointer, or the part of the window under the pointer.
        self.info_text = info::take(&ctx);
        self.info_area = ctx.pointer_hover_pos().and_then(|position| {
            Some(if transport_rect.contains(position) {
                info::Area::Transport
            } else if status.response.rect.contains(position) {
                info::Area::Status
            } else if self.editor_rect.is_some_and(|rect| rect.contains(position)) {
                info::Area::Clip
            } else if panel_rect.contains(position) {
                info::Area::Devices
            } else if browser_rect.is_some_and(|rect| rect.contains(position)) {
                info::Area::Browser
            } else {
                match self.active_tab() {
                    ViewTab::Session => info::Area::Session,
                    ViewTab::Arrangement => info::Area::Arrangement,
                    ViewTab::Mixer => info::Area::Mixer,
                    ViewTab::Devices(_) | ViewTab::Patch(_) => info::Area::Devices,
                    ViewTab::TimelineClip(_) | ViewTab::SlotClip(..) => info::Area::Clip,
                    // The agent panel explains itself.
                    ViewTab::Agent => return None,
                }
            })
        });
        self.settings
            .show(&ctx, &mut controller, &self.agents.state_text());
        self.plugin_params.show(&ctx, &controller, &mut actions);
        self.wave_editor.show(&ctx, &controller, &mut actions);
        if let Some(request) = file_request {
            self.file_request(&ctx, &mut controller, request);
        }
        self.file_windows(&ctx, &mut controller);
        let mut show_midi = self.show_midi;
        let saved_in_scale = self.settings.saved().keys_in_scale;
        let mut in_scale = saved_in_scale;
        midi::window(
            &ctx,
            &mut show_midi,
            &controller,
            &mut self.midi_ports,
            (&mut self.keyboard, &mut in_scale),
            &mut actions,
        );
        self.show_midi = show_midi;
        if in_scale != saved_in_scale {
            self.update_settings(|s| s.keys_in_scale = in_scale);
        }
        drop_overlay(&ctx);
        if let Some(shot) = &mut self.screenshot
            && shot.update(&ctx)
        {
            self.file.allow_close = true;
        }

        if std::mem::take(&mut self.copy_key) {
            // The window gets Ctrl+V only while the system clipboard has a text.
            let text = controller.clipboard_text().unwrap_or_else(|| "copy".into());
            ctx.copy_text(format!("Sounder: {text}"));
        }
        // The plugins before the first action that can add one, if the window of
        // a new plugin opens: not for an agent that works in the window.
        let opens = self.settings.saved().open_plugin_windows && !self.agent_input;
        let mut plugins = None;
        if let Some(command) = self.editor.take_done()
            && !self.agent_input
        {
            self.again.keep(again::Repeat::notes(command));
            if let Some(clip) = self.editor.clip() {
                self.again.keep_place(&controller, clip);
            }
        }
        if wheel::take_split(&ctx) {
            controller.end_edit();
        }
        for mut action in actions {
            if opens && plugins.is_none() && action.adds_plugin() {
                plugins = Some(controller.plugin_list());
            }
            if matches!(action, Action::PlayStart | Action::Continue) {
                let go_on = matches!(action, Action::Continue);
                action = self.play_action(&mut controller, go_on);
            }
            if matches!(action, Action::Record) {
                let press = self.record_press(&controller);
                let Some(target) = press.action else {
                    self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text: press.hint,
                    });
                    continue;
                };
                action = target;
            }
            if matches!(action, Action::ArrangementRecord(true)) {
                self.go_to_start_marker(&mut controller);
            }
            if let Action::EqStartPoints(points) = action {
                self.update_settings(|s| s.eq_start_points = points);
            }
            if let Action::CueVolume(db) = action {
                self.update_settings(|s| s.cue_volume = db);
            }
            match action {
                Action::OpenFileDialog => {
                    self.open_file_dialog(&ctx, DialogTarget::Tracks);
                    continue;
                }
                Action::OpenSlotDialog(track, scene) => {
                    self.open_file_dialog(&ctx, DialogTarget::Slot(track, scene));
                    continue;
                }
                Action::OpenSampleDialog(track, index) => {
                    self.open_file_dialog(&ctx, DialogTarget::Sample(track, index));
                    continue;
                }
                Action::OpenChainSampleDialog(track, chain) => {
                    self.open_file_dialog(&ctx, DialogTarget::ChainSample(track, chain));
                    continue;
                }
                Action::OpenPatchSampleDialog(owner, slot) => {
                    self.open_file_dialog(&ctx, DialogTarget::PatchSample(owner, slot));
                    continue;
                }
                Action::OpenSampleFolderDialog(track) => {
                    self.open_file_dialog(&ctx, DialogTarget::SampleFolder(track));
                    continue;
                }
                Action::OpenImpulseDialog(device) => {
                    self.open_file_dialog(&ctx, DialogTarget::Impulse(device));
                    continue;
                }
                Action::OpenKitDialog(track, save) => {
                    self.open_file_dialog(&ctx, DialogTarget::Kit(track, save));
                    continue;
                }
                Action::OpenVstPresetDialog(owner, save) => {
                    self.open_file_dialog(&ctx, DialogTarget::VstPreset(owner, save));
                }
                Action::OpenPluginParams(owner) => self.plugin_params.open(owner),
                Action::OpenWaveEditor(track, osc) => self.wave_editor.open(track, osc),
                Action::OpenSysexDialog(owner, export) => {
                    self.open_file_dialog(&ctx, DialogTarget::Sysex(owner, export));
                    continue;
                }
                Action::OpenWavetableDialog(track, osc) => {
                    self.open_file_dialog(&ctx, DialogTarget::Wavetable(track, osc));
                    continue;
                }
                Action::OpenZoneDialog(track, key) => {
                    self.open_file_dialog(&ctx, DialogTarget::Zones(track, key));
                    continue;
                }
                Action::OpenTab(tab) => {
                    self.activate_tab(&controller, tab);
                    continue;
                }
                Action::ChooseAutomation(channel) => {
                    self.choose_automation(&controller, channel);
                    continue;
                }
                Action::ChooseClipEnvelope(owner, anchor) => {
                    self.automation.open_envelope(&controller, owner, anchor);
                    continue;
                }
                Action::ShowClipEnvelope(owner, target) => {
                    self.editor.show_envelope_of(owner, target);
                    continue;
                }
                Action::ChooseSound(goal) => {
                    self.choose_sound(&ctx, goal);
                    continue;
                }
                Action::ShowAutomation(channel, target) => {
                    self.show_automation(&mut controller, channel, target);
                    continue;
                }
                Action::OpenEditor(clip) => {
                    self.editor.open(clip);
                    self.follow_clip_track(&controller, clip);
                    self.show_detail(DetailTab::Clip);
                    continue;
                }
                Action::SelectClip(clip) => {
                    self.editor.open(clip);
                    self.follow_clip_track(&controller, clip);
                    continue;
                }
                action @ (Action::CopyClips(_)
                | Action::CutClips(_)
                | Action::Range(..)
                | Action::CutDevice(_)) => {
                    self.run_clipboard(&mut controller, action);
                    continue;
                }
                Action::MoveSlots(ref tracks, ref rows, by, copy) => {
                    let added = actions::add_slot_row(&mut controller, &action);
                    match controller.move_slots(tracks, rows.clone(), by, copy) {
                        Ok((tracks, rows)) => self.session.select_block(&tracks, rows),
                        Err(text) => {
                            actions::remove_slot_row(&mut controller, added);
                            self.add_notice(Notice {
                                kind: NoticeKind::Error,
                                text,
                            });
                        }
                    }
                    continue;
                }
                Action::Section(edit) => {
                    match edit.apply(&mut controller) {
                        Ok((text, section)) => {
                            self.arrangement.clear_selection();
                            if let Some(section) = section {
                                self.arrangement.select_section(&section);
                            }
                            self.show_done(&controller, text);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::DropTrack(track, place) => {
                    match controller.drop_track(track, place) {
                        Ok(Some(text)) => self.show_done(&controller, text),
                        Ok(None) => {}
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::CopyClipsBy(..) | Action::PasteClip(..) => {
                    let repeat = again::repeat_of(&controller, &action);
                    match self.put_copies(&mut controller, &action) {
                        Ok(()) if self.agent_input => {}
                        Ok(()) => self.again.last_is(repeat),
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::ShowDetail(tab) => {
                    self.show_detail(tab);
                    continue;
                }
                Action::EditNotes(track) => {
                    self.edit_notes(&controller, track);
                    continue;
                }
                Action::CaptureMidi => {
                    match controller.capture_midi() {
                        Ok(ids) => {
                            if let Some(&id) = ids.first() {
                                let text =
                                    capture_text(&controller, ClipRef::Timeline(id), ids.len());
                                self.show_toast(text, ClipRef::Timeline(id));
                            }
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::CaptureMidiToSlot(track, scene) => {
                    let clip = ClipRef::Slot(track, scene);
                    match controller.capture_midi_to_slot(track, scene) {
                        Ok(()) => {
                            let text = capture_text(&controller, clip, 1);
                            self.show_toast(text, clip);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::EngineFix(fix) => {
                    self.fix_engine(&mut controller, fix);
                    continue;
                }
                Action::OpenRecordedClip(open) => {
                    self.update_settings(|s| s.open_recorded_clip = open);
                    continue;
                }
                Action::InsertTimelineMidiClip(track, at, length) => {
                    match controller.insert_timeline_midi_clip(track, at, length) {
                        Ok(id) => {
                            self.editor.open(ClipRef::Timeline(id));
                            self.show_detail(DetailTab::Clip);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                // The new drum track of a slice opens in the "Clip" tab.
                Action::Edit(EditAction::Slice(id, mode)) => {
                    match controller.slice_clip(id, mode) {
                        Ok(track) => self.open_track_clip(&controller, track),
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::OpenMidiExportDialog(clip) => {
                    self.open_file_dialog(&ctx, DialogTarget::MidiExport(clip));
                    continue;
                }
                Action::SelectTrack(track) => {
                    self.select_with_keys(&mut controller, track);
                    continue;
                }
                Action::SelectChannel(target) => {
                    self.select_channel(&mut controller, target);
                    continue;
                }
                Action::OpenInstrument(track) => {
                    self.select_with_keys(&mut controller, track);
                    self.devices.select_instrument(track);
                    self.show_detail(DetailTab::Devices);
                    continue;
                }
                Action::ChooseSampleFolder => {
                    // The folders of the browser are settings: agents cannot change them.
                    if !ui_driver::busy(&ctx) {
                        self.settings.open = true;
                        self.settings.choose_folder(&ctx);
                    }
                    continue;
                }
                Action::ToArrangement(ref part, place) => {
                    self.copy_grid_part(&mut controller, part, place);
                    continue;
                }
                Action::SlotToTrack(from, track, at) => {
                    let cells = self.session.dragged_cells(&controller, from);
                    let part = if cells.len() > 1 {
                        GridPart::Cells(cells)
                    } else {
                        GridPart::CellOnTrack(from, track)
                    };
                    self.copy_grid_part(&mut controller, &part, ArrangePlace::At(at));
                    continue;
                }
                Action::OpenMakeSong => {
                    if controller.arrangement_content().is_some() {
                        self.make_song = Some(MakeSong {
                            place: ArrangePlace::End,
                            no_copy: None,
                        });
                    } else {
                        let part = GridPart::AllLines;
                        self.copy_grid_part(&mut controller, &part, ArrangePlace::Replace);
                    }
                    continue;
                }
                Action::SectionToLine(section) => {
                    match controller.section_to_line(section) {
                        Ok(line) => {
                            self.activate_tab(&controller, View::Session.tab());
                            self.session.show_scene(&controller, line.scene);
                            self.show_done(&controller, line.text);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::SelectDevice(target, device) => {
                    self.select_channel(&mut controller, target);
                    self.devices.select_device(target, device);
                    self.show_detail(DetailTab::Devices);
                    continue;
                }
                // The device panel shows the armed track.
                Action::Arm(track, true) | Action::ArmOnly(track) => {
                    self.select_with_keys(&mut controller, track);
                }
                Action::Agent(step) => {
                    if let Some(notice) = self.agents.act(step, &mut controller) {
                        self.add_notice(notice);
                    }
                    continue;
                }
                Action::Again(next) => {
                    self.run_again(&ctx, &mut controller, next);
                    // The note command of this run is the kept one.
                    self.editor.take_done();
                    continue;
                }
                Action::Undo | Action::UndoEdit(_) | Action::Redo | Action::StepHistory(_) => {
                    self.step_history(&ctx, &mut controller, &action);
                    continue;
                }
                Action::OpenRename(track) => {
                    if let Some(model) = controller.project().track(track) {
                        self.rename = Some((RenameTarget::Track(track), model.name.clone()));
                    }
                    continue;
                }
                Action::OpenSaveTrackPreset(track) => {
                    if let Some(model) = controller.project().track(track) {
                        self.rename = Some((RenameTarget::TrackPreset(track), model.name.clone()));
                    }
                    continue;
                }
                Action::DefaultMidiTrack(path) => {
                    let checked = path
                        .as_deref()
                        .map_or(Ok(()), Controller::check_midi_track_preset);
                    match checked {
                        Ok(()) => {
                            let text = match &path {
                                Some(path) => format!(
                                    "Each new MIDI track is now a copy of '{}' (Ctrl+Shift+T).",
                                    path.file_stem().unwrap_or_default().to_string_lossy()
                                ),
                                None => "New MIDI tracks have the instrument Synth again.".into(),
                            };
                            self.add_notice(Notice {
                                kind: NoticeKind::Info,
                                text,
                            });
                            controller.set_default_midi_track(path.clone());
                            self.update_settings(move |s| s.default_midi_track.clone_from(&path));
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::OpenSavePreset(owner) => {
                    let name = controller
                        .preset_name(owner)
                        .unwrap_or("New preset")
                        .to_owned();
                    self.preset_tags = controller.preset_tags(owner).join(", ");
                    self.rename = Some((RenameTarget::Preset(owner), name));
                    continue;
                }
                Action::OpenSceneRename(scene) => {
                    if let Some(model) = controller.project().scenes().get(scene) {
                        self.rename = Some((RenameTarget::Scene(scene), model.name.clone()));
                    }
                    continue;
                }
                Action::OpenClipRename(clip) => {
                    if let ClipRef::Slot(track, scene) = clip
                        && let Some(slot) = controller.project().slot(track, scene)
                    {
                        self.rename = Some((RenameTarget::Clip(clip), slot.name.clone()));
                    }
                    continue;
                }
                // A recording needs keys: the computer keyboard plays the notes. If the
                // keys have no track yet, they stay on this one after the end.
                Action::RecordSlot(track, _) | Action::RecordSlotOpen(track, _) => {
                    self.keyboard.enabled = true;
                    if controller.keys_track().is_none() {
                        self.select_with_keys(&mut controller, track);
                    }
                }
                // The notes of an overdub need the keys too.
                Action::OverdubClip(track, scene) => {
                    self.keyboard.enabled |= controller.clip_overdub() != Some((track, scene));
                }
                Action::ShowBrowser(show) => {
                    self.update_settings(move |s| s.show_browser = show);
                    continue;
                }
                Action::OpenRecentProject(path) => {
                    self.file_request(&ctx, &mut controller, FileRequest::OpenPath(path));
                    continue;
                }
                Action::BrowserWindow(window) => {
                    self.update_settings(move |s| {
                        s.browser_window = window;
                        s.show_browser = true;
                    });
                    continue;
                }
                Action::HotSwap(place, name) => {
                    self.hot_swap(&mut controller, place, name);
                    continue;
                }
                Action::ClearHeardMarks => {
                    self.browser.clear_heard();
                    continue;
                }
                Action::SortBrowser(_)
                | Action::ResetBrowserUses
                | Action::RestoreBrowserUses(_) => {
                    self.change_browser_order(action);
                    continue;
                }
                Action::AddCandidate(_)
                | Action::RemoveCandidate(_)
                | Action::ClearCandidates
                | Action::RestoreCandidates(_) => {
                    self.change_candidates(&mut controller, action);
                    continue;
                }
                Action::AddNote(..)
                | Action::NoteDone(..)
                | Action::NoteText(..)
                | Action::RemoveNote(_)
                | Action::RemoveDoneNotes
                | Action::RestoreNotes(_)
                | Action::GoToNote(_) => {
                    self.change_notes(&ctx, &mut controller, action);
                    continue;
                }
                Action::Listen(step) => {
                    self.change_monitor(&ctx, &mut controller, step);
                    continue;
                }
                Action::FavoriteItem(key) => {
                    self.update_settings(move |s| s.toggle_favorite(key.clone()));
                    continue;
                }
                Action::TrySound(ref request) => {
                    if let TrySound::Item(BrowserItem::Preset { device, .. }) = &request.sound
                        && !controller.is_instrument_preset(device)
                    {
                        controller.explain_preset(&request.name, device);
                    } else if let Err(text) = controller.try_sound(request.clone()) {
                        if matches!(request.sound, TrySound::Item(BrowserItem::Sample(_))) {
                            self.browser.tell(text);
                        } else if !self.sounds.refuse(&text) {
                            self.add_notice(Notice {
                                kind: NoticeKind::Error,
                                text,
                            });
                        }
                    }
                    continue;
                }
                Action::KeepTry => {
                    self.keep_try(&mut controller);
                    continue;
                }
                Action::UseItem(ref item, place) => {
                    controller.end_try_before(item, place);
                    let plan = controller.plan_item_drop(item, place);
                    let before = track_ids(&controller);
                    let added = actions::add_slot_row(&mut controller, &action);
                    match controller.use_item_owner(item, place) {
                        Ok(owner) => {
                            self.item_added(item);
                            if let Ok(plan) = plan {
                                self.show_done(&controller, plan.done);
                            }
                            let start = match place {
                                Place::After(track)
                                | Place::Track(track)
                                | Place::Timeline(track, _)
                                | Place::Slot(track, _) => Some(track),
                                _ => None,
                            };
                            self.note_added(&controller, &before, start);
                            if let Some(sounder_plugin::Owner::Device(id)) = owner {
                                self.select_new_device(&controller, id);
                            }
                        }
                        Err(text) => {
                            actions::remove_slot_row(&mut controller, added);
                            if !self.sounds.refuse(&text) {
                                self.add_notice(Notice {
                                    kind: NoticeKind::Error,
                                    text,
                                });
                            }
                        }
                    }
                    continue;
                }
                Action::MoveDeviceToChain {
                    device,
                    chain,
                    position,
                    copy,
                } => {
                    let plan = controller.plan_device_drop(device, chain, position, copy);
                    match controller.move_device_to_chain(device, chain, position, copy) {
                        Ok(id) => {
                            if let Ok(plan) = plan {
                                self.show_done(&controller, plan.done);
                            }
                            self.select_new_device(&controller, id);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                // A new user preset or SysEx voices show in the browser.
                Action::SavePreset(..) | Action::SaveTrackPreset(..) => self.browser.rescan(),
                Action::Play => {
                    if let Some(text) = silent_play_hint(&controller) {
                        self.add_notice(Notice {
                            kind: NoticeKind::Info,
                            text,
                        });
                    }
                }
                _ => {}
            }
            let done = actions::undo_text(controller.project(), &action);
            let added = browser::added_item(&action);
            // The track beside a new track, and the words for its place.
            let new = match action {
                Action::AddTrack(_, after) | Action::AddDefaultMidiTrack(after) => {
                    let place = controller.place_next_to(after).ok();
                    place.map(|place| (after, controller.place_text(&place)))
                }
                _ => None,
            };
            let before = track_ids(&controller);
            let repeat = (!self.agent_input)
                .then_some(&action)
                .and_then(|action| again::repeat_of(&controller, action));
            if repeat.is_some()
                && let Some(clip) = self.work_clip(&controller)
            {
                self.again.keep_place(&controller, clip);
            }
            match actions::apply(&mut controller, action) {
                Ok(()) => {
                    if let Some(repeat) = repeat {
                        self.again.keep(repeat);
                    }
                    if let Some(item) = added {
                        self.item_added(&item);
                    }
                    if let Some(text) = done {
                        self.show_done(&controller, text);
                    }
                    if let Some((after, place)) = new {
                        self.note_added(&controller, &before, after);
                        let mut tracks = controller.project().tracks().iter();
                        if let Some(track) = tracks.find(|t| !before.contains(&t.id)) {
                            let text = format!("{} added {place}", track.name);
                            self.show_done(&controller, text);
                        }
                    }
                }
                Err(text) => self.add_notice(Notice {
                    kind: NoticeKind::Error,
                    text,
                }),
            }
        }
        if let Some(before) = plugins {
            controller.open_new_plugin_window(&before);
        }

        // The spinners of the status bar turn at the play frame rate.
        let spinning = controller.pending_imports() > 0
            || controller.export_progress().is_some()
            || controller.warp_renders_pending() > 0;
        // Falling meters draw at the play frame rate: they are motion, not input.
        let falling = self.meters_move();
        // The light of the lines fades after a stop, and a count-in moves it.
        let glowing = self.light.is_fading() || counts_in;
        // The position of the reference moves in its open window.
        let reference = self.monitor.open && controller.hears_reference();
        let busy = controller.has_queued_actions() || self.dialog.is_some() || reference;
        // The paint of eframe comes after this code: the paint of the last
        // frame is the best guess for the paint of this frame.
        let ui_time = now.elapsed();
        let paint = frame.info().cpu_usage.map_or(Duration::ZERO, |cpu| {
            Duration::from_secs_f32(cpu.max(0.0)).saturating_sub(self.last_ui)
        });
        let mut delay = next_frame_delay(
            frame_time(
                controller.settings().playing || spinning || falling || glowing,
                busy,
                self.settings.saved().play_frame_rate,
            ),
            ui_time + paint,
        );
        // A restart of the output waits for its time, not for the next idle frame.
        // A time in the past is a job that waits for something else (a failed
        // restart tries again later): it asks for no frame.
        if let Some(wait) = controller
            .next_due()
            .and_then(|due| due.checked_duration_since(Instant::now()))
        {
            delay = delay.min(wait);
        }
        ctx.request_repaint_after(delay);
        self.controller = Some(controller);
        self.last_ui = ui_time;
        self.frame_meter.record(now, ui_time);
        if let Some(stats) = &mut self.frame_stats {
            stats.record(ui_time, frame.info().cpu_usage);
        }
    }

    fn on_exit(&mut self) {
        self.save_project_view();
        if self.browser.is_unsaved(self.settings.saved()) {
            self.save_browser();
        }
        if let Some(state) = self.window_watch.take_unsaved() {
            self.update_settings(move |s| s.window = Some(state));
        }
        if let Some(state) = self.browser_watch.as_mut().and_then(|w| w.take_unsaved()) {
            self.update_settings(move |s| s.browser_window_state = Some(state));
        }
        if let Some(mut controller) = self.controller.take() {
            // The loop ended without the question about unsaved changes, for example at the end
            // of the session on macOS: the next start offers them.
            if !self.file.allow_close {
                controller.autosave_now();
            }
            controller.shutdown();
        }
        crate::mcp::ears::clear_cache();
        crate::stop_watch::reach(crate::stop_watch::Stage::Stopped);
    }
}

/// Give the tracks of the project in their order.
fn track_ids(controller: &Controller) -> Vec<TrackId> {
    controller.project().tracks().iter().map(|t| t.id).collect()
}

/// Show the Edit menu. Give the key presses of the chosen item: the place
/// that has the edit keys (see the status bar) handles them in the next frame.
/// `last` is the command that "Again" repeats.
fn edit_menu(
    ui: &mut Ui,
    last: Option<&again::Repeat>,
    actions: &mut Vec<Action>,
) -> Vec<egui::Event> {
    const ITEMS: [(&str, &str, Key, bool); 7] = [
        ("Undo", "Ctrl+Z", Key::Z, false),
        ("Redo", "Ctrl+Shift+Z", Key::Z, true),
        ("Copy", "Ctrl+C", Key::C, false),
        ("Paste", "Ctrl+V", Key::V, false),
        ("Duplicate", "Ctrl+D", Key::D, false),
        ("Select all", "Ctrl+A", Key::A, false),
        ("Delete", "Delete", Key::Delete, false),
    ];
    let mut events = Vec::new();
    ui.menu_button("Edit", |ui| {
        for (name, keys, key, shift) in ITEMS {
            if ui
                .add(egui::Button::new(name).shortcut_text(keys))
                .clicked()
            {
                events = key_events(key, key != Key::Delete, shift);
                ui.close();
            }
        }
        ui.separator();
        again_items(ui, last, actions);
        ui.separator();
        if ui
            .button("Freeze all MIDI tracks")
            .hint("Render each MIDI track into audio to save CPU, as one undo step")
            .clicked()
        {
            actions.push(Action::FreezeAllMidi);
            ui.close();
        }
    })
    .response
    .hint("Undo, copy and paste. They act on the place that has the edit keys (status bar).");
    events
}

/// Show the items of "Again" in the Edit menu: the command that F4 repeats, and the list of
/// all commands that it can repeat.
fn again_items(ui: &mut Ui, last: Option<&again::Repeat>, actions: &mut Vec<Action>) {
    let name = last.map_or("nothing yet", again::Repeat::name);
    let items = [
        (
            format!("Again: {name}"),
            "F4",
            false,
            "Do the last command again, for the clip, the track or the device that you select",
        ),
        (
            "Again on the next".to_owned(),
            "Shift+F4",
            true,
            "Select the next clip or track, and do the last command there",
        ),
    ];
    for (text, keys, next, hint) in items {
        let button = egui::Button::new(text).shortcut_text(keys);
        if ui
            .add_enabled(last.is_some(), button)
            .hint(hint)
            .why(again::NOTHING_YET)
            .clicked()
        {
            actions.push(Action::Again(next));
            ui.close();
        }
    }
    ui.menu_button("What F4 repeats", |ui| {
        ui.set_width(340.0);
        for (object, commands) in again::REPEATS {
            ui.strong(object);
            ui.label(commands);
        }
        ui.separator();
        ui.label("F4 does not repeat: move, delete, copy, play, and the commands of the views and files.");
    });
}

/// Show the View menu: the full screen and the interface size. Give the
/// shortcut of the chosen item.
fn view_menu(
    ui: &mut Ui,
    zoom: f32,
    (fullscreen, detail_shown, light): (bool, bool, bool),
) -> Option<Shortcut> {
    let mut chosen = None;
    ui.menu_button("View", |ui| {
        let full = egui::Button::new("Full screen")
            .shortcut_text("F11")
            .selected(fullscreen);
        if ui.add(full).clicked() {
            chosen = Some(Shortcut::FullScreen);
        }
        let detail = egui::Button::new("Detail area")
            .shortcut_text("Ctrl+Shift+D")
            .selected(detail_shown);
        if ui.add(detail).clicked() {
            chosen = Some(Shortcut::DetailArea);
        }
        let lines = egui::Button::new("Moving lines").selected(light);
        if ui
            .add(lines)
            .hint("The lines of the window move with the music. Settings → Appearance has the modes")
            .clicked()
        {
            chosen = Some(Shortcut::LineLight);
        }
        ui.separator();
        ui.weak(format!("Interface size {:.0} %", zoom * 100.0));
        for (label, keys, shortcut) in [
            ("Larger interface", "Ctrl+Alt+=", Shortcut::InterfaceLarger),
            (
                "Smaller interface",
                "Ctrl+Alt+-",
                Shortcut::InterfaceSmaller,
            ),
            (
                "Interface size 100 %",
                "Ctrl+Alt+0",
                Shortcut::InterfaceReset,
            ),
        ] {
            if ui
                .add(egui::Button::new(label).shortcut_text(keys))
                .clicked()
            {
                chosen = Some(shortcut);
            }
        }
        if chosen.is_some() {
            ui.close();
        }
    })
    .response
    .hint(
        "Full screen, the detail area and the size of the interface. Settings → Appearance has more.",
    );
    chosen
}

/// Change the clipboard events of the window system into the keys Ctrl+C,
/// Ctrl+X and Ctrl+V, for the views and the device panel.
///
/// The window system gives Ctrl+C, Ctrl+X and Ctrl+V as clipboard events, not
/// as keys, and Ctrl+V only while the system clipboard has content. Text
/// fields need the clipboard events: call this only when no text field has
/// the keys.
fn clipboard_events_to_keys(events: &mut Vec<egui::Event>) {
    let old = std::mem::take(events);
    for event in old {
        match event {
            egui::Event::Copy => events.extend(key_events(Key::C, true, false)),
            egui::Event::Cut => events.extend(key_events(Key::X, true, false)),
            egui::Event::Paste(_) | egui::Event::PasteImage(_) => {
                events.extend(key_events(Key::V, true, false));
            }
            other => events.push(other),
        }
    }
}

/// The press and the release of `key` with Ctrl (`command`) and Shift.
fn key_events(key: Key, command: bool, shift: bool) -> Vec<egui::Event> {
    let modifiers = egui::Modifiers {
        command,
        ctrl: command,
        shift,
        ..Default::default()
    };
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
}

/// The time to the next frame: the play frame rate (`rate` frames per
/// second) while the transport plays, [`ACTIVE_FRAME`] while something else
/// moves (`busy`), else [`IDLE_FRAME`].
fn frame_time(playing: bool, busy: bool, rate: u32) -> Duration {
    if playing {
        Duration::from_secs_f64(1.0 / f64::from(rate.clamp(10, 60))).max(ACTIVE_FRAME)
    } else if busy {
        ACTIVE_FRAME
    } else {
        IDLE_FRAME
    }
}

/// Give the wait to the next frame: the frame time less the time that this
/// frame takes (`spent`), so that a frame time of 1/30 s gives 30 frames a
/// second and not fewer.
fn next_frame_delay(frame_time: Duration, spent: Duration) -> Duration {
    frame_time.saturating_sub(spent)
}

/// Give a hint for a play start that has nothing to play: no arrangement
/// clips, session clips that do not play. A person pressed Space and heard
/// only the metronome.
fn silent_play_hint(controller: &Controller) -> Option<String> {
    let project = controller.project();
    let tracks = project.tracks();
    let arrangement = tracks.iter().any(|t| !t.clips.is_empty());
    let slots = tracks.iter().any(|t| t.slots.iter().any(Option::is_some));
    let session = tracks.iter().any(|t| {
        controller
            .lane_status(t.id)
            .is_some_and(|lane| lane.playing.is_some())
    });
    (!arrangement && slots && !session).then(|| {
        "The arrangement has no clips. Click ▶ of a scene or a slot to play the session clips."
            .to_owned()
    })
}

/// Open a folder in the file manager of the system.
///
/// # Errors
///
/// Gives the error of the start of the file manager.
fn open_folder(folder: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        // The parts again: the Windows Explorer does not read a path with `/`.
        .arg(folder.components().collect::<PathBuf>())
        .spawn()
        .map(|_| ())
}

/// Give the first clip of a track: the first full slot, else the first clip
/// of the timeline.
fn first_clip(controller: &Controller, track: TrackId) -> Option<ClipRef> {
    let model = controller.project().track(track)?;
    model
        .slots
        .iter()
        .position(Option::is_some)
        .map(|scene| ClipRef::Slot(track, scene))
        .or_else(|| model.clips.first().map(|c| ClipRef::Timeline(c.id)))
}

/// Show a spinner that turns at the frame rate of the window. The spinner
/// of egui asks for a new frame at once, so it draws as many frames as the
/// screen can show.
fn status_spinner(ui: &mut Ui) {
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

/// The name of the place that gets the edit keys (Delete, Ctrl+C, Ctrl+V):
/// a text field, the window "Notes", the browser list (Up, Down, Enter, Space), the clip editor,
/// the device panel, or the view.
fn key_owner(
    text: bool,
    notes: bool,
    browser: bool,
    editor: bool,
    device: bool,
    view: View,
) -> &'static str {
    if text {
        "text field"
    } else if notes {
        "notes"
    } else if browser {
        "browser"
    } else if editor {
        "clip editor"
    } else if device {
        "device"
    } else {
        view_name(view)
    }
}

/// An edit key that acts on the selection or the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKey {
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
}

/// Give the edit key of a key press, or `None`. `command` tells if Ctrl (Cmd) is held.
fn edit_key(key: Key, command: bool) -> Option<EditKey> {
    match (key, command) {
        (Key::C, true) => Some(EditKey::Copy),
        (Key::X, true) => Some(EditKey::Cut),
        (Key::V, true) => Some(EditKey::Paste),
        (Key::D, true) => Some(EditKey::Duplicate),
        (Key::Delete | Key::Backspace, false) => Some(EditKey::Delete),
        _ => None,
    }
}

/// Give the status bar text for an edit key that did nothing. `clipboard`
/// tells if something is copied. `None`: no text (a paste with a full
/// clipboard that did nothing has no known reason).
fn idle_key_text(key: EditKey, clipboard: bool) -> Option<&'static str> {
    match key {
        EditKey::Paste if clipboard => None,
        EditKey::Paste => Some("Ctrl+V: nothing to paste. Copy a clip, a slot or a device first."),
        EditKey::Copy => {
            Some("Ctrl+C: nothing is selected. Select a clip, a slot or a device first.")
        }
        EditKey::Cut => {
            Some("Ctrl+X: nothing is selected. Select a clip, a slot or a device first.")
        }
        EditKey::Duplicate => Some("Ctrl+D: select a clip, a slot or a device first."),
        EditKey::Delete => Some("Delete: select a clip, a slot or a device first."),
    }
}

/// The name of a view, the same as its Help tab.
fn view_name(view: View) -> &'static str {
    match view {
        View::Session => "Session",
        View::Arrangement => "Arrangement",
        View::Mixer => "Mixer",
    }
}

/// Give the text of the computer keyboard in the status bar, for example
/// `Keys: C3 · vel 100 → 12 Lead`, with "Keys in scale" `Keys: A minor · C3 · …`.
/// `target` is the track that the keys play.
fn keys_text(keyboard: &ComputerKeyboard, target: Option<&str>) -> String {
    if !keyboard.enabled {
        return "Keys: off".to_owned();
    }
    let scale = keyboard.scale.map(|scale| format!("{} · ", scale.name()));
    let scale = scale.unwrap_or_default();
    let target = target.unwrap_or("no track (click a MIDI track)");
    let (octave, velocity) = (keyboard.octave(), keyboard.velocity());
    format!("Keys: {scale}C{octave} · vel {velocity} → {target}")
}

/// The label of a drag over no target: what moves and where it can go, or
/// `None` if no browser item or device moves.
fn drag_name(ctx: &egui::Context, controller: &Controller) -> Option<String> {
    let name = if let Some(drag) = egui::DragAndDrop::payload::<browser::BrowserDrag>(ctx) {
        controller.item_name(&drag.0)
    } else {
        let drag = egui::DragAndDrop::payload::<devices::DeviceDrag>(ctx)?;
        controller.project().device(drag.0)?.name().into_owned()
    };
    Some(format!(
        "{name} · drop it on a track, a device chain, a slot or a pad"
    ))
}

/// Give the message of a capture: "Clip 'Capture 3' in slot 5 of Lead" or
/// "Clip 'Capture 3' on Lead at bar 9". More clips add "and N more".
fn capture_text(controller: &Controller, clip: ClipRef, count: usize) -> String {
    let project = controller.project();
    let name = controller.clip_name(clip).unwrap_or("Capture");
    let track_name = |track| project.track(track).map_or("?", |t| t.name.as_str());
    let place = match clip {
        ClipRef::Slot(track, scene) => format!("in slot {} of {}", scene + 1, track_name(track)),
        ClipRef::Timeline(id) => project.clip(id).map_or_else(String::new, |(track, c)| {
            let bar = sounder_core::time::MusicalPosition::from_ticks(
                c.start(),
                controller.settings().time_signature,
            )
            .bar;
            format!("on {} at bar {bar}", track_name(track))
        }),
    };
    let more = if count > 1 {
        format!(" and {} more", count - 1)
    } else {
        String::new()
    };
    format!("Clip '{name}' {place}{more}")
}

/// Give the first line of the "What's new" text: its title and version.
fn whats_new_title() -> &'static str {
    WHATS_NEW.lines().next().unwrap_or_default().trim()
}

/// Give the selected object for the status bar: "Clip: Chords · 4 bars", or
/// "Track: Bass" without a clip in the editor. `None` without a selection.
fn selection_text(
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
fn trim_number(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Give the pivot and the position of a toast next to the widget `rect` in the free
/// `room` of the view: under the widget, or over it when the widget is near the bottom.
/// For a widget outside the view, it is the nearest place in the room.
fn toast_place(rect: egui::Rect, room: egui::Rect) -> (egui::Align2, egui::Pos2) {
    // The room that a toast of two lines needs under the widget.
    const HEIGHT: f32 = 80.0;
    let gap = egui::vec2(0.0, 4.0);
    if rect.bottom() + HEIGHT > room.bottom() {
        let position = rect.left_top() - gap;
        (egui::Align2::LEFT_BOTTOM, room.clamp(position))
    } else {
        let position = rect.left_bottom() + gap;
        (egui::Align2::LEFT_TOP, room.clamp(position))
    }
}

/// Show a hint over the window while the user drags files over it.
fn drop_overlay(ctx: &egui::Context) {
    let hovering = ctx.input(|input| !input.raw.hovered_files.is_empty());
    if !hovering {
        return;
    }
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, egui::Id::unique("drop")));
    let rect = ctx.content_rect();
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(180));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Drop audio files: on a clip slot, or anywhere for new tracks",
        egui::FontId::proportional(24.0),
        Color32::WHITE,
    );
}

/// Give the names of the keys that were pressed in this frame without a
/// modifier and that have a key mapping, or all such keys while a key
/// mapping waits. The keys are taken out of the input: the shortcuts and the
/// piano do not get them. Esc is never mapped: it stops the wait.
fn mapped_keys(ctx: &egui::Context, controller: &Controller) -> Vec<String> {
    let waiting = controller.key_learn_waiting().is_some();
    let pressed: Vec<Key> = ctx.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() && *key != Key::Escape => Some(*key),
                _ => None,
            })
            .collect()
    });
    let mut keys = Vec::new();
    for key in pressed {
        let name = key.name();
        let mapped = controller.key_mappings().iter().any(|(k, _)| k == name);
        if waiting || mapped {
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
            keys.push(name.to_owned());
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_events_become_keys() {
        let mut events = vec![
            egui::Event::Copy,
            egui::Event::Text("a".into()),
            egui::Event::Paste("x".into()),
            egui::Event::Cut,
        ];
        clipboard_events_to_keys(&mut events);
        let keys: Vec<(Key, bool, bool)> = events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => Some((*key, *pressed, modifiers.command)),
                _ => None,
            })
            .collect();
        assert_eq!(
            keys,
            [
                (Key::C, true, true),
                (Key::C, false, true),
                (Key::V, true, true),
                (Key::V, false, true),
                (Key::X, true, true),
                (Key::X, false, true),
            ]
        );
        assert!(
            events.contains(&egui::Event::Text("a".into())),
            "other events stay"
        );
    }

    #[test]
    fn frames_follow_the_play_frame_rate() {
        assert_eq!(
            frame_time(true, true, 30),
            Duration::from_secs_f64(1.0 / 30.0)
        );
        assert_eq!(
            frame_time(true, false, 60),
            Duration::from_secs_f64(1.0 / 60.0)
        );
        assert_eq!(frame_time(false, true, 20), ACTIVE_FRAME);
        assert_eq!(frame_time(false, false, 30), IDLE_FRAME);
    }

    #[test]
    fn the_wait_to_the_next_frame_takes_off_the_frame_cost() {
        let frame = Duration::from_millis(33);
        assert_eq!(
            next_frame_delay(frame, Duration::from_millis(5)),
            Duration::from_millis(28)
        );
        assert_eq!(
            next_frame_delay(frame, Duration::from_millis(40)),
            Duration::ZERO
        );
    }

    #[test]
    fn audio_text_gives_the_rate_and_the_block() {
        assert_eq!(audio_text(48_000, Some(240)), "48 kHz · 240");
        assert_eq!(audio_text(44_100, None), "44.1 kHz");
    }

    #[test]
    fn trim_number_drops_trailing_zeros() {
        assert_eq!(trim_number(4.0), "4");
        assert_eq!(trim_number(1.5), "1.5");
        assert_eq!(trim_number(0.25), "0.25");
    }

    #[test]
    fn selection_text_names_the_clip_or_the_track() {
        let mut controller = crate::controller::offline_controller();
        assert_eq!(selection_text(&controller, None, None), None);
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.add_scene("");
        controller.insert_midi_clip(track, 0, Some(1)).unwrap();
        let name = controller.project().track(track).unwrap().name.clone();
        assert_eq!(
            selection_text(&controller, None, Some(ChannelTarget::Track(track))),
            Some(format!("Track: {name}"))
        );
        let text = selection_text(&controller, Some(ClipRef::Slot(track, 0)), None).unwrap();
        assert!(text.starts_with("Clip: "), "{text}");
        assert!(text.ends_with(" · 1 bar"), "{text}");
        controller.shutdown();
    }

    #[test]
    fn whats_new_has_a_title_and_changes() {
        let title = concat!("Sounder ", env!("CARGO_PKG_VERSION"), " (");
        assert!(whats_new_title().starts_with(title));
        assert!(
            WHATS_NEW
                .lines()
                .skip(1)
                .filter(|l| !l.trim().is_empty())
                .count()
                >= 3
        );
    }

    #[test]
    fn edit_keys_that_do_nothing_get_a_text() {
        assert_eq!(edit_key(Key::V, true), Some(EditKey::Paste));
        assert_eq!(edit_key(Key::V, false), None);
        assert_eq!(edit_key(Key::Delete, false), Some(EditKey::Delete));
        assert_eq!(edit_key(Key::Delete, true), None);
        assert_eq!(
            idle_key_text(EditKey::Paste, false),
            Some("Ctrl+V: nothing to paste. Copy a clip, a slot or a device first.")
        );
        assert_eq!(idle_key_text(EditKey::Paste, true), None);
        for key in [
            EditKey::Copy,
            EditKey::Cut,
            EditKey::Duplicate,
            EditKey::Delete,
        ] {
            let text = idle_key_text(key, true).unwrap();
            assert!(text.len() <= 80 && text.ends_with('.'), "{text}");
        }
    }

    #[test]
    fn toasts_show_under_or_over_the_widget() {
        use egui::{Align2, pos2, vec2};
        let room = egui::Rect::from_min_max(pos2(200.0, 100.0), pos2(1390.0, 600.0));
        let button = egui::Rect::from_min_size(pos2(300.0, 140.0), vec2(60.0, 20.0));
        let place = |y| toast_place(button.translate(vec2(0.0, y)), room);
        assert_eq!(place(0.0), (Align2::LEFT_TOP, pos2(300.0, 164.0)));
        assert_eq!(place(400.0), (Align2::LEFT_BOTTOM, pos2(300.0, 536.0)));
        // A button of the transport and one of the device panel.
        assert_eq!(place(-120.0), (Align2::LEFT_TOP, pos2(300.0, 100.0)));
        assert_eq!(place(600.0), (Align2::LEFT_BOTTOM, pos2(300.0, 600.0)));
    }

    #[test]
    fn errors_and_clip_toasts_stay_longer() {
        let toast = |kind, clip| Toast {
            text: String::new(),
            kind,
            clip,
            undo: None,
            hold: false,
            until: None,
            near: None,
        };
        assert_eq!(toast(NoticeKind::Info, None).seconds(), INFO_TOAST_SECONDS);
        assert_eq!(toast(NoticeKind::Error, None).seconds(), TOAST_SECONDS);
        let clip = Some(ClipRef::Slot(TrackId(1), 0));
        assert_eq!(toast(NoticeKind::Info, clip).seconds(), TOAST_SECONDS);
        let done = Toast {
            undo: Some(ToastUndo::Edit(1)),
            ..toast(NoticeKind::Info, None)
        };
        assert_eq!(done.seconds(), TOAST_SECONDS);
        let replace = Toast { hold: true, ..done };
        assert!(replace.seconds() >= 10.0);
    }

    #[test]
    fn edit_keys_go_to_the_place_of_the_last_click() {
        assert_eq!(
            key_owner(true, true, true, true, true, View::Session),
            "text field"
        );
        let notes = key_owner(false, true, true, true, true, View::Session);
        assert_eq!(notes, "notes");
        let browser = key_owner(false, false, true, true, true, View::Session);
        assert_eq!(browser, "browser");
        assert_eq!(
            key_owner(false, false, false, true, true, View::Session),
            "clip editor"
        );
        assert_eq!(
            key_owner(false, false, false, false, true, View::Session),
            "device"
        );
        assert_eq!(
            key_owner(false, false, false, false, false, View::Arrangement),
            "Arrangement"
        );
    }

    #[test]
    fn window_size_reads_width_and_height() {
        assert_eq!(parse_window_size("1920x1080"), Some([1920.0, 1080.0]));
        assert_eq!(parse_window_size(" 1400 X 860 "), Some([1400.0, 860.0]));
        assert_eq!(parse_window_size("1920"), None);
        assert_eq!(parse_window_size("10x10"), None);
        assert_eq!(parse_window_size("ax860"), None);
    }

    #[test]
    fn keys_text_shows_octave_velocity_and_target() {
        let mut keyboard = ComputerKeyboard::default();
        assert_eq!(
            keys_text(&keyboard, Some("12 Lead")),
            "Keys: C3 · vel 100 → 12 Lead"
        );
        assert_eq!(
            keys_text(&keyboard, None),
            "Keys: C3 · vel 100 → no track (click a MIDI track)"
        );
        keyboard.scale = Some(sounder_model::ProjectScale {
            root: 9,
            scale: sounder_core::midi::Scale::Minor,
        });
        assert_eq!(
            keys_text(&keyboard, Some("1 Bass")),
            "Keys: A minor · C3 · vel 100 → 1 Bass"
        );
        keyboard.enabled = false;
        assert_eq!(keys_text(&keyboard, Some("1 Bass")), "Keys: off");
    }

    #[test]
    fn capture_text_names_the_clip_and_its_place() {
        use crate::controller::NewTrack;
        let mut controller = crate::controller::offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.rename_track(track, "Lead").unwrap();
        controller.add_scene("");
        controller.add_scene("");
        controller.insert_midi_clip(track, 1, Some(1)).unwrap();
        controller
            .rename_clip(ClipRef::Slot(track, 1), "Capture 3")
            .unwrap();
        assert_eq!(
            capture_text(&controller, ClipRef::Slot(track, 1), 1),
            "Clip 'Capture 3' in slot 2 of Lead"
        );
        let id = controller
            .insert_timeline_midi_clip(track, 7_680.0, 1_920.0)
            .unwrap();
        assert_eq!(
            capture_text(&controller, ClipRef::Timeline(id), 2),
            "Clip 'MIDI clip' on Lead at bar 3 and 1 more"
        );
    }

    #[test]
    fn notice_text_marks_errors() {
        let error = Notice {
            kind: NoticeKind::Error,
            text: "bad".into(),
        };
        let info = Notice {
            kind: NoticeKind::Info,
            text: "good".into(),
        };
        let palette = theme::Palette::of(&egui::Visuals::dark());
        assert_eq!(notice_text(&error, &palette).text(), "bad");
        assert_eq!(notice_text(&info, &palette).text(), "good");
    }
}
