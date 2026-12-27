//! The user settings: audio and MIDI devices, theme, processing threads and files.
//!
//! The settings file is RON text in the user configuration folder:
//!
//! - Linux: `$XDG_CONFIG_HOME/sounder/settings.ron` (default `~/.config/sounder`).
//! - macOS: `~/Library/Application Support/Sounder/settings.ron`.
//! - Windows: `%APPDATA%\Sounder\settings.ron`.
//!
//! A missing file gives the default settings. A file with an error gives the
//! default settings and a warning. Command line flags change the settings for
//! one run, but not the file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sounder_plugin::PluginFolders;

use crate::browser::sort::SortOrder;
use crate::browser::uses::Uses;
use crate::candidates::MAX_CANDIDATES;
use crate::controller::MonitorChoices;

/// The name of the settings file.
const FILE_NAME: &str = "settings.ron";

/// The default length in seconds above which audio files stream from disk.
pub const DEFAULT_STREAM_THRESHOLD: f64 = 60.0;

/// The largest number of worker threads in the settings.
pub const MAX_THREADS: usize = 16;

/// The color theme of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme {
    /// Light text on a dark background.
    #[default]
    Dark,
    /// Dark text on a light background.
    Light,
    /// Bright text and 1.5-point lines on a black background.
    HighContrast,
}

/// The accent color of the window: selections, lines of the displays and links.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Accent {
    /// The blue of the versions before the choice.
    #[default]
    Blue,
    /// Teal.
    Teal,
    /// Green.
    Green,
    /// Amber.
    Amber,
    /// Pink.
    Pink,
    /// Violet.
    Violet,
}

impl Accent {
    /// All accents, in the order of the Settings window.
    pub const ALL: [Accent; 6] = [
        Accent::Blue,
        Accent::Teal,
        Accent::Green,
        Accent::Amber,
        Accent::Pink,
        Accent::Violet,
    ];

    /// The name in the Settings window.
    pub fn label(self) -> &'static str {
        match self {
            Accent::Blue => "Blue",
            Accent::Teal => "Teal",
            Accent::Green => "Green",
            Accent::Amber => "Amber",
            Accent::Pink => "Pink",
            Accent::Violet => "Violet",
        }
    }
}

/// How the lines between the parts of the window move with the music.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LightMode {
    /// The lines keep the color of the theme.
    Off,
    /// Bright on the beat, then a smooth fall.
    #[default]
    Pulse,
    /// A slow wave over bars.
    Breathing,
    /// Short flashes on the beat.
    Strobe,
}

/// The step from one pulse or flash of the lines to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LightSpeed {
    /// Two in each bar, or one in a bar with an odd number of beats.
    HalfBar,
    /// One on each beat.
    #[default]
    Beat,
    /// Two on each beat.
    HalfBeat,
}

/// The color of the moving lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LightColor {
    /// The accent color of the window.
    #[default]
    Accent,
    /// Another accent color in each bar.
    EachBar,
}

/// The smallest and the largest strength of the moving lines.
pub const LIGHT_STRENGTH: [f32; 2] = [0.1, 1.0];

/// The lines of the window that move with the music (Settings → Appearance).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineLight {
    /// The mode.
    pub mode: LightMode,
    /// The mode before "Off": the command "Moving lines" turns it on again.
    pub last_mode: LightMode,
    /// The strength, in the range [`LIGHT_STRENGTH`].
    pub strength: f32,
    /// The speed of the modes "Pulse" and "Strobe".
    pub speed: LightSpeed,
    /// Tells if a wave of the mode "Breathing" is two bars long, not one.
    pub two_bars: bool,
    /// The color.
    pub color: LightColor,
    /// Tells if the level of the master sets the strength.
    pub follow_loudness: bool,
    /// Tells if the user read the warning of the strobe and started it.
    pub strobe_allowed: bool,
}

impl Default for LineLight {
    fn default() -> Self {
        Self {
            mode: LightMode::Pulse,
            last_mode: LightMode::Pulse,
            strength: 0.4,
            speed: LightSpeed::Beat,
            two_bars: false,
            color: LightColor::Accent,
            follow_loudness: false,
            strobe_allowed: false,
        }
    }
}

impl LineLight {
    /// Use `mode` and keep the mode before "Off" for [`Self::toggle`].
    pub fn set_mode(&mut self, mode: LightMode) {
        if mode != LightMode::Off {
            self.last_mode = mode;
        } else if self.mode != LightMode::Off {
            self.last_mode = self.mode;
        }
        self.mode = mode;
    }

    /// Turn the light off, or on with the last mode.
    pub fn toggle(&mut self) {
        self.set_mode(match (self.mode, self.last_mode) {
            (LightMode::Off, LightMode::Off) => LightMode::Pulse,
            (LightMode::Off, last) => last,
            _ => LightMode::Off,
        });
    }

    /// Give settings that a hand edit of the file cannot make dangerous: a
    /// strength in the range, and no strobe before its warning.
    fn checked(mut self) -> Self {
        let [low, high] = LIGHT_STRENGTH;
        if !self.strength.is_finite() {
            self.strength = Self::default().strength;
        }
        self.strength = self.strength.clamp(low, high);
        if !self.strobe_allowed {
            for mode in [&mut self.mode, &mut self.last_mode] {
                if *mode == LightMode::Strobe {
                    *mode = LightMode::Pulse;
                }
            }
        }
        self
    }
}

/// The colors and the knobs of the synth panels.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SynthLooks {
    /// Tells if all synth panels have the look of the window.
    pub window: bool,
    /// The synths with the look of another synth: (name of the synth, name of
    /// the look). A synth that is not in the list has its own look.
    pub changed: Vec<(String, String)>,
}

/// The tab of the detail area at the bottom of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DetailTab {
    /// The device chain of the selected track.
    #[default]
    Devices,
    /// The clip editor.
    Clip,
}

