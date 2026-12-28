//! The controller: owns the project and the engine handle, keeps the audio
//! output running and changes the project for the user interface.
//!
//! The console and the window use the same controller. The controller never
//! prints. It gives messages for the user as [`Notice`] values and gives
//! errors as `Result` values.
//!
//! The UI thread calls [`Controller::tick`] often: in the console every 50 ms,
//! in the window at each frame. The controller never waits for the audio thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use sounder_engine::{Command, EngineSettings, LaneStatus, TrackId, WorkerPool};
use sounder_io::audio::OutputRequest;
use sounder_model::{DeviceModel, History, Project};
use sounder_plugin::{Catalog, PluginHost};

use crate::candidates::Candidates;
use crate::importer::{ImportKind, Importer};
use crate::midi_io::MidiIo;

mod agent_marks;
pub mod analyzers;
mod arrange_lines;
#[cfg(test)]
mod arrange_undo_tests;
pub use agent_marks::Fingerprints;
mod audio_output;
mod automation;
mod automation_groups;
mod band_solo;
mod browser;
pub mod chain_patch;
mod channels;
mod clip_repeat;
mod clipboard;
mod clips;
pub mod compare;
mod control;
mod devices;
pub mod distortion;
mod drop_plan;
mod drums;
mod edits;
mod engine_link;
pub mod eq;
mod feedback;
mod hardware;
mod imports;
mod impulse_jobs;
#[cfg(test)]
mod journal_tests;
mod keys;
pub mod level_history;
mod levels;
mod lines;
mod live_steps;
mod load;
#[cfg(test)]
mod message_style;
mod midi;
mod midi_files;
mod midi_record;
mod midi_tools;
mod mixing;
pub mod mods;
mod modulation;
mod modulation_route;
mod monitor;
pub mod note_history;
mod notes;
mod notices;
mod pad_pictures;
mod patches;
mod play_source;
mod plugins;
mod presets;
mod preview;
mod project;
mod racks;
mod realtime;
mod route;
mod routing;
mod sampler_warp;
#[cfg(test)]
mod save_drift_tests;
mod scenes;
mod sections;
mod shapes;
mod side_listen;
mod slots;
mod song;
mod status;
mod surfaces;
pub mod synth_edit;
mod timeline;
mod track_place;
mod track_presets;
mod tracks;
mod transport;
mod try_sound;
mod usual_params;
mod warp_queue;
mod waves;
pub mod zone_pictures;
mod zones;

use audio_output::{DEFAULT_DEVICE_CHECK_INTERVAL, RunningAudio};
use realtime::Realtime;
use transport::TempoKey;

pub use arrange_lines::{ArrangeError, ArrangePlace, GridPart};
pub use audio_output::output_devices;
pub use automation::{ClipRef, TargetInfo, ValueScale};
#[cfg(test)]
pub use automation_groups::Usual;
pub use automation_groups::{AutomationGroup, AutomationParam, ChannelPart, TargetLabel};
pub use browser::Place;
pub use clipboard::{bars_text, clips_word};
pub use clips::MAX_CLIP_BARS;
pub use devices::DeviceChoice;
pub use drop_plan::DropPlan;
pub use drums::PadUse;
pub use feedback::VoiceTime;
pub use levels::Meters;
pub use load::{CpuLoad, LoadLevel, percent, whole};
pub use midi::{LearnTarget, midi_inputs, midi_outputs};
pub use midi_record::RecordLength;
pub use midi_tools::{DEFAULT_SCALE, Generator, NoteTool};
pub use mixing::{
    RangeBounce, RenderMode, RenderRegion, Stem, TrackDrop, live_project, live_tracks,
    rest_project, stem_project,
};

pub use modulation::{ModulationView, is_bipolar};
pub use monitor::{DEFAULT_DIM, DIM_LEVELS, LoadedReference, MonitorChoices, REFERENCE_STEP};
pub use notes::NotePlace;
pub use notices::{Notice, NoticeKind};
pub use patches::PatchOwner;
pub use play_source::Heard;
pub use plugins::{
    FolderLine, Rescan, ScanState, other_format, register_builtin_synths, scan_cache_file,
    scan_catalog,
};

pub use preview::{PREVIEW_TEMPO, PresetFacts};
pub use project::{
    Exporter, engine_settings, export_text, read_project, threads_text, transport_file,
};

pub use racks::ChainChange;
pub use route::RoutePreset;
pub use routing::KEYBOARD_PORT_NAME;
pub use shapes::{AutomationShape, ScaleFrom, ShapeEdit};
pub use surfaces::open_surface_index;
pub use track_place::NewPlace;
pub use tracks::{InstrumentChoice, NewTrack};
pub use try_sound::{TriedSample, Try, TryRequest, TrySound, TryView};

/// The time for the fade-out before the output stops. It is longer than the engine
/// ramp and the metronome click.
const FADE_OUT: Duration = Duration::from_millis(60);

/// The controller. See the module documentation.
pub struct Controller {
    request: OutputRequest,
    /// The engine state that the user set and the last known play position.
    /// A new engine starts with these values.
    settings: EngineSettings,
    /// The start of a new EQ and the point that the user listens to.
    eq: eq::EqState,
    /// The band of a distortion whose level the window shows.
    distortion: distortion::DistortionState,
    /// The band of a device that sounds alone.
    band_solo: Option<band_solo::BandRef>,
    /// The levels of the last seconds for the pictures of the dynamics devices.
    histories: level_history::Histories,
    /// What the window shows of the analyzer devices.
    analyzers: analyzers::Analyzers,
    /// The device whose side-chain the user hears.
    side_listening: Option<sounder_engine::DeviceId>,
    /// The mix: tracks, return tracks, master. A new render graph comes from it.
    project: Project,
    audio: Option<RunningAudio>,
    /// The highest output peak since the last [`Controller::take_peak`].
    peak: f32,
    /// The gain of the cue output (channels 3 and 4), or `None` for off.
    cue: Option<f32>,
    /// The lowest limiter gain since the last [`Controller::take_peak`].
    limiter_gain: f32,
    /// The lowest limiter gain since the last [`Controller::take_recent_limiter_gain`].
    recent_limiter_gain: f32,
    meters: Meters,
    /// The last session state of each track from the engine.
    session: HashMap<TrackId, LaneStatus>,
    xruns: u64,
    /// The time of the next try to open the output. `None` if the output runs.
    restart_at: Option<Instant>,
    next_default_check: Instant,
    importer: Importer,
    /// Asks the window for a frame (see [`Controller::wake`]).
    wake: sounder_core::wake::Wake,
    /// The pictures of the drum pads (see [`Controller::pad_picture`]).
    pad_pictures: std::cell::RefCell<pad_pictures::PadPictures>,
    /// The zones of the Workstations with their waveforms (see [`Controller::zone_view`]).
    zone_pictures: std::cell::RefCell<zone_pictures::ZonePictures>,
    /// The step that a test reports (see [`Controller::live_step`]).
    #[cfg(test)]
    reported_step: Option<(TrackId, Option<usize>)>,
    /// The impulses that a worker thread makes (see [`Controller::impulse_picture`]).
    impulse_jobs: std::cell::RefCell<impulse_jobs::ImpulseJobs>,
    /// The last tempo map at 48 kHz and its key (see [`Controller::tempo_timeline_48k`]).
    tempo_cache: std::sync::Mutex<Option<(TempoKey, Arc<sounder_core::time::TempoTimeline>)>>,
    notices: Vec<Notice>,
    midi: MidiIo,
    /// The MIDI recordings in progress and the overdub.
    record: midi_record::RecordState,
    /// The position of the last jump, for the start marker of the window.
    located: Option<f64>,
    /// The keys track and the overdub of one clip.
    keys: keys::KeysState,
    /// The MIDI clock output and the clock follow.
    clock: routing::ClockState,
    learn: midi::Learn,
    /// The open control surfaces.
    surfaces: surfaces::Surfaces,
    /// The engine commands of a controller without an audio output, for the tests.
    #[cfg(test)]
    pub(crate) sent: Vec<String>,
    /// The new render graphs, also without an audio output, for the journal: the number of the
    /// commands in `sent` before the graph, and the slots whose clips play on.
    #[cfg(test)]
    rebuilds: Vec<(usize, Vec<(TrackId, usize)>)>,
    /// The modulator that waits in the map mode for a click on a knob.
    modulation_map: Option<sounder_engine::DeviceId>,
    /// The tap tempo times and the tempo nudge.
    tempo_tools: control::TempoTools,
    /// The undo and redo history of the project.
    history: History,
    /// The tracks, clips and devices that an agent changed (see `agent_marks`).
    agent_marks: agent_marks::AgentMarks,
    /// Tells if a tool call of an agent runs now.
    agent_editing: bool,
    /// Who started the transport.
    play_owner: agent_marks::PlayOwner,
    /// The name of the last preset that each plugin loaded or saved.
    preset_names: HashMap<sounder_plugin::Owner, String>,
    /// The track preset for new MIDI tracks, from the settings.
    default_midi_track: Option<PathBuf>,
    /// The automated plugin values that the VST3 controllers have, by owner and
    /// parameter index (see [`Controller::sync_automated_plugins`]).
    synced_automation: HashMap<(sounder_plugin::Owner, usize), f32>,
    /// The controls that the user holds in plugin windows (owner and parameter
    /// index), and if the drag has its undo step already.
    plugin_edits: HashMap<(sounder_plugin::Owner, usize), bool>,
    /// The new plugin whose window opens when it runs, and the time of the insert.
    new_plugin_window: Option<(sounder_plugin::Owner, Instant)>,
    timeline: timeline::TimelineState,
    automation: automation::AutomationState,
    /// The project file, the autosave and the export.
    file: project::ProjectState,
    /// The notes of the project and the names of the last edits.
    notes: notes::ProjectNotes,
    /// The plugin instances of the project.
    plugins: PluginHost,
    plugin_scan: plugins::PluginScan,
    /// The worker threads for the tracks, or `None` for the audio thread only.
    pool: Option<Arc<WorkerPool>>,
    /// The real-time priority of the audio thread and the workers.
    realtime: Realtime,
    load: CpuLoad,
    /// The transport commands that wait for the engine.
    link: engine_link::EngineLink,
    scenes: scenes::SceneState,
    /// What plays, the arrangement or the grid, and the cells that played last.
    play_source: play_source::PlaySource,
    /// The device that [`Controller::copy_device`] copied.
    device_clipboard: Option<DeviceModel>,
    feedback: feedback::Feedback,
    preview: browser::PreviewState,
    /// What the person hears: "Dim", "Mono", the reference and the listening time.
    monitor: monitor::MonitorControl,
    /// The browser items that the person or an agent put aside.
    candidates: Candidates,
    /// The sound that a person tries, and its phrase.
    trying: Option<Try>,
    phrase: Option<try_sound::Phrase>,
    try_loads: try_sound::TryLoads,
    /// The renders and the frozen tracks.
    mix: mixing::MixState,
    edits: edits::EditState,
    /// The track with the note repeat on and the step length in ticks.
    note_repeat: Option<(TrackId, f64)>,
    /// The latency measures of external instruments and the loads of impulse files.
    hardware: hardware::HardwareState,
}