/// A tab of the view tab bar at the top of the central area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ViewTab {
    /// The Session view.
    Session,
    /// The Arrangement view.
    Arrangement,
    /// The mixer.
    Mixer,
    /// The clip editor of a timeline clip.
    TimelineClip(sounder_model::ClipId),
    /// The clip editor of a slot clip (track, scene index).
    SlotClip(sounder_model::TrackId, usize),
    /// The device chain of a channel.
    Devices(sounder_model::ChannelTarget),
    /// The agent panel.
    Agent,
    /// The editor of a Sounder Patch.
    Patch(PatchTab),
}

/// The kind of a view tab. Each kind keeps its own state of the detail area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabKind {
    /// The Session view.
    Session,
    /// The Arrangement view.
    Arrangement,
    /// The mixer.
    Mixer,
    /// The clip editor tabs.
    Clip,
    /// The device chain tabs.
    Devices,
    /// The agent panel.
    Agent,
    /// The editors of a Sounder Patch.
    Patch,
}

/// The state of the detail area for one kind of view tab.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DetailState {
    /// Tells if only the bar of the detail area shows.
    pub hidden: bool,
    /// The height of the open area in points.
    pub height: f32,
}

/// The Sounder Patch of a patch tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PatchTab {
    /// The Sounder Patch instrument of a track.
    Track(sounder_model::TrackId),
    /// A Sounder Patch effect device, or the Sounder Patch of a rack chain.
    Device(sounder_model::DeviceId),
}

impl ViewTab {
    /// The three main views. They are always open.
    pub const MAIN: [ViewTab; 3] = [ViewTab::Session, ViewTab::Arrangement, ViewTab::Mixer];

    /// Tell if the tab is one of the three main views, which have no close mark.
    pub fn is_main(self) -> bool {
        Self::MAIN.contains(&self)
    }

    /// The kind of the tab.
    pub fn kind(self) -> TabKind {
        match self {
            ViewTab::Session => TabKind::Session,
            ViewTab::Arrangement => TabKind::Arrangement,
            ViewTab::Mixer => TabKind::Mixer,
            ViewTab::TimelineClip(_) | ViewTab::SlotClip(..) => TabKind::Clip,
            ViewTab::Devices(_) => TabKind::Devices,
            ViewTab::Agent => TabKind::Agent,
            ViewTab::Patch(_) => TabKind::Patch,
        }
    }
}

/// What the window opens at the start when the command line gives no file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StartWith {
    /// The last project of File → Open recent. Without one, as [`StartWith::Template`].
    #[default]
    LastProject,
    /// The default template. Without one, the demo project.
    Template,
    /// The demo project.
    Demo,
    /// An empty project.
    Empty,
}

impl StartWith {
    /// All choices, in the order of the Settings window.
    pub const ALL: [StartWith; 4] = [
        StartWith::LastProject,
        StartWith::Template,
        StartWith::Demo,
        StartWith::Empty,
    ];

    /// The name in the Settings window.
    pub fn label(self) -> &'static str {
        match self {
            StartWith::LastProject => "Last project",
            StartWith::Template => "Default template",
            StartWith::Demo => "Demo",
            StartWith::Empty => "Empty",
        }
    }

    /// Give the project to open at the start.
    ///
    /// `last` is the newest recent project, `template` the default template,
    /// and `demo` tells if the demo project can open. Each choice without its
    /// file goes to the next choice: last project, template, demo, empty.
    pub fn resolve(
        self,
        last: Option<PathBuf>,
        template: Option<PathBuf>,
        demo: bool,
    ) -> StartProject {
        match (self, last, template) {
            (StartWith::LastProject, Some(path), _) => StartProject::Project(path),
            (StartWith::LastProject | StartWith::Template, _, Some(path)) => {
                StartProject::Template(path)
            }
            (StartWith::Empty, ..) => StartProject::Empty,
            _ if demo => StartProject::Demo,
            _ => StartProject::Empty,
        }
    }
}

/// Where Space and the Play button start the song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpaceStart {
    /// The place of the last stop: Space pauses the song. A click or a jump
    /// after the stop gives another place.
    #[default]
    PlayPosition,
    /// The start marker "▶" of the timeline ruler: a stop does not move it.
    Marker,
}

impl SpaceStart {
    /// All choices with their names in the Settings window.
    pub const ALL: [(SpaceStart, &str); 2] = [
        (SpaceStart::PlayPosition, "Play position"),
        (SpaceStart::Marker, "Start marker ▶"),
    ];
}

/// The project that opens at the start (see [`StartWith::resolve`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartProject {
    /// A project file.
    Project(PathBuf),
    /// A template file: the project has no file after the load.
    Template(PathBuf),
    /// The demo project.
    Demo,
    /// An empty project.
    Empty,
}

/// The smallest interface size (zoom factor).
pub const MIN_ZOOM: f32 = 0.8;

/// The largest interface size (zoom factor).
pub const MAX_ZOOM: f32 = 2.0;

/// The step of the interface size keys and of the Settings window.
pub const ZOOM_STEP: f32 = 0.1;

/// Give a zoom factor from [`MIN_ZOOM`] to [`MAX_ZOOM`] in steps of
/// [`ZOOM_STEP`] (one tenth). A value that is not a number gives 1.
pub fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        ((zoom * 10.0).round() / 10.0).clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

/// The smallest width of a strip of the mixer in points.
pub const MIN_STRIP_WIDTH: f32 = 70.0;

/// The largest width of a strip of the mixer in points.
pub const MAX_STRIP_WIDTH: f32 = 180.0;

/// The width of a strip of the mixer at the first start in points.
pub const DEFAULT_STRIP_WIDTH: f32 = 124.0;

/// Give a strip width from [`MIN_STRIP_WIDTH`] to [`MAX_STRIP_WIDTH`]. A value
/// that is not a number gives [`DEFAULT_STRIP_WIDTH`].
pub fn clamp_strip_width(width: f32) -> f32 {
    if width.is_nan() {
        DEFAULT_STRIP_WIDTH
    } else {
        width.clamp(MIN_STRIP_WIDTH, MAX_STRIP_WIDTH)
    }
}

/// The size, the position and the state of a window at the end of the last
/// run. The values are in points at the interface size 100 %.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// The outer position (top left corner) of the normal window, or `None`
    /// if the system does not give it (Wayland).
    pub position: Option<[f32; 2]>,
    /// The inner size of the normal window (not maximized, not full screen).
    pub size: [f32; 2],
    /// Tells if the window is maximized.
    pub maximized: bool,
    /// Tells if the window is full screen.
    pub fullscreen: bool,
    /// The size of the monitor of the window, or `None` if unknown. Another
    /// monitor size at the start moves the window into the monitor.
    pub monitor: Option<[f32; 2]>,
}

/// The frame rates of the window while the transport plays, in frames per second.
pub const PLAY_FRAME_RATES: [u32; 3] = [60, 30, 20];

/// The default frame rate of the window while the transport plays: half of
/// the screen rate, with half of the drawing work.
pub const DEFAULT_PLAY_FRAME_RATE: u32 = 30;

/// The user settings. Each value has a default, so an old file with fewer
/// values still loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The output device ID, or `None` for the default device.
    pub output_device: Option<String>,
    /// The block size in frames, or `None` for the driver default.
    pub block_size: Option<u32>,
    /// The sample rate in Hz, or `None` for the device default.
    pub sample_rate: Option<u32>,
    /// The input device ID for audio recordings, or `None` for the default device.
    pub input_device: Option<String>,
    /// The IDs of the MIDI input ports to open.
    pub midi_inputs: Vec<String>,
    /// The IDs of the MIDI output ports to open.
    pub midi_outputs: Vec<String>,
    /// The names of the MIDI output ports that get the MIDI clock.
    pub clock_outputs: Vec<String>,
    /// The name of the MIDI input port with the external clock to follow, or `None`.
    pub clock_follow: Option<String>,
    /// The MIDI input port ID of older settings files. [`Settings::load`] moves it to `midi_inputs`.
    #[serde(skip_serializing)]
    midi_input: Option<String>,
    /// The MIDI output port ID of older settings files. [`Settings::load`] moves it to `midi_outputs`.
    #[serde(skip_serializing)]
    midi_output: Option<String>,
    /// The color theme.
    pub theme: Theme,
    /// The accent color.
    pub accent: Accent,
    /// The lines of the window that move with the music.
    pub line_light: LineLight,
    /// The look of the synth panels.
    pub synth_looks: SynthLooks,
    /// The plugin folders (Settings → Plugins).
    pub plugin_folders: PluginFolders,
    /// Open the window of a plugin when the user adds the plugin.
    pub open_plugin_windows: bool,
    /// The number of worker threads for the tracks. 0 processes all tracks on the
    /// audio thread. The default is the physical cores less one (see [`suggested_threads`]).
    pub threads: usize,
    /// Ask the system for real-time priority for the audio thread and the worker threads.
    pub realtime: bool,
    /// Audio files longer than this (in seconds) stream from disk.
    pub stream_threshold: f64,
    /// Tells if an imported loop gets warp with its tempo (see
    /// `sample_info::loop_tempo`), so it follows the project tempo.
    pub warp_new_loops: bool,
    /// Tells if the browser preview plays on the cue output (channels 3 and
    /// 4 of an output device with 4 or more channels).
    #[serde(default)]
    pub cue_output: bool,
    /// The volume of the cue output in dB.
    #[serde(default)]
    pub cue_volume: f32,
    /// Tells if all browser previews play at one loudness.
    pub preview_loudness: bool,
    /// The level of "Dim" in dB: -6, -12 or -20. The switch itself is off at each start.
    pub dim_level: f32,
    /// The last reference files, the newest first. The first one is the reference.
    pub reference_files: Vec<PathBuf>,
    /// Tells if the reference gets the loudness of the mix.
    pub reference_match: bool,
    /// The minutes of listening after which the top bar shows the time, or `None` for never
    /// (see [`LISTENING_TIMES`]).
    pub listening_time_after: Option<u32>,
    /// The folder for cache files, or `None` for a folder in the system temporary folder.
    pub cache_dir: Option<PathBuf>,
    /// The height of the detail area (devices or clip editor) in points for
    /// the kinds of view tabs that are not in `detail_states`.
    pub device_panel_height: f32,
    /// The states of the detail area that the user changed (see [`Settings::detail_state`]).
    pub detail_states: Vec<(TabKind, DetailState)>,
    /// Tells if the Session view shows a volume and a pan slider under each track
    /// ("Mixer row").
    pub session_mixer_row: bool,
    /// Tells if the computer keys play the notes of the project scale ("Keys in scale").
    pub keys_in_scale: bool,
    /// The number of points of a new EQ: 3 or 5.
    pub eq_start_points: usize,
    /// Tells if the strips of the mixer show their routing.
    pub mixer_routing: bool,
    /// The width of a strip of the mixer in points, from [`MIN_STRIP_WIDTH`]
    /// to [`MAX_STRIP_WIDTH`].
    pub mixer_strip_width: f32,
    /// Tells if the strips of the mixer get narrower until all channels fit
    /// ("Fit all").
    pub mixer_fit_all: bool,
    /// The open tab of the detail area.
    pub detail_tab: DetailTab,
    /// Tells if a window wider than [`SIDE_BY_SIDE_WIDTH`] shows the devices
    /// and the clip editor side by side.
    pub side_by_side: bool,
    /// The part of the detail area width for the devices in the side-by-side
    /// mode, from [`MIN_SIDE_PART`] to [`MAX_SIDE_PART`].
    pub side_part: f32,
    /// Tells if the clip editor opens the clip of a slot recording when the recording ends.
    pub open_recorded_clip: bool,
    /// The frames per second of the window while the transport plays (see
    /// [`PLAY_FRAME_RATES`]). A lower rate uses less CPU.
    pub play_frame_rate: u32,
    /// Tells if a click on a step of the step view plays the pad.
    pub play_steps: bool,
    /// The height of the lane under the notes of the clip editor in points.
    pub lane_height: f32,
    /// Tells if the browser is open.
    pub show_browser: bool,
    /// Tells if the browser shows in its own window, for example on a second screen.
    pub browser_window: bool,
    /// The text in the search field of the browser.
    pub browser_search: String,
    /// The selected row of the browser (see `BrowserItem::key`), or `None`.
    pub browser_selected: Option<String>,
    /// Tells if "Preview" is on in the browser.
    pub browser_preview: bool,
    /// The order of the lists in the browser.
    pub browser_sort: SortOrder,
    /// How often the user added each browser item. `None` in a file from before the counts:
    /// [`Settings::load`] then starts with the items of `recent`.
    pub browser_uses: Option<Uses>,
    /// Tells if the browser marks the sounds that the person heard in this run.
    pub heard_marks: bool,
    /// Tells if the window "Notes" shows the last work of the project.
    pub show_last_work: bool,
    /// Tells if the mouse wheel turns the knob, the slider or the graph handle under the
    /// pointer (see `sounder_ui::wheel`).
    pub wheel_knobs: bool,
    /// Tells if the info view under the window shows what the control under the pointer does.
    pub show_info: bool,
    /// Tells if the info view shows the frame rate and the frame time of the window.
    pub show_frame_times: bool,
    /// The user folders with samples, kits and presets that the browser shows.
    pub user_folders: Vec<PathBuf>,
    /// The browser items that the user marked as favorites (see `BrowserItem::key`).
    pub favorites: Vec<String>,
    /// The browser items that the user put aside to compare them (see `crate::candidates`).
    pub candidates: Vec<String>,
    /// The browser items that the user added last, the newest first (see `BrowserItem::key`).
    pub recent: Vec<String>,
    /// The first line of the "What's new" text that the user saw last. Another
    /// line opens the "What's new" window at the start.
    pub whats_new_seen: String,
    /// Tells if the window runs the MCP server for AI agents (Settings → Agents). Off by default.
    pub agent_server: bool,
    /// The port of the MCP server on `127.0.0.1`.
    pub agent_port: u16,
    /// The token that agents send as `Authorization: Bearer <token>`. Empty until the first start.
    pub agent_token: String,
    /// The folders that agents can read and write, in addition to the project and data folders.
    pub agent_paths: Vec<PathBuf>,
    /// The control surfaces (Settings → MIDI).
    pub surfaces: Vec<SurfaceSetting>,
    /// The open tabs of the view tab bar in their order. Empty gives the
    /// three main views.
    pub view_tabs: Vec<ViewTab>,
    /// The project file of the clip, device and agent tabs in `view_tabs`.
    /// Another project at the start opens only the main tabs.
    pub view_tabs_project: Option<PathBuf>,
    /// The interface size (the zoom factor of the window), from [`MIN_ZOOM`] to [`MAX_ZOOM`].
    pub zoom: f32,
    /// Tells if all text styles are 1.5 points larger.
    pub larger_text: bool,
    /// The main window at the end of the last run, or `None` before the first
    /// run: the window then opens maximized.
    pub window: Option<WindowState>,
    /// The browser window at the end of the last run, or `None`.
    pub browser_window_state: Option<WindowState>,
    /// What the window opens at the start without a file on the command line.
    pub start_with: StartWith,
    /// Where Space and the Play button start the song. Older files have
    /// `space_start`: they do not tell a choice from the old default, so
    /// Sounder does not read it.
    pub space_starts_at: SpaceStart,
    /// The track preset for new MIDI tracks, or `None` for the factory default.
    pub default_midi_track: Option<PathBuf>,
}