impl Controller {
    /// Make a controller. Call [`Controller::start_audio`] to start the output.
    ///
    /// `plugin_cache` is the folder for the plugin scan cache, or `None` for no cache.
    pub fn new(request: OutputRequest, importer: Importer, plugin_cache: Option<PathBuf>) -> Self {
        let wake = sounder_core::wake::Wake::new();
        let mut controller = Self {
            request,
            settings: EngineSettings::default(),
            eq: eq::EqState::default(),
            distortion: distortion::DistortionState::default(),
            band_solo: None,
            histories: level_history::Histories::default(),
            side_listening: None,
            analyzers: analyzers::Analyzers::default(),
            project: Project::new(),
            audio: None,
            peak: 0.0,
            cue: None,
            limiter_gain: 1.0,
            recent_limiter_gain: 1.0,
            meters: Meters::default(),
            session: HashMap::new(),
            xruns: 0,
            restart_at: None,
            next_default_check: Instant::now() + DEFAULT_DEVICE_CHECK_INTERVAL,
            importer,
            pad_pictures: pad_pictures::PadPictures::new(wake.clone()).into(),
            zone_pictures: zone_pictures::ZonePictures::new(wake.clone()).into(),
            #[cfg(test)]
            reported_step: None,
            impulse_jobs: impulse_jobs::ImpulseJobs::new(wake.clone()).into(),
            wake: wake.clone(),
            tempo_cache: std::sync::Mutex::new(None),
            notices: Vec::new(),
            agent_marks: agent_marks::AgentMarks::default(),
            agent_editing: false,
            play_owner: agent_marks::PlayOwner::Person,
            midi: MidiIo::new(),
            record: midi_record::RecordState::default(),
            located: None,
            keys: keys::KeysState::default(),
            clock: routing::ClockState::default(),
            learn: midi::Learn::default(),
            surfaces: surfaces::Surfaces::default(),
            #[cfg(test)]
            sent: Vec::new(),
            #[cfg(test)]
            rebuilds: Vec::new(),
            modulation_map: None,
            tempo_tools: control::TempoTools::default(),
            history: History::new(),
            preset_names: HashMap::new(),
            default_midi_track: None,
            synced_automation: HashMap::new(),
            plugin_edits: HashMap::new(),
            new_plugin_window: None,
            timeline: timeline::TimelineState::new(default_record_dir()),
            automation: automation::AutomationState::default(),
            file: project::ProjectState::default(),
            plugins: PluginHost::new(Catalog::default()),
            plugin_scan: plugins::PluginScan::new(plugin_cache),
            pool: None,
            realtime: Realtime::default(),
            load: CpuLoad::default(),
            link: engine_link::EngineLink::default(),
            scenes: scenes::SceneState::default(),
            play_source: play_source::PlaySource::default(),
            device_clipboard: None,
            feedback: feedback::Feedback::default(),
            preview: browser::PreviewState::default(),
            monitor: monitor::MonitorControl::default(),
            candidates: Candidates::default(),
            trying: None,
            phrase: None,
            try_loads: try_sound::TryLoads::default(),
            mix: mixing::MixState::default(),
            edits: edits::EditState::default(),
            notes: notes::ProjectNotes::default(),
            note_repeat: None,
            hardware: hardware::HardwareState::default(),
        };
        controller.keep_transport_values();
        controller.midi.set_wake(wake);
        controller
    }