/// The protocol of a control surface in the settings file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceKind {
    /// A Mackie Control surface.
    #[default]
    MackieControl,
    /// A Launchpad X.
    LaunchpadX,
    /// A Launchpad Mini MK3.
    LaunchpadMiniMk3,
    /// A Launchpad Pro MK3.
    LaunchpadProMk3,
}

impl SurfaceKind {
    /// All kinds, in the order of the settings list.
    pub const ALL: [SurfaceKind; 4] = [
        SurfaceKind::MackieControl,
        SurfaceKind::LaunchpadX,
        SurfaceKind::LaunchpadMiniMk3,
        SurfaceKind::LaunchpadProMk3,
    ];

    /// The protocol of the surface.
    pub fn protocol(self) -> sounder_io::surface::Protocol {
        use sounder_io::surface::Protocol;
        match self {
            SurfaceKind::MackieControl => Protocol::MackieControl,
            SurfaceKind::LaunchpadX => Protocol::LaunchpadX,
            SurfaceKind::LaunchpadMiniMk3 => Protocol::LaunchpadMiniMk3,
            SurfaceKind::LaunchpadProMk3 => Protocol::LaunchpadProMk3,
        }
    }
}

/// One control surface: its protocol and its MIDI ports.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceSetting {
    /// The protocol.
    pub kind: SurfaceKind,
    /// The ID of the MIDI input port of the surface.
    pub input: String,
    /// The ID of the MIDI output port of the surface.
    pub output: String,
}

/// The default port of the MCP server.
pub const DEFAULT_AGENT_PORT: u16 = 7_343;

/// The choices of [`Settings::listening_time_after`] in minutes.
pub const LISTENING_TIMES: [Option<u32>; 4] = [None, Some(45), Some(60), Some(90)];

/// The largest number of items in the recent list of the browser.
pub const MAX_RECENT: usize = 12;

/// The default height of the detail area in points. The synth box fits.
pub const DEFAULT_PANEL_HEIGHT: f32 = 360.0;

/// The heights of the detail area for the buttons "S", "M" and "L" in points.
/// "M" is [`DEFAULT_PANEL_HEIGHT`].
pub const PANEL_HEIGHTS: [(&str, f32); 3] =
    [("S", 240.0), ("M", DEFAULT_PANEL_HEIGHT), ("L", 520.0)];

/// The default part of the detail area width for the devices in the side-by-side mode.
pub const DEFAULT_SIDE_PART: f32 = 0.4;

/// The smallest part of the detail area width for the devices in the side-by-side mode.
pub const MIN_SIDE_PART: f32 = 0.2;

/// The largest part of the detail area width for the devices in the side-by-side mode.
pub const MAX_SIDE_PART: f32 = 0.8;

/// The default height of the lane under the notes of the clip editor in points.
pub const DEFAULT_LANE_HEIGHT: f32 = 80.0;

/// The smallest window width in points for the devices and the clip editor side by side.
pub const SIDE_BY_SIDE_WIDTH: f32 = 1_600.0;

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_device: None,
            block_size: None,
            sample_rate: None,
            input_device: None,
            midi_inputs: Vec::new(),
            midi_outputs: Vec::new(),
            clock_outputs: Vec::new(),
            clock_follow: None,
            midi_input: None,
            midi_output: None,
            theme: Theme::Dark,
            accent: Accent::Blue,
            line_light: LineLight::default(),
            synth_looks: SynthLooks::default(),
            plugin_folders: PluginFolders::default(),
            open_plugin_windows: true,
            threads: suggested_threads(),
            realtime: true,
            stream_threshold: DEFAULT_STREAM_THRESHOLD,
            warp_new_loops: true,
            cue_output: false,
            cue_volume: 0.0,
            preview_loudness: true,
            dim_level: crate::controller::DEFAULT_DIM,
            reference_files: Vec::new(),
            reference_match: true,
            listening_time_after: Some(60),
            cache_dir: None,
            device_panel_height: DEFAULT_PANEL_HEIGHT,
            detail_states: Vec::new(),
            session_mixer_row: false,
            keys_in_scale: false,
            eq_start_points: 5,
            mixer_routing: false,
            mixer_strip_width: DEFAULT_STRIP_WIDTH,
            mixer_fit_all: false,
            detail_tab: DetailTab::Devices,
            side_by_side: false,
            side_part: DEFAULT_SIDE_PART,
            open_recorded_clip: true,
            play_frame_rate: DEFAULT_PLAY_FRAME_RATE,
            play_steps: true,
            lane_height: DEFAULT_LANE_HEIGHT,
            show_browser: true,
            browser_window: false,
            browser_search: String::new(),
            browser_selected: None,
            browser_preview: false,
            browser_sort: SortOrder::default(),
            browser_uses: None,
            heard_marks: true,
            show_last_work: true,
            wheel_knobs: true,
            show_info: true,
            show_frame_times: false,
            user_folders: Vec::new(),
            favorites: Vec::new(),
            candidates: Vec::new(),
            recent: Vec::new(),
            whats_new_seen: String::new(),
            agent_server: false,
            agent_port: DEFAULT_AGENT_PORT,
            agent_token: String::new(),
            agent_paths: Vec::new(),
            surfaces: Vec::new(),
            view_tabs: Vec::new(),
            view_tabs_project: None,
            zoom: 1.0,
            larger_text: false,
            window: None,
            browser_window_state: None,
            start_with: StartWith::LastProject,
            space_starts_at: SpaceStart::default(),
            default_midi_track: None,
        }
    }
}

impl Settings {
    /// Read the settings from `path`. A missing file gives the defaults.
    ///
    /// # Errors
    ///
    /// Gives a message if the file exists but cannot be read or has an error.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        let mut settings: Self = ron::from_str(&text)
            .map_err(|error| format!("error in {}: {error}", path.display()))?;
        settings.threads = settings.threads.min(MAX_THREADS);
        settings.midi_inputs.extend(settings.midi_input.take());
        settings.midi_outputs.extend(settings.midi_output.take());
        if !settings.stream_threshold.is_finite() || settings.stream_threshold < 0.0 {
            settings.stream_threshold = DEFAULT_STREAM_THRESHOLD;
        }
        settings.candidates.truncate(MAX_CANDIDATES);
        if settings.browser_uses.is_none() && !settings.recent.is_empty() {
            settings.browser_uses = Some(Uses::from_recent(&settings.recent));
        }
        settings.zoom = clamp_zoom(settings.zoom);
        settings.mixer_strip_width = clamp_strip_width(settings.mixer_strip_width);
        settings.line_light = settings.line_light.checked();
        Ok(settings)
    }

    /// The choices of the monitor.
    pub fn monitor_choices(&self) -> MonitorChoices {
        MonitorChoices {
            dim_db: self.dim_level,
            match_loudness: self.reference_match,
            files: self.reference_files.clone(),
        }
    }

    /// Keep the choices of the monitor.
    pub fn set_monitor_choices(&mut self, choices: &MonitorChoices) {
        self.dim_level = choices.dim_db;
        self.reference_match = choices.match_loudness;
        self.reference_files.clone_from(&choices.files);
    }

    /// Count a browser item that the user added, and put it at the start of the recent
    /// list. The list keeps [`MAX_RECENT`] items.
    pub fn add_recent(&mut self, key: String) {
        self.browser_uses.get_or_insert_default().add(&key);
        self.recent.retain(|k| *k != key);
        self.recent.insert(0, key);
        self.recent.truncate(MAX_RECENT);
    }

    /// Add a browser item to the favorites, or remove it.
    pub fn toggle_favorite(&mut self, key: String) {
        if let Some(index) = self.favorites.iter().position(|k| *k == key) {
            self.favorites.remove(index);
        } else {
            self.favorites.push(key);
        }
    }

    /// Write the settings to `path`. The write is atomic: a temporary file, then a rename.
    ///
    /// # Errors
    ///
    /// Gives a message if the folder or the file cannot be written.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|error| format!("cannot write the settings: {error}"))?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)
                .map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
        }
        let temp = path.with_extension("ron.tmp");
        fs::write(&temp, text)
            .and_then(|()| fs::rename(&temp, path))
            .map_err(|error| format!("cannot write {}: {error}", path.display()))
    }
}

/// Give the path of the settings file, or `None` if the system gives no configuration folder.
pub fn settings_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(FILE_NAME))
}

impl Settings {
    /// Give the state of the detail area for a kind of view tab. A clip tab and
    /// the mixer use the full window until the user opens the area.
    pub fn detail_state(&self, kind: TabKind) -> DetailState {
        let saved = self.detail_states.iter().find(|(k, _)| *k == kind);
        saved.map_or(
            DetailState {
                hidden: matches!(kind, TabKind::Clip | TabKind::Mixer),
                height: self.device_panel_height,
            },
            |(_, state)| *state,
        )
    }

    /// Keep the state of the detail area for a kind of view tab.
    pub fn set_detail_state(&mut self, kind: TabKind, state: DetailState) {
        self.detail_states.retain(|(k, _)| *k != kind);
        self.detail_states.push((kind, state));
    }
}