    /// Do the regular work: read the engine status, handle stream events and
    /// finished imports, restart a lost output and follow the default device.
    pub fn tick(&mut self) {
        self.read_engine_status();
        self.send_waiting();
        self.check_heavy(Instant::now());
        self.spectrum_tick();
        self.handle_plugins();
        self.handle_controls();
        self.surfaces_tick();
        self.handle_sync();
        self.overdub_tick();
        self.handle_stream_events();
        self.promote_audio_thread();
        self.update_input_monitoring();
        while let Some(done) = self.importer.poll() {
            self.handle_import(done);
        }
        self.handle_warp_results();
        self.impulse_tick();
        self.preview_tick();
        self.monitor_tick();
        self.phrase_tick();
        self.autosave_tick();
        self.poll_export();
        self.poll_render();
        self.check_band_solo();
        self.check_side_listen();
        // A stop of the transport ends all automation touches.
        self.end_touches(!self.settings.playing);

        if self.restart_at.is_some_and(|at| Instant::now() >= at) {
            self.try_restart();
        }

        if Instant::now() >= self.next_default_check {
            self.next_default_check = Instant::now() + DEFAULT_DEVICE_CHECK_INTERVAL;
            self.follow_default_device();
        }
    }

    /// The signal that the engine and the MIDI input use to wake the
    /// window while the transport stops. The window watches its count.
    pub fn wake(&self) -> sounder_core::wake::Wake {
        self.wake.clone()
    }

    /// The time of the next job of [`Controller::tick`] that must not wait
    /// for the next idle frame of the window: a restart of the output, the
    /// commands that wait for the engine, the "Wait" of the Play button, or the notes
    /// of a try.
    pub fn next_due(&self) -> Option<Instant> {
        let phrase = self.phrase.as_ref().and_then(|phrase| phrase.due());
        [self.restart_at, self.link_due(), phrase]
            .into_iter()
            .flatten()
            .min()
    }

    /// The engine settings and the last known play position.
    pub fn settings(&self) -> &EngineSettings {
        &self.settings
    }

    /// The project.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Fade out and stop the output. Thus the stop has no click. A running
    /// export stops first and removes its unfinished file (D104).
    pub fn shutdown(mut self) {
        self.wait_export(true);
        // Stop the transport too: no new metronome click starts, and the last click ends.
        self.send(Command::SetVolume(0.0));
        if self.settings.playing {
            self.send(Command::Stop);
        }
        if self.audio.is_some() {
            thread::sleep(FADE_OUT);
        }
        drop(self.audio.take());
        // A clean stop: no recovery is necessary at the next start.
        self.remove_autosave_at_stop();
        tracing::info!("Sounder stopped");
    }
}

/// Give the file name of a path for people, or the full path if it has no file name.
fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Give the default folder for audio recordings: `Sounder/Recordings` in the
/// home folder, or in the system temporary folder without a home folder.
fn default_record_dir() -> PathBuf {
    crate::settings::home_dir().map_or_else(
        || std::env::temp_dir().join("sounder-recordings"),
        |home| home.join("Sounder").join("Recordings"),
    )
}

/// Make a controller without an audio output for the tests. The project changes
/// work, and no render graph goes anywhere.
#[cfg(test)]
pub(crate) fn offline_controller() -> Controller {
    let cache = sounder_test_dir::process_dir().join("cache");
    let importer = Importer::new(cache, 60.0).expect("the disk thread starts");
    Controller::new(OutputRequest::default(), importer, None)
}