/// Give an environment variable as a path, or `None` if it is not set or empty.
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Give the folder that the unit tests use for the settings and the data:
/// a test must never write into the folders of the user.
#[cfg(test)]
fn test_home() -> PathBuf {
    sounder_test_dir::process_dir().join("home")
}

/// Give the home folder of the user: `HOME`, or `USERPROFILE` on Windows.
pub fn home_dir() -> Option<PathBuf> {
    env_path("HOME").or_else(|| env_path("USERPROFILE"))
}

/// Give the configuration folder of Sounder for this platform.
fn config_dir() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(test_home().join("config"));
    #[allow(unreachable_code)]
    if cfg!(target_os = "windows") {
        env_path("APPDATA").map(|dir| dir.join("Sounder"))
    } else if cfg!(target_os = "macos") {
        home_dir().map(|home| home.join("Library/Application Support/Sounder"))
    } else {
        env_path("XDG_CONFIG_HOME")
            .or_else(|| home_dir().map(|home| home.join(".config")))
            .map(|dir| dir.join("sounder"))
    }
}

/// Give the data folder of Sounder for this platform (autosaves), or `None`
/// if the system gives no folder.
///
/// - Linux: `$XDG_DATA_HOME/sounder` (default `~/.local/share/sounder`).
/// - macOS: `~/Library/Application Support/Sounder`.
/// - Windows: `%LOCALAPPDATA%\Sounder`.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(test_home().join("data"));
    #[allow(unreachable_code)]
    if cfg!(target_os = "windows") {
        env_path("LOCALAPPDATA").map(|dir| dir.join("Sounder"))
    } else if cfg!(target_os = "macos") {
        home_dir().map(|home| home.join("Library/Application Support/Sounder"))
    } else {
        env_path("XDG_DATA_HOME")
            .or_else(|| home_dir().map(|home| home.join(".local/share")))
            .map(|dir| dir.join("sounder"))
    }
}

/// Give the default number of worker threads: the physical cores less one for
/// the audio thread. The threads of one core (SMT) count as one core. Without
/// a known topology, half of the processor threads count as cores.
pub fn suggested_threads() -> usize {
    sounder_io::realtime::physical_core_count()
        .or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get() / 2)
                .ok()
        })
        .map_or(0, |cores| cores.saturating_sub(1))
        .min(MAX_THREADS)
}

/// Give the state folder of Sounder for this platform (the view of each
/// project), or `None` if the system gives no folder.
///
/// - Linux: `$XDG_STATE_HOME/sounder` (default `~/.local/state/sounder`).
/// - macOS and Windows: the folder of [`data_dir`].
pub fn state_dir() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(test_home().join("state"));
    #[allow(unreachable_code)]
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        data_dir()
    } else {
        env_path("XDG_STATE_HOME")
            .or_else(|| home_dir().map(|home| home.join(".local/state")))
            .map(|dir| dir.join("sounder"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = sounder_test_dir::process_dir().join("settings");
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = temp_file("missing.ron");
        let _ = fs::remove_file(&path);
        assert_eq!(Settings::load(&path), Ok(Settings::default()));
    }

    #[test]
    fn save_and_load_round_trip() {
        let path = temp_file("round-trip.ron");
        let settings = Settings {
            output_device: Some("alsa:default".into()),
            block_size: Some(256),
            sample_rate: Some(44_100),
            input_device: Some("alsa:hw:1".into()),
            midi_inputs: vec!["in-1".into(), "in-2".into()],
            midi_outputs: vec!["out-1".into()],
            clock_outputs: vec!["Synth".into()],
            clock_follow: Some("Drum machine".into()),
            theme: Theme::Light,
            line_light: LineLight {
                mode: LightMode::Strobe,
                last_mode: LightMode::Strobe,
                strength: 0.8,
                speed: LightSpeed::HalfBeat,
                two_bars: true,
                color: LightColor::EachBar,
                follow_loudness: true,
                strobe_allowed: true,
            },
            space_starts_at: SpaceStart::Marker,
            threads: 3,
            stream_threshold: 30.0,
            warp_new_loops: false,
            cue_output: true,
            cue_volume: -6.0,
            cache_dir: Some("/tmp/cache".into()),
            show_browser: false,
            browser_window: true,
            session_mixer_row: true,
            keys_in_scale: true,
            eq_start_points: 3,
            mixer_routing: true,
            mixer_strip_width: 151.5,
            mixer_fit_all: true,
            show_info: false,
            show_frame_times: true,
            detail_tab: DetailTab::Clip,
            side_by_side: true,
            open_recorded_clip: false,
            play_frame_rate: 60,
            play_steps: false,
            user_folders: vec!["/music/samples".into()],
            favorites: vec!["effect:eq".into()],
            recent: vec!["instrument:synth".into()],
            browser_sort: SortOrder::LastUsed,
            browser_uses: Some(Uses::from_recent(&["effect:eq".into()])),
            view_tabs: vec![
                ViewTab::Mixer,
                ViewTab::Session,
                ViewTab::SlotClip(sounder_model::TrackId(2), 1),
                ViewTab::Arrangement,
                ViewTab::Devices(sounder_model::ChannelTarget::Master),
            ],
            view_tabs_project: Some("/music/song.sounder".into()),
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), Ok(settings));
        assert!(!path.with_extension("ron.tmp").exists());
    }

    /// The pause is the default also for a file with the old start marker.
    #[test]
    fn an_old_file_gets_the_pause_and_a_new_choice_stays() {
        let path = temp_file("space.ron");
        for old in ["Marker", "PlayPosition"] {
            fs::write(&path, format!("(space_start: {old}, threads: 2)")).unwrap();
            let settings = Settings::load(&path).unwrap();
            assert_eq!(settings.space_starts_at, SpaceStart::PlayPosition);
            assert_eq!(settings.threads, 2);
        }
        fs::write(&path, "(space_starts_at: Marker)").unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!(settings.space_starts_at, SpaceStart::Marker);
    }

    #[test]
    fn missing_values_get_defaults_and_bad_values_are_fixed() {
        let path = temp_file("partial.ron");
        fs::write(
            &path,
            "(theme: Light, threads: 999, stream_threshold: -5.0)",
        )
        .unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.threads, MAX_THREADS);
        assert_eq!(settings.stream_threshold, DEFAULT_STREAM_THRESHOLD);
        assert_eq!(settings.output_device, None);
        assert_eq!(settings.eq_start_points, 5);
    }

    /// Phase 143: `mixer_narrow` of an old file has no use now. The file loads.
    #[test]
    fn an_old_file_with_narrow_mixer_strips_loads() {
        let path = temp_file("old-mixer.ron");
        fs::write(&path, "(theme: Light, mixer_narrow: true, threads: 2)").unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!((settings.theme, settings.threads), (Theme::Light, 2));
        assert!(!settings.mixer_routing, "the routing starts closed");
        assert!(!settings.session_mixer_row);
        assert!(!settings.keys_in_scale, "the keys start as a piano");
        assert_eq!(settings.mixer_strip_width, DEFAULT_STRIP_WIDTH);
        assert!(!settings.mixer_fit_all);
        let text = ron::to_string(&settings).unwrap();
        assert!(!text.contains("mixer_narrow"), "{text}");
    }

    /// W-2: a width from a text editor stays in the range of the slider.
    #[test]
    fn a_bad_strip_width_is_fixed() {
        let path = temp_file("strip-width.ron");
        for (text, width) in [
            ("20", MIN_STRIP_WIDTH),
            ("9000.0", MAX_STRIP_WIDTH),
            ("NaN", DEFAULT_STRIP_WIDTH),
            ("96.0", 96.0),
        ] {
            fs::write(&path, format!("(mixer_strip_width: {text})")).unwrap();
            let settings = Settings::load(&path).unwrap();
            assert_eq!(settings.mixer_strip_width, width, "{text}");
        }
    }

    /// G-3: an old file gets the default light. A file from a text editor
    /// starts no strobe without the warning and has no strength out of the range.
    #[test]
    fn an_old_file_gets_the_quiet_light_and_a_strobe_needs_its_warning() {
        let path = temp_file("old-light.ron");
        fs::write(&path, "(theme: Light, threads: 2)").unwrap();
        let light = Settings::load(&path).unwrap().line_light;
        assert_eq!(light, LineLight::default());
        assert_eq!(light.mode, LightMode::Pulse);
        assert!(light.strength <= 0.5, "low");
        fs::write(&path, "(line_light: (mode: Strobe, strength: 9.0))").unwrap();
        let light = Settings::load(&path).unwrap().line_light;
        assert_eq!((light.mode, light.strength), (LightMode::Pulse, 1.0));
        fs::write(&path, "(line_light: (mode: Off, last_mode: Strobe))").unwrap();
        let mut light = Settings::load(&path).unwrap().line_light;
        light.toggle();
        assert_eq!(light.mode, LightMode::Pulse);
    }

    #[test]
    fn the_light_comes_back_with_its_last_mode() {
        let mut light = LineLight::default();
        light.set_mode(LightMode::Breathing);
        light.set_mode(LightMode::Off);
        light.set_mode(LightMode::Off);
        light.toggle();
        assert_eq!(light.mode, LightMode::Breathing);
        light.toggle();
        assert_eq!(light.mode, LightMode::Off);
    }

    #[test]
    fn recent_list_keeps_the_newest_items_once() {
        let mut settings = Settings::default();
        for index in 0..MAX_RECENT + 3 {
            settings.add_recent(format!("item {index}"));
        }
        settings.add_recent("item 5".into());
        assert_eq!(settings.recent.len(), MAX_RECENT);
        assert_eq!(settings.recent[0], "item 5");
        assert_eq!(settings.recent.iter().filter(|k| *k == "item 5").count(), 1);
        // The use counts know more items than the recent list.
        let uses = settings.browser_uses.as_ref().unwrap();
        assert_eq!(uses.len(), MAX_RECENT + 3);
        assert_eq!(uses.by_key()["item 5"].count, 2);
        settings.toggle_favorite("effect:eq".into());
        settings.toggle_favorite("effect:delay".into());
        settings.toggle_favorite("effect:eq".into());
        assert_eq!(settings.favorites, ["effect:delay"]);
    }

    #[test]
    fn old_single_ports_move_to_the_lists() {
        let path = temp_file("old-ports.ron");
        fs::write(
            &path,
            "(midi_input: Some(\"in-1\"), midi_output: Some(\"out-1\"))",
        )
        .unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!(settings.midi_inputs, ["in-1"]);
        assert_eq!(settings.midi_outputs, ["out-1"]);
        let text = ron::to_string(&settings).unwrap();
        assert!(!text.contains("midi_input:"), "{text}");
    }

    #[test]
    fn surfaces_round_trip_and_old_files_have_none() {
        let path = temp_file("surfaces.ron");
        let settings = Settings {
            surfaces: vec![SurfaceSetting {
                kind: SurfaceKind::LaunchpadMiniMk3,
                input: "in-9".into(),
                output: "out-9".into(),
            }],
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        fs::write(&path, "(theme: Light)").unwrap();
        assert!(Settings::load(&path).unwrap().surfaces.is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn window_and_interface_settings_round_trip_and_old_files_get_defaults() {
        let path = temp_file("window.ron");
        let settings = Settings {
            zoom: 1.3,
            larger_text: true,
            window: Some(WindowState {
                position: Some([10.0, 20.0]),
                size: [1200.0, 800.0],
                maximized: true,
                fullscreen: false,
                monitor: Some([1920.0, 1080.0]),
            }),
            start_with: StartWith::Demo,
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        fs::write(&path, "(theme: Light, zoom: 7.0)").unwrap();
        let old = Settings::load(&path).unwrap();
        assert_eq!(old.zoom, MAX_ZOOM);
        assert_eq!(old.window, None);
        assert_eq!(old.start_with, StartWith::LastProject);
        assert!(!old.larger_text);
        let _ = fs::remove_file(&path);
    }

    /// Phase 142: the plugin folders and the look round-trip. An old file has
    /// only the standard folders, the blue accent and the own look of each synth.
    #[test]
    fn plugin_folders_and_looks_round_trip_and_old_files_get_defaults() {
        let path = temp_file("plugin-folders.ron");
        let mut settings = Settings {
            accent: Accent::Amber,
            synth_looks: SynthLooks {
                window: true,
                changed: vec![("FM6".into(), "Mono".into())],
            },
            ..Settings::default()
        };
        settings.plugin_folders.vst3.own = vec!["/plugins/vst3 with space".into()];
        settings.plugin_folders.clap.off = vec!["/usr/lib/clap".into()];
        settings.open_plugin_windows = false;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        fs::write(&path, "(theme: Light)").unwrap();
        let old = Settings::load(&path).unwrap();
        assert_eq!(old.plugin_folders, PluginFolders::default());
        assert!(old.open_plugin_windows);
        assert_eq!(old.accent, Accent::Blue);
        assert_eq!(old.synth_looks, SynthLooks::default());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn zoom_is_clamped_to_steps() {
        assert_eq!(clamp_zoom(1.0), 1.0);
        assert_eq!(clamp_zoom(0.5), MIN_ZOOM);
        assert_eq!(clamp_zoom(f32::NAN), 1.0);
        assert!((clamp_zoom(1.34) - 1.3).abs() < 1e-6);
    }

    #[test]
    fn start_choice_falls_back_from_last_project_to_template_demo_and_empty() {
        let last = Some(PathBuf::from("/music/last.sounder"));
        let template = Some(PathBuf::from("/templates/Default.sounder"));
        let resolve =
            |choice: StartWith, last: &Option<PathBuf>, template: &Option<PathBuf>, demo| {
                choice.resolve(last.clone(), template.clone(), demo)
            };
        use StartProject as P;
        use StartWith as W;
        assert_eq!(
            resolve(W::LastProject, &last, &template, true),
            P::Project("/music/last.sounder".into())
        );
        assert_eq!(
            resolve(W::LastProject, &None, &template, true),
            P::Template("/templates/Default.sounder".into())
        );
        assert_eq!(resolve(W::LastProject, &None, &None, true), P::Demo);
        assert_eq!(resolve(W::LastProject, &None, &None, false), P::Empty);
        assert_eq!(
            resolve(W::Template, &last, &template, true),
            P::Template("/templates/Default.sounder".into())
        );
        assert_eq!(resolve(W::Template, &last, &None, true), P::Demo);
        assert_eq!(resolve(W::Demo, &last, &template, true), P::Demo);
        assert_eq!(resolve(W::Demo, &last, &template, false), P::Empty);
        assert_eq!(resolve(W::Empty, &last, &template, true), P::Empty);
    }

    #[test]
    fn broken_file_gives_error() {
        let path = temp_file("broken.ron");
        fs::write(&path, "(theme: ").unwrap();
        assert!(Settings::load(&path).is_err());
    }

    #[test]
    fn suggested_threads_is_in_range() {
        let threads = suggested_threads();
        assert!(threads <= MAX_THREADS);
        let cores = sounder_io::realtime::physical_core_count();
        if let Some(cores) = cores {
            assert_eq!(threads, (cores - 1).min(MAX_THREADS));
        }
        assert_eq!(Settings::default().threads, threads);
    }

    #[test]
    fn detail_states_are_apart_and_old_files_have_the_defaults() {
        let old: Settings = ron::from_str("(device_panel_height: 240.0)").unwrap();
        for (kind, hidden) in [
            (TabKind::Session, false),
            (TabKind::Arrangement, false),
            (TabKind::Mixer, true),
            (TabKind::Clip, true),
        ] {
            let state = old.detail_state(kind);
            assert_eq!((state.hidden, state.height), (hidden, 240.0), "{kind:?}");
        }
        let mut new = old;
        let state = DetailState {
            hidden: false,
            height: 400.0,
        };
        new.set_detail_state(TabKind::Mixer, state);
        new.set_detail_state(TabKind::Mixer, state);
        let text = ron::to_string(&new).unwrap();
        let read: Settings = ron::from_str(&text).unwrap();
        assert_eq!(read.detail_states, [(TabKind::Mixer, state)]);
        assert!(read.detail_state(TabKind::Clip).hidden);
    }

    /// The first start after an update counts the recent items. A reset stays a reset.
    #[test]
    fn the_use_counts_start_with_the_recent_items() {
        let dir = sounder_test_dir::TestDir::new("uses");
        let path = dir.join(FILE_NAME);
        fs::write(&path, r#"(recent: ["effect:eq", "effect:delay"])"#).unwrap();
        let mut settings = Settings::load(&path).unwrap();
        let used = settings.browser_uses.clone().unwrap();
        assert_eq!(used.by_key()["effect:eq"].age, 0);
        assert_eq!(used.by_key()["effect:delay"].count, 1);
        settings.browser_uses = Some(Uses::default());
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
    }

    /// Phase 191: the state of the browser and its two switches.
    #[test]
    fn the_browser_state_round_trips_and_old_files_get_defaults() {
        let dir = sounder_test_dir::TestDir::new("browser");
        let path = dir.join(FILE_NAME);
        let settings = Settings {
            browser_search: "kick".into(),
            browser_selected: Some("sample:/kicks/a.wav".into()),
            browser_preview: true,
            preview_loudness: false,
            heard_marks: false,
            show_last_work: false,
            wheel_knobs: false,
            dim_level: -20.0,
            reference_files: vec!["/songs/a b.flac".into()],
            reference_match: false,
            listening_time_after: None,
            candidates: vec!["sample:/kicks/a.wav".into(), "effect:eq".into()],
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        fs::write(&path, "(show_browser: true)").unwrap();
        let old = Settings::load(&path).unwrap();
        assert!(old.preview_loudness && old.heard_marks && old.show_last_work && old.wheel_knobs);
        assert!(!old.browser_preview);
        assert_eq!(
            (old.browser_sort, &old.browser_uses),
            (SortOrder::Name, &None)
        );
        assert!(old.candidates.is_empty());
        assert_eq!(old.monitor_choices(), MonitorChoices::default());
        assert_eq!(old.listening_time_after, Some(60));
        assert_eq!(
            (old.browser_search.as_str(), old.browser_selected),
            ("", None)
        );
    }
}
