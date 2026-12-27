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
use std::time::{Duration, Instant, SystemTime};

use sounder_core::time::{TimeSignature, bar_to_ticks};
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, Engine, EngineHandle,
    EngineSettings, FULL_VELOCITY, LaneStatus, LaunchMode, LoopRange, Loudness, MeterLevels,
    Quantization, Queued, ReturnId, Status, TrackId, WorkerPool,
};
use sounder_io::audio::{self, AudioOutput, OutputDevice, OutputRequest, StreamEvent};
use sounder_io::import::ImportedAudio;
use sounder_model::{
    AudioTimelineClip, AutomationTarget, ClipModel, DeviceModel, History, Project, SlotClip,
    SlotModel, SlotState, TimelineClip, TimelineContent, TransportValues,
};
use sounder_plugin::{Catalog, PluginHost};

use crate::candidates::Candidates;
use crate::importer::{ImportDone, ImportKind, Importer};
use crate::midi_io::MidiIo;

mod agent_marks;
pub mod analyzers;
mod arrange_lines;
#[cfg(test)]
mod arrange_undo_tests;
pub use agent_marks::Fingerprints;
mod automation;
mod automation_groups;
mod band_solo;
mod browser;
pub mod chain_patch;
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
mod impulse_jobs;
mod keys;
pub mod level_history;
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
mod pad_pictures;
mod patches;
mod play_source;
mod plugins;
mod presets;
mod preview;
mod project;
mod racks;
mod route;
mod routing;
mod sampler_warp;
#[cfg(test)]
mod save_drift_tests;
mod scenes;
mod sections;
mod shapes;
mod side_listen;
mod song;
mod surfaces;
pub mod synth_edit;
mod timeline;
mod track_place;
mod track_presets;
mod tracks;
mod try_sound;
mod usual_params;
mod warp_queue;
mod waves;
pub mod zone_pictures;
mod zones;

pub use arrange_lines::{ArrangeError, ArrangePlace, GridPart};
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

/// The time between two tries to open the output again after a device loss.
const RESTART_INTERVAL: Duration = Duration::from_secs(2);

/// The time between two checks of the default output device.
const DEFAULT_DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// The key of the cached tempo map: the project revision, the tempo bits and the time signature.
type TempoKey = (u64, u64, sounder_core::time::TimeSignature);

/// The time for the fade-out before the output stops. It is longer than the engine
/// ramp and the metronome click.
const FADE_OUT: Duration = Duration::from_millis(60);

/// The largest number of notices that the controller keeps.
const MAX_NOTICES: usize = 100;

/// The audio callback size for plugin processes when the device does not
/// tell its block size, in frames.
const DEFAULT_PLUGIN_BLOCK: u32 = 1024;

/// The kind of a message for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    /// Information, for example a loaded file.
    Info,
    /// A result that no person waits for, for example the plugin scan of the
    /// start. It goes to the "Messages" window only.
    Log,
    /// An error, for example a file that cannot be decoded.
    Error,
}

/// A message for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The kind of the message.
    pub kind: NoticeKind,
    /// The text of the message.
    pub text: String,
}

/// The data of the running audio device, for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// The device name.
    pub name: String,
    /// The device ID.
    pub id: String,
    /// The sample rate in Hz.
    pub sample_rate: u32,
    /// The number of output channels.
    pub channels: u16,
    /// The sample format, for example `f32`.
    pub format: String,
    /// The block size in frames, or `None` if the driver does not tell it.
    pub block_size: Option<u32>,
}

/// The meter values that the UI thread keeps.
#[derive(Default)]
pub struct Meters {
    /// The last levels of each channel.
    pub levels: HashMap<ChannelTarget, MeterLevels>,
    /// The highest peak of each channel since the last clear.
    pub hold: HashMap<ChannelTarget, [f32; 2]>,
    /// The loudness of the master output since the last play start, or
    /// `None` before the first report.
    pub master_loudness: Option<Loudness>,
}

/// The audio output and the engine handle that belongs to it.
/// The real-time priority of the audio thread and the worker threads.
#[derive(Debug)]
struct Realtime {
    /// The setting: ask for real-time priority.
    wanted: bool,
    /// The system thread ID of the last audio thread that got a request.
    audio_thread: i32,
    /// The result for the audio thread, `None` before the first request.
    audio: Option<bool>,
    /// The number of workers with real-time priority.
    workers: usize,
    /// The system took the priority back (CPU time limit). No new requests.
    demoted: bool,
}

impl Default for Realtime {
    fn default() -> Self {
        Self {
            wanted: true,
            audio_thread: 0,
            audio: None,
            workers: 0,
            demoted: false,
        }
    }
}

struct RunningAudio {
    output: AudioOutput,
    engine: EngineHandle,
}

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
    /// The A/B compare of each instrument (see [`compare`]).
    compare: HashMap<sounder_plugin::Owner, compare::Compare>,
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

/// A report of the engine about what plays.
enum Report {
    Block(sounder_engine::BlockStatus),
    Lane(TrackId, LaneStatus),
    Scene(sounder_engine::SceneStatus),
    /// The tempo and the time signature that play now.
    Values(f64, TimeSignature),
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
            modulation_map: None,
            tempo_tools: control::TempoTools::default(),
            history: History::new(),
            preset_names: HashMap::new(),
            default_midi_track: None,
            compare: HashMap::new(),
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

    /// Open the output device and start a new engine on it.
    ///
    /// # Errors
    ///
    /// Gives an error if the device cannot be opened or the stream cannot start.
    pub fn start_audio(&mut self) -> anyhow::Result<()> {
        let device = OutputDevice::open(&self.request)?;
        let rate = device.sample_rate();
        // A new engine plays the arrangement. The cells of a grid that plays
        // start again when the output runs.
        let resume_grid = self.is_grid_playing() && !self.timeline.recording;
        let settings = EngineSettings {
            playing: self.settings.playing && !resume_grid,
            ..self.settings
        };
        let (mut engine, mut handle) = Engine::new(rate as f32, &settings);
        engine.set_midi_clock(self.midi.clock());
        engine.set_wake(self.wake.clone());
        self.midi.connect_engine(&mut handle);
        // The processors of the old engine are gone: all plugins start new, with their saved state.
        self.plugins.retire_all();
        self.plugins.collect(&[]);
        engine.set_graph(self.compile_graph(rate));
        engine.set_worker_pool(self.pool.clone());
        // Before the first sample: a new device never plays louder than the old one.
        engine.set_monitor(self.monitor_state(rate));

        // Clips with a different sample rate need a new import. They play when it is ready.
        let wrong_rate = |clip: &ClipModel| clip.sample_rate != rate;
        let wrong_slot_rate = |audio: &AudioTimelineClip| wrong_rate(&audio.clip);
        let mut reload = Vec::new();
        for track in self.project.tracks() {
            for clip in &track.clips {
                if let TimelineContent::Audio(audio) = &clip.content
                    && wrong_rate(&audio.clip)
                    && let Some(file) = &clip.file
                    && !reload.iter().any(|(f, _)| f == file)
                {
                    reload.push((file.clone(), ImportKind::ReloadClips));
                }
            }
            for (scene, slot) in track.slots.iter().enumerate() {
                if let Some(slot) = slot
                    .as_ref()
                    .filter(|s| s.clip.audio().is_some_and(wrong_slot_rate))
                    && let Some(file) = &slot.file
                {
                    reload.push((file.clone(), ImportKind::ReloadSlot(track.id, scene)));
                }
            }
            let samples = track
                .instrument
                .iter()
                .flat_map(|i| i.samples.iter().enumerate());
            for (index, sample) in samples {
                if let Some(sample) = sample
                    && sample.buffer.sample_rate() != rate
                    && let Some(file) = &sample.file
                {
                    reload.push((file.clone(), ImportKind::ReloadSample(track.id, index)));
                }
            }
        }
        for (path, kind) in reload {
            tracing::info!(?kind, "Sample rate changed. Loading the file again");
            self.importer.start(path, kind, rate);
        }
        self.start_waiting_imports(rate);
        // The new engine starts without session clips. It reports its state.
        self.session.clear();
        // The loads of the old engine say nothing about the new one.
        self.load = CpuLoad::default();
        self.link.new_engine();

        let output = device.start(move |buffer, channels| engine.process(buffer, channels))?;

        let device = output.device();
        tracing::info!(
            device = device.name(),
            id = device.id(),
            sample_rate = device.sample_rate(),
            channels = device.channels(),
            format = %device.sample_format(),
            block_size = ?output.block_size(),
            "Audio output started"
        );
        let restart_plugins = self
            .plugins
            .set_audio_block(output.block_size().unwrap_or(DEFAULT_PLUGIN_BLOCK));
        self.audio = Some(RunningAudio {
            output,
            engine: handle,
        });
        if restart_plugins {
            // The plugin processes need a lag that covers one audio callback.
            self.rebuild_graph();
        }
        self.restart_at = None;
        // The new engine starts without the states that are not in the project.
        if let Some(gain) = self.cue {
            self.send(Command::SetCue(Some(gain)));
        }
        self.send_clock_settings();
        self.send(Command::SetOverdub(self.overdub()));
        self.keys.engine_restarted();
        self.sync_keys();
        self.send_scope();
        self.send_traced();
        if self.timeline.recording {
            self.send(Command::SetArrangementRecord(true));
            self.send(Command::SetRecordMidi(true));
        }
        if resume_grid {
            self.resume_grid();
        }
        Ok(())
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

    // --- State for the views ---

    /// The engine settings and the last known play position.
    pub fn settings(&self) -> &EngineSettings {
        &self.settings
    }

    /// The project.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The meter values.
    pub fn meters(&self) -> &Meters {
        &self.meters
    }

    /// Clear the peak hold of all meters.
    pub fn clear_meter_hold(&mut self) {
        self.meters.hold.clear();
    }

    /// Clear the peak hold of the meter of one channel.
    pub fn clear_channel_hold(&mut self, target: ChannelTarget) {
        self.meters.hold.remove(&target);
    }

    /// Clear the measures of a loudness meter device, or of the master loudness (`None`).
    pub fn reset_loudness(&mut self, device: Option<sounder_engine::DeviceId>) {
        match device {
            Some(id) => {
                self.feedback.clear_loudness(id);
                self.analyzers.loudness.clear(id);
            }
            None => self.meters.master_loudness = None,
        }
        self.send(Command::ResetLoudness(device));
    }

    /// The CPU load of the engine and of each track.
    pub fn cpu_load(&self) -> &CpuLoad {
        &self.load
    }

    /// The number of worker threads for the tracks. 0 means the audio thread only.
    pub fn threads(&self) -> usize {
        self.pool.as_ref().map_or(0, |pool| pool.workers())
    }

    /// Set the number of worker threads for the tracks (0 for the audio thread
    /// only). A change starts the audio output again with the new threads.
    ///
    /// # Errors
    ///
    /// Gives a message if the system cannot start the threads. Then the
    /// tracks run on the audio thread.
    pub fn set_threads(&mut self, threads: usize) -> Result<(), String> {
        if threads == self.threads() {
            return Ok(());
        }
        let result = if threads == 0 {
            self.pool = None;
            Ok(())
        } else {
            // Each worker keeps to its own physical core: two workers on the two
            // threads of one core would share its units. The CPU set is a hint,
            // so a refusal is not an error.
            let start: fn(usize) -> Result<(), String> = if self.realtime.wanted {
                |index| {
                    let _ = sounder_io::realtime::keep_worker_apart(index);
                    sounder_io::realtime::promote_current_thread()
                }
            } else {
                |index| {
                    let _ = sounder_io::realtime::keep_worker_apart(index);
                    Ok(())
                }
            };
            match WorkerPool::with_start(threads, start) {
                Ok(pool) => {
                    self.realtime.workers = threads - pool.start_errors().len();
                    if let Some(error) = pool.start_errors().first() {
                        tracing::warn!(error, "No real-time priority for the worker threads");
                    }
                    self.pool = Some(Arc::new(pool));
                    Ok(())
                }
                Err(error) => {
                    self.pool = None;
                    Err(format!("Cannot start the worker threads: {error}."))
                }
            }
        };
        if self.audio.is_some() {
            self.restart_audio();
        }
        result
    }

    /// Use another output device, block size or sample rate. A change starts
    /// the audio output again.
    pub fn set_output_request(&mut self, request: OutputRequest) {
        if request != self.request {
            self.request = request;
            if self.audio.is_some() {
                self.restart_audio();
            }
        }
    }

    /// Use another block size in frames. It starts the audio output again. If
    /// the device does not take the size, the driver chooses it.
    pub fn set_block_size(&mut self, frames: u32) {
        self.set_output_request(OutputRequest {
            block_size: Some(frames),
            ..self.request.clone()
        });
    }

    /// The block size of the output in frames, else the size that the user
    /// asked for, or `None` if only the driver knows it.
    pub fn block_size(&self) -> Option<u32> {
        self.audio
            .as_ref()
            .and_then(|audio| audio.output.block_size())
            .or(self.request.block_size)
    }

    /// Set the length in seconds above which new imports stream from disk.
    pub fn set_stream_threshold(&mut self, seconds: f64) {
        self.importer.set_stream_threshold(seconds);
    }

    /// The number of buffer underruns since the start.
    pub fn xruns(&self) -> u64 {
        self.xruns
    }

    /// The number of imports in progress.
    pub fn pending_imports(&self) -> usize {
        self.importer.pending()
    }

    /// The data of the running audio device, or `None` if the output does not run.
    pub fn device_info(&self) -> Option<DeviceInfo> {
        let audio = self.audio.as_ref()?;
        let device = audio.output.device();
        Some(DeviceInfo {
            name: device.name().to_owned(),
            id: device.id().to_owned(),
            sample_rate: device.sample_rate(),
            channels: device.channels(),
            format: device.sample_format().to_string(),
            block_size: audio.output.block_size(),
        })
    }

    /// Give the output peak and the lowest limiter gain since the last call, and reset them.
    pub fn take_peak(&mut self) -> (f32, f32) {
        let values = (self.peak, self.limiter_gain);
        self.peak = 0.0;
        self.limiter_gain = 1.0;
        values
    }

    /// Give the lowest limiter gain since the last call, and reset it.
    ///
    /// The window calls this at each frame. It is separate from
    /// [`Controller::take_peak`], so the console `peak` command is not affected.
    pub fn take_recent_limiter_gain(&mut self) -> f32 {
        std::mem::replace(&mut self.recent_limiter_gain, 1.0)
    }

    /// Add an information message for the window about the start, for example the project that opened.
    pub fn start_notice(&mut self, text: String) {
        self.notice(NoticeKind::Info, text);
    }

    /// Give the messages for the user since the last call.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    // --- Transport ---

    /// Play the arrangement from the song position. If the grid plays, its
    /// clips stop. See [`Controller::play_grid`] for the grid.
    pub fn play(&mut self) {
        self.note_play_owner();
        self.expect_play();
        self.send(Command::Play);
    }

    /// Stop. If the transport is already stopped, go to the start. A stop in
    /// the count-in cancels the arrangement recording that waits for it.
    pub fn stop(&mut self) {
        if self.record.count_in_beats > 0 {
            self.cancel_arrangement_recording();
        } else if !self.wants_play() {
            self.located = Some(0.0);
        }
        self.link.play_sent = None;
        self.send(Command::Stop);
    }

    /// Go to the start of a bar. Bars start at 1.
    pub fn locate_bar(&mut self, bar: u64) {
        self.locate(bar_to_ticks(bar, self.settings.time_signature));
    }

    /// Go to a position of the song in ticks. A negative position goes to
    /// the start. While the grid plays, its clips play on.
    pub fn locate(&mut self, ticks: f64) {
        let ticks = ticks.max(0.0);
        self.located = Some(ticks);
        if !self.settings.playing {
            // A recording that starts in this frame begins here.
            self.settings.position = ticks;
        }
        self.send(Command::Locate(ticks));
    }

    /// Give the position of the last jump (a locator, the ruler, "Go to bar 1",
    /// a second stop, an agent) since the last call, or `None`.
    pub fn take_located(&mut self) -> Option<f64> {
        self.located.take()
    }

    /// Play the audio at `ticks` for a short time: a scrub of the ruler.
    /// While the transport plays, the play position jumps there. Give `false`
    /// during an arrangement recording: a scrub must not record.
    pub fn scrub(&mut self, ticks: f64) -> bool {
        if self.is_arrangement_recording() || !ticks.is_finite() {
            return false;
        }
        self.send(Command::Scrub(ticks.max(0.0)));
        true
    }

    /// End a scrub: the sound of the scrub stops at once.
    pub fn end_scrub(&mut self) {
        self.send(Command::ScrubEnd);
    }

    /// Set the tempo in BPM as an edit of the user: one undo step. The
    /// changes of a drag of the tempo field merge into one step.
    pub fn set_tempo(&mut self, bpm: f64) {
        self.transport_edit("Tempo", "tempo", |c| c.apply_tempo(bpm));
    }

    /// Set the tempo in BPM without an undo step: a project load or the
    /// external clock. The engine clamps the value.
    pub(super) fn apply_tempo(&mut self, bpm: f64) {
        if bpm.is_nan() {
            return;
        }
        let bpm = bpm.clamp(sounder_core::time::MIN_TEMPO, sounder_core::time::MAX_TEMPO);
        self.settings.tempo = bpm;
        self.set_play_values(Some(bpm), None);
        self.send(Command::SetTempo(bpm));
        // A drag sends many changes: the renders wait for the last one.
        self.timeline.warp_queue.tempo_changed();
        self.refresh_warp();
        // The changes of the tempo map carry the start tempo.
        if self.project.song().has_tempo_changes() {
            self.rebuild_graph();
        }
    }

    /// Set the time signature as an edit of the user: one undo step.
    pub fn set_signature(&mut self, signature: TimeSignature) {
        self.transport_edit("Time signature", "signature", |c| {
            c.apply_signature(signature);
        });
    }

    /// Set the time signature without an undo step.
    pub(super) fn apply_signature(&mut self, signature: TimeSignature) {
        self.settings.time_signature = signature;
        self.set_play_values(None, Some(signature));
        self.send(Command::SetTimeSignature(signature));
        if self.project.song().has_tempo_changes() {
            self.rebuild_graph();
        }
    }

    /// The transport values of the engine settings, for the undo history.
    fn transport_values(&self) -> TransportValues {
        let s = &self.settings;
        TransportValues {
            tempo: s.tempo,
            signature: s.time_signature,
            loop_range: (s.loop_range.start(), s.loop_range.end()),
            loop_enabled: s.loop_enabled,
        }
    }

    /// Keep the transport values of the engine settings in the project, without an undo step.
    pub(super) fn keep_transport_values(&mut self) {
        self.project.transport = self.transport_values();
    }

    /// Change the transport with `apply` as one undo step with the merge key
    /// `merge`. Nothing is recorded if the values do not change.
    fn transport_edit(&mut self, label: &str, merge: &str, apply: impl FnOnce(&mut Self)) {
        apply(self);
        let values = self.transport_values();
        if values == self.project.transport {
            return;
        }
        // The transport changes do not change the project: it still has the
        // old values for the undo step.
        self.checkpoint(label, Some(merge));
        self.project.transport = values;
    }

    /// Send the transport values of the project to the engine after an undo
    /// or a redo, if they are not the values of the state before (`old`).
    pub(super) fn restore_transport(&mut self, old: TransportValues) {
        let values = self.project.transport;
        if values == old {
            return;
        }
        if values.tempo != old.tempo {
            self.apply_tempo(values.tempo);
        }
        if values.signature != old.signature {
            self.apply_signature(values.signature);
        }
        if values.loop_range != old.loop_range
            && let Some(range) = LoopRange::new(values.loop_range.0, values.loop_range.1)
        {
            self.settings.loop_range = range;
            self.send(Command::SetLoopRange(range));
        }
        if values.loop_enabled != old.loop_enabled {
            self.apply_loop_enabled(values.loop_enabled);
        }
    }

    /// Give the tempo map of the project with the start tempo and time
    /// signature of the transport, at `sample_rate` (Hz).
    pub fn tempo_timeline(&self, sample_rate: f64) -> sounder_core::time::TempoTimeline {
        self.project.song().timeline(
            sample_rate,
            self.settings.tempo,
            self.settings.time_signature,
        )
    }

    /// Give the tempo map of the project at 48 kHz, the rate of the views.
    ///
    /// The views ask for it several times in each frame. The map is made
    /// again only after a change of the project, the tempo or the time
    /// signature.
    pub fn tempo_timeline_48k(&self) -> Arc<sounder_core::time::TempoTimeline> {
        let key = (
            self.project.revision(),
            self.settings.tempo.to_bits(),
            self.settings.time_signature,
        );
        let mut cache = self
            .tempo_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match cache.as_ref() {
            Some((cached, timeline)) if *cached == key => Arc::clone(timeline),
            _ => {
                let timeline = Arc::new(self.tempo_timeline(48_000.0));
                *cache = Some((key, Arc::clone(&timeline)));
                timeline
            }
        }
    }

    /// Set the loop range in bars and turn the loop on.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is not valid.
    pub fn set_loop_bars(&mut self, start_bar: u64, bars: u64) -> Result<(), String> {
        let mut result = Ok(());
        self.transport_edit("Loop", "loop", |c| {
            result = c.apply_loop_bars(start_bar, bars);
        });
        result
    }

    /// Set the loop range in bars and turn the loop on, without an undo step.
    fn apply_loop_bars(&mut self, start_bar: u64, bars: u64) -> Result<(), String> {
        let end_bar = start_bar
            .checked_add(bars)
            .filter(|end| *end <= sounder_model::MAX_BARS + 1)
            .ok_or_else(|| {
                format!(
                    "The loop must end before bar {}. Give a smaller start or length.",
                    sounder_model::MAX_BARS + 1
                )
            })?;
        // The bars follow the time signature changes of the tempo map.
        let map = self.tempo_timeline(48_000.0);
        let start = map.bar_tick(start_bar);
        let end = map.bar_tick(end_bar);
        let range = LoopRange::new(start, end).ok_or("Incorrect loop range.")?;
        self.settings.loop_range = range;
        self.settings.loop_enabled = true;
        self.send(Command::SetLoopRange(range));
        self.send(Command::SetLoopEnabled(true));
        Ok(())
    }

    /// Set the loop range from `start` to `end` (ticks) and turn the loop
    /// on. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is empty or starts before 0.
    pub fn set_loop_ticks(&mut self, start: f64, end: f64) -> Result<(), String> {
        let range = LoopRange::new(start, end)
            .ok_or("The loop needs a range with a length. Select a time range or a clip.")?;
        self.transport_edit("Loop", "loop", |c| {
            c.settings.loop_range = range;
            c.send(Command::SetLoopRange(range));
            c.apply_loop_enabled(true);
        });
        Ok(())
    }

    /// Turn the loop on or off. One undo step.
    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.transport_edit("Loop", "loop", |c| c.apply_loop_enabled(enabled));
    }

    /// Turn the loop on or off without an undo step.
    pub(super) fn apply_loop_enabled(&mut self, enabled: bool) {
        self.settings.loop_enabled = enabled;
        self.send(Command::SetLoopEnabled(enabled));
    }

    /// Turn the metronome on or off.
    pub fn set_metronome(&mut self, enabled: bool) {
        self.settings.metronome = enabled;
        self.send(Command::SetMetronome(enabled));
    }

    // --- Test tone ---

    /// Set the test tone frequency in Hz.
    pub fn set_tone_frequency(&mut self, hz: f32) {
        self.settings.tone.frequency = hz;
        self.send(Command::SetFrequency(hz));
    }

    /// Set the test tone volume as a linear gain.
    pub fn set_tone_volume(&mut self, gain: f32) {
        self.settings.tone.volume = gain;
        self.send(Command::SetVolume(gain));
    }

    // --- Tracks and clips ---

    /// Start the import of an audio file into a new track. A MIDI file makes
    /// a new MIDI track at once (see [`Controller::load_midi_track`]).
    ///
    /// # Errors
    ///
    /// Gives a message if a MIDI file cannot be read.
    pub fn load(&mut self, path: PathBuf) -> Result<(), String> {
        if crate::midi_file::is_midi_file(&path) {
            return self.load_midi_track(&path).map(|_| ());
        }
        let rate = self.import_rate();
        self.importer.start(path, ImportKind::NewTrack, rate);
        Ok(())
    }

    /// Remove a track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn remove_track(&mut self, id: TrackId) -> Result<(), String> {
        self.project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        // Undo gives back the plugins of the track with their current state.
        self.store_plugin_states();
        self.checkpoint("Remove track", None);
        let removed = self
            .project
            .remove_track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        self.learn
            .map
            .retain(|(_, target)| !target.belongs_to(&removed));
        self.learn
            .keys
            .retain(|(_, target)| !target.belongs_to(&removed));
        self.rebuild_graph();
        Ok(())
    }

    // --- Mixer ---

    /// Change a value of a mixer channel.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist, or for a solo of the master track.
    pub fn set_channel(
        &mut self,
        target: ChannelTarget,
        param: ChannelParam,
    ) -> Result<(), String> {
        if target == ChannelTarget::Master && matches!(param, ChannelParam::Solo(_)) {
            return Err("The master track has no solo.".into());
        }
        if !self.project.has_channel(target) {
            return Err(format!("Channel {target} is gone. Select another track."));
        }
        let (label, kind) = match param {
            ChannelParam::Volume(_) => ("Volume", "volume"),
            ChannelParam::Pan(_) => ("Pan", "pan"),
            ChannelParam::Mute(_) => ("Mute", "mute"),
            ChannelParam::Solo(_) => ("Solo", "solo"),
        };
        self.checkpoint(label, Some(&format!("{kind} {target}")));
        let channel = self
            .project
            .channel_mut(target)
            .ok_or_else(|| format!("Channel {target} is gone. Select another track."))?;
        match param {
            ChannelParam::Volume(volume) => channel.volume = volume,
            ChannelParam::Pan(pan) => channel.pan = pan,
            ChannelParam::Mute(mute) => channel.mute = mute,
            ChannelParam::Solo(solo) => channel.solo = solo,
        }
        self.send(Command::SetChannel(target, param));
        let automation = match param {
            ChannelParam::Volume(volume) => Some((AutomationTarget::Volume, volume)),
            ChannelParam::Pan(pan) => Some((AutomationTarget::Pan, pan)),
            ChannelParam::Mute(mute) => Some((AutomationTarget::Mute, f32::from(u8::from(mute)))),
            ChannelParam::Solo(_) => None,
        };
        if let Some((automation, value)) = automation {
            self.touch_parameter(target, automation, value);
        }
        Ok(())
    }

    /// Solo one channel only: the other tracks (for a track) or the other
    /// return tracks (for a return track) lose their solo, in one undo step.
    /// If the channel is the only soloed channel, its solo goes off.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist, or for the master track.
    pub fn solo_exclusive(&mut self, target: ChannelTarget) -> Result<(), String> {
        let group: Vec<ChannelTarget> = match target {
            ChannelTarget::Track(_) => self
                .project
                .tracks()
                .iter()
                .map(|t| ChannelTarget::Track(t.id))
                .collect(),
            ChannelTarget::Return(_) => self
                .project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id))
                .collect(),
            ChannelTarget::Master => return Err("The master track has no solo.".into()),
        };
        if !group.contains(&target) {
            return Err(format!("Channel {target} is gone. Select another track."));
        }
        let soloed = |c: &Self, t: ChannelTarget| c.project.channel(t).is_some_and(|m| m.solo);
        let only = soloed(self, target)
            && group
                .iter()
                .all(|other| *other == target || !soloed(self, *other));
        let changes: Vec<(ChannelTarget, bool)> = group
            .iter()
            .map(|other| (*other, *other == target && !only))
            .filter(|(other, solo)| soloed(self, *other) != *solo)
            .collect();
        if changes.is_empty() {
            return Ok(());
        }
        self.checkpoint("Solo", None);
        for (channel, solo) in changes {
            if let Some(model) = self.project.channel_mut(channel) {
                model.solo = solo;
            }
            self.send(Command::SetChannel(channel, ChannelParam::Solo(solo)));
        }
        Ok(())
    }

    /// Turn "solo safe" of a return track on or off: a solo safe return
    /// track plays while other return tracks are soloed.
    ///
    /// # Errors
    ///
    /// Gives a message if the return track does not exist.
    pub fn set_solo_safe(&mut self, id: ReturnId, safe: bool) -> Result<(), String> {
        let target = ChannelTarget::Return(id);
        let channel = self
            .project
            .channel(target)
            .ok_or_else(|| format!("Return track {id} is gone. Select another return track."))?;
        if channel.solo_safe == safe {
            return Ok(());
        }
        self.checkpoint("Solo safe", None);
        if let Some(model) = self.project.channel_mut(target) {
            model.solo_safe = safe;
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Add a return track. An empty name gives a default name.
    pub fn add_return(&mut self, name: &str) -> ReturnId {
        let name = if name.is_empty() {
            format!("Return {}", self.project.returns().len() + 1)
        } else {
            name.to_owned()
        };
        self.checkpoint("Add return track", None);
        let id = self.project.add_return(name);
        self.rebuild_graph();
        id
    }

    /// Remove a return track and all sends to it.
    ///
    /// # Errors
    ///
    /// Gives a message if the return track does not exist.
    pub fn remove_return(&mut self, id: ReturnId) -> Result<(), String> {
        self.project
            .return_track(id)
            .ok_or_else(|| format!("Return track {id} is gone. Select another return track."))?;
        self.checkpoint("Remove return track", None);
        self.project
            .remove_return(id)
            .ok_or_else(|| format!("Return track {id} is gone. Select another return track."))?;
        self.rebuild_graph();
        Ok(())
    }

    /// Set a send from a track to a return track. `level` is a linear gain.
    ///
    /// # Errors
    ///
    /// Gives a message if the track or the return track does not exist.
    pub fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> Result<(), String> {
        if self.project.track(track).is_none() || self.project.return_track(target).is_none() {
            return Err(format!(
                "Track {track} or return track {target} is gone. Select others."
            ));
        }
        self.checkpoint("Send", Some(&format!("send {track} {target}")));
        self.project
            .set_send(track, target, level, pre_fader)
            .ok_or_else(|| {
                format!("Track {track} or return track {target} is gone. Select others.")
            })?;
        self.send(Command::SetSend {
            track,
            target,
            level,
            pre_fader,
        });
        self.touch_parameter(
            ChannelTarget::Track(track),
            AutomationTarget::Send(target),
            level,
        );
        Ok(())
    }

    // --- Session view ---

    /// The session state of a track from the engine, or `None` before the first report.
    pub fn lane_status(&self, track: TrackId) -> Option<LaneStatus> {
        self.session.get(&track).copied()
    }

    /// Tell if a launch or a stop waits for the launch grid on any track.
    pub fn has_queued_actions(&self) -> bool {
        self.session.values().any(|lane| lane.queued.is_some())
    }

    /// Tell if any track does not play its arrangement clip.
    pub fn is_off_arrangement(&self) -> bool {
        self.session.values().any(|lane| !lane.arrangement)
    }

    /// The state of a clip slot for the user.
    pub fn slot_state(&self, track: TrackId, scene: usize) -> SlotState {
        let lane = self.session.get(&track);
        if let Some(lane) = lane {
            if lane.recording == Some(scene) {
                return SlotState::Recording;
            }
            if lane.queued == Some(Queued::Record(scene)) {
                return SlotState::Queued;
            }
        }
        if self.project.slot(track, scene).is_none() {
            // The recording ended and its clip plays, but the project does not have it yet.
            let ends = (self.record.prepared.get(&track)).is_some_and(|(slot, _)| *slot == scene)
                && lane.is_some_and(|lane| lane.playing == Some(scene));
            return if ends {
                SlotState::Recording
            } else {
                SlotState::Empty
            };
        }
        let Some(lane) = lane else {
            return SlotState::Stopped;
        };
        match (lane.playing == Some(scene), lane.queued) {
            (false, Some(Queued::Launch(slot))) if slot == scene => SlotState::Queued,
            (true, Some(Queued::Launch(slot))) if slot == scene => SlotState::Queued,
            (true, Some(_)) => SlotState::Stopping,
            (true, None) => SlotState::Playing,
            (false, _) => SlotState::Stopped,
        }
    }

    /// Add a scene at the bottom. An empty name gives a default name. Give the scene index.
    pub fn add_scene(&mut self, name: &str) -> usize {
        let name = if name.is_empty() {
            format!("Scene {}", self.project.scenes().len() + 1)
        } else {
            name.to_owned()
        };
        self.checkpoint("Add scene", None);
        let scene = self.project.add_scene(name);
        self.rebuild_graph();
        scene
    }

    /// Remove a scene and its clips.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn remove_scene(&mut self, scene: usize) -> Result<(), String> {
        if scene >= self.project.scenes().len() {
            return Err(format!(
                "Scene {} is gone. Select another scene.",
                scene + 1
            ));
        }
        let map = scenes::scene_map(self.project.scenes().len(), |order| {
            order.remove(scene);
        });
        self.checkpoint("Remove scene", None);
        self.project
            .remove_scene(scene)
            .ok_or_else(|| format!("Scene {} is gone. Select another scene.", scene + 1))?;
        self.limit_scene_selection();
        self.rebuild_after_scene_change(map);
        Ok(())
    }

    /// Start the import of an audio file into a clip slot.
    ///
    /// The clip goes into the slot when the import is complete. A looped clip
    /// repeats until a stop. A clip that is not looped plays one time.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot does not exist or the audio output does not run.
    pub fn load_into_slot(
        &mut self,
        path: PathBuf,
        track: TrackId,
        scene: usize,
        looped: bool,
    ) -> Result<(), String> {
        if crate::midi_file::is_midi_file(&path) {
            return self.load_midi_into_slot(&path, track, scene);
        }
        self.check_slot(track, scene)?;
        if self.project.track(track).is_some_and(|t| t.routing.group) {
            return Err(scenes::GROUP_HAS_NO_CLIPS.into());
        }
        let rate = self.import_rate();
        let kind = ImportKind::Slot {
            track,
            scene,
            looped,
        };
        self.importer.start(path, kind, rate);
        Ok(())
    }

    /// Remove the clip from a clip slot.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot does not exist.
    pub fn clear_slot(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.check_slot(track, scene)?;
        self.checkpoint("Clear slot", None);
        let _ = self.project.set_slot(track, scene, None);
        self.rebuild_graph();
        Ok(())
    }

    /// Set the launch mode of a clip slot.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or does not exist.
    pub fn set_slot_mode(
        &mut self,
        track: TrackId,
        scene: usize,
        mode: LaunchMode,
    ) -> Result<(), String> {
        self.slot_mut(track, scene)?;
        self.checkpoint("Launch mode", None);
        self.slot_mut(track, scene)?.mode = mode;
        self.send(Command::SetSlotMode(track, scene, mode));
        Ok(())
    }

    /// Set if the clip of a slot repeats until a stop.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or does not exist.
    pub fn set_slot_looped(
        &mut self,
        track: TrackId,
        scene: usize,
        looped: bool,
    ) -> Result<(), String> {
        self.slot_mut(track, scene)?;
        self.checkpoint("Slot loop", None);
        self.slot_mut(track, scene)?.clip.set_looped(looped);
        self.rebuild_graph();
        Ok(())
    }

    /// Launch the clip of a slot, not as a button: a clip in the toggle mode that
    /// plays or waits already goes on. Give `false` then. On a slot that
    /// records, end the recording. On an empty slot, stop the track.
    pub fn launch_slot(&mut self, track: TrackId, scene: usize) -> bool {
        let toggles =
            (self.project.slot(track, scene)).is_some_and(|s| s.mode == LaunchMode::Toggle);
        let on = matches!(
            self.slot_state(track, scene),
            SlotState::Playing | SlotState::Queued
        );
        if toggles && on {
            return false;
        }
        self.press_slot(track, scene);
        true
    }

    /// Press a clip slot. The launch mode of the slot gives the effect.
    pub fn press_slot(&mut self, track: TrackId, scene: usize) {
        self.send(Command::PressSlot(track, scene));
    }

    /// Release a clip slot. Gate and repeat slots stop.
    pub fn release_slot(&mut self, track: TrackId, scene: usize) {
        self.send(Command::ReleaseSlot(track, scene));
    }

    /// Launch all clips of a scene. Tracks with an empty slot stop, and no
    /// track plays the arrangement. With the transport stopped, an empty scene
    /// gives a message and starts nothing.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn launch_scene(&mut self, scene: usize) -> Result<(), String> {
        self.launch_scene_with_velocity(scene, FULL_VELOCITY)
    }

    /// Stop the session clip of a track, or of all tracks for `None`, at the
    /// next grid step. The tracks are silent then: they do not go back to the arrangement.
    pub fn stop_clips(&mut self, track: Option<TrackId>) {
        self.send(Command::StopClips(track));
    }

    /// Stop all session clips now and give all tracks back to the arrangement.
    /// If the transport plays, the arrangement plays from the song position.
    pub fn back_to_arrangement(&mut self) {
        self.send(Command::BackToArrangement);
    }

    /// Set the grid for clip launches and clip stops.
    pub fn set_launch_quantization(&mut self, quantization: Quantization) {
        self.settings.launch_quantization = quantization;
        self.send(Command::SetLaunchQuantization(quantization));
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

    // --- Internal ---

    /// Check that the track and the scene exist.
    fn check_slot(&self, track: TrackId, scene: usize) -> Result<(), String> {
        let track_model = self
            .project
            .track(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        if scene >= track_model.slots.len() {
            return Err(format!(
                "Scene {} is gone. Select another scene.",
                scene + 1
            ));
        }
        Ok(())
    }

    fn slot_mut(&mut self, track: TrackId, scene: usize) -> Result<&mut SlotModel, String> {
        self.check_slot(track, scene)?;
        self.project
            .slot_mut(track, scene)
            .ok_or_else(|| format!("The slot of track {track} in scene {} is empty.", scene + 1))
    }

    fn notice(&mut self, kind: NoticeKind, text: String) {
        if self.notices.len() >= MAX_NOTICES {
            self.notices.remove(0);
        }
        self.notices.push(Notice { kind, text });
    }

    /// Turn the real-time priority of the audio thread and the worker threads
    /// on or off. A change starts the workers again. The audio thread gets
    /// the new choice with the next output start.
    pub fn set_realtime(&mut self, on: bool) {
        if on == self.realtime.wanted {
            return;
        }
        self.realtime.wanted = on;
        let threads = self.threads();
        if threads > 0 {
            self.pool = None;
            if let Err(error) = self.set_threads(threads) {
                tracing::warn!(error, "Cannot start the worker threads again");
            }
        }
    }

    /// The real-time state: wanted, the audio thread result (`None` before
    /// the first callback) and the number of workers with real-time priority.
    pub fn realtime(&self) -> (bool, Option<bool>, usize) {
        let workers = if self.realtime.wanted && self.pool.is_some() {
            self.realtime.workers
        } else {
            0
        };
        (self.realtime.wanted, self.realtime.audio, workers)
    }

    /// Give a new audio thread real-time priority once, after its first callback.
    /// Report once when the system took the priority back.
    fn promote_audio_thread(&mut self) {
        if !self.realtime.demoted && sounder_io::realtime::demoted() {
            self.realtime.demoted = true;
            self.realtime.audio = Some(false);
            self.realtime.workers = 0;
            tracing::warn!(
                "A real-time thread ran too long without a pause: \
                 the audio thread and the workers have normal priority now"
            );
        }
        if self.realtime.demoted {
            return;
        }
        if self
            .audio
            .as_ref()
            .is_some_and(|a| a.output.device().has_no_clock())
        {
            // D87: a device without a clock (alsa:null) gets its pauses from
            // the stream itself. Real-time priority gives it nothing, and a
            // real-time thread without pauses meets the CPU limit of RTKit.
            return;
        }
        if cfg!(any(windows, target_os = "macos")) {
            self.ask_audio_thread();
            return;
        }
        let Some(thread) = self.audio.as_ref().and_then(|a| a.output.audio_thread_id()) else {
            return;
        };
        if !self.realtime.wanted || thread == self.realtime.audio_thread {
            return;
        }
        self.realtime.audio_thread = thread;
        self.note_audio_priority(sounder_io::realtime::promote_thread(thread));
    }

    /// Ask the audio thread to raise its own priority, and take its answer: Windows and
    /// macOS let only the thread itself do it.
    fn ask_audio_thread(&mut self) {
        if !self.realtime.wanted {
            return;
        }
        let answer = (self.audio.as_ref()).and_then(|a| a.output.ask_own_priority());
        if let Some(result) = answer {
            self.note_audio_priority(result);
        }
    }

    /// Keep the answer of the system about the priority of the audio thread.
    fn note_audio_priority(&mut self, result: Result<(), String>) {
        if let Err(error) = &result {
            tracing::warn!(error, "No real-time priority for the audio thread");
        }
        self.realtime.audio = Some(result.is_ok());
    }

    /// Stop the output now and start it again on the next tick.
    fn restart_audio(&mut self) {
        // The plugins of the next engine start from the current state.
        self.store_plugin_states();
        self.audio = None;
        self.restart_at = Some(Instant::now());
    }

    /// Compile the project and send the new render graph to the engine.
    ///
    /// Use this for structural changes: tracks, return tracks and latency.
    fn rebuild_graph(&mut self) {
        self.rebuild_graph_with_edits(&[]);
    }

    /// Compile the project and send the new render graph to the engine. The
    /// MIDI clips of the slots in `edited` changed: they continue to play.
    ///
    /// An edit that changes the graph can put a warped clip at another tempo
    /// (a move, a paste, a duplicate): the renders that it needs start here.
    fn rebuild_graph_with_edits(&mut self, edited: &[(TrackId, usize)]) {
        if let Some(rate) = self.sample_rate() {
            let mut graph = self.compile_graph(rate);
            for &(track, slot) in edited {
                graph.set_edited_slot(track, slot);
            }
            self.send(Command::SwapGraph(graph));
        }
        self.close_unused_plugin_windows();
        // An undo or a removed track can change the keys track.
        self.sync_keys();
        self.refresh_warp();
        self.load_impulses();
    }

    fn read_engine_status(&mut self) {
        let values = (self.play_tempo(), self.play_signature());
        let Some(audio) = &mut self.audio else {
            return;
        };
        let mut recorded = Vec::new();
        let mut finished = Vec::new();
        let mut sessions = Vec::new();
        let mut displays = Vec::new();
        let mut timings = Vec::new();
        let mut stops = false;
        // The reports of what plays, in their order.
        let mut reports = Vec::new();
        while let Some(status) = audio.engine.pop_status() {
            match status {
                Status::ResampleStarted(position) => self.timeline.resample_start = Some(position),
                Status::MasterLoudness(loudness) => {
                    self.monitor.note_mix(&loudness);
                    self.meters.master_loudness = Some(loudness);
                }
                Status::Monitor(status) => self.monitor.note_output(status, SystemTime::now()),
                Status::Block(block) => {
                    self.load.add_block(
                        block.load,
                        block.worker_load,
                        block.playing,
                        Instant::now(),
                    );
                    self.peak = self.peak.max(block.peak);
                    self.limiter_gain = self.limiter_gain.min(block.limiter_gain);
                    self.recent_limiter_gain = self.recent_limiter_gain.min(block.limiter_gain);
                    let stopped = self.settings.playing && !block.playing;
                    self.record.count_in_beats = block.count_in;
                    self.settings.position = block.song_position;
                    self.settings.playing = block.playing;
                    reports.push(Report::Block(block));
                    if block.playing {
                        self.link.play_sent = None;
                    }
                    timings.push(block);
                    if stopped {
                        stops = true;
                        self.record.started_transport.clear();
                    }
                }
                Status::Session(track, lane) => {
                    sessions.push((track, lane));
                    reports.push(Report::Lane(track, lane));
                }
                Status::Meter(target, levels) => {
                    self.meters.levels.insert(target, levels);
                    let hold = self.meters.hold.entry(target).or_default();
                    hold[0] = hold[0].max(levels.peak[0]);
                    hold[1] = hold[1].max(levels.peak[1]);
                }
                Status::TrackLoad(track, load) => {
                    self.load.add_track(track, load, Instant::now());
                }
                Status::Device(id, status) => {
                    if let Some(values) = &status.loudness {
                        let is_playing = self.settings.playing;
                        (self.analyzers.loudness).report(&self.project, id, values, is_playing);
                    }
                    self.feedback.device(id, status);
                }
                Status::Trace(id, point) => self.histories.push(id, point),
                Status::MidiTrace(id, point) => self.histories.push_notes(id, point),
                Status::Instrument(track, status) => {
                    self.feedback.instrument(track, status);
                    displays.push((track, status.display));
                }
                Status::PadHits(track, hits) => {
                    let latency = audio.output.latency_nanos();
                    let now = self.midi.clock().now();
                    self.feedback.pad_hits(track, hits, latency, now);
                }
                Status::Scene(scene) => reports.push(Report::Scene(scene)),
                Status::Transport(tempo, signature) => {
                    reports.push(Report::Values(tempo, signature));
                }
                Status::Recorded(track, event) => recorded.push((track, event)),
                Status::RecordingFinished(track, recording) => finished.push((track, recording)),
            }
        }
        // Free the old graphs here: the audio thread never frees memory.
        let mut freed = false;
        while let Some(graph) = audio.engine.pop_returned() {
            drop(graph);
            freed = true;
        }
        if freed {
            // The old graphs held plugin processors: their instances can go now.
            self.collect_plugins();
        }
        for report in reports {
            match report {
                Report::Block(block) => self.follow_source(&block),
                Report::Lane(track, lane) => {
                    self.follow_cells(track, &lane);
                    self.session.insert(track, lane);
                }
                Report::Scene(scene) => {
                    self.scenes.status = scene;
                    self.follow_line(scene.playing);
                }
                Report::Values(tempo, signature) => self.follow_play_values(tempo, signature),
            }
        }
        for (track, event) in recorded {
            self.add_recorded(track, event);
        }
        for (track, recording) in finished {
            self.finish_recording(track, recording);
        }
        for block in timings {
            self.keep_timing(block);
            // Blocks from before the start can have the position before a jump.
            if block.playing {
                self.follow_take_position(block.position);
            }
        }
        for (track, display) in displays {
            self.measured(track, display);
        }
        for (track, lane) in sessions {
            self.capture_session(track, &lane);
            self.follow_clip_overdub(track, &lane);
        }
        self.prepare_recordings();
        if stops {
            // A transport stop ends the arrangement recording.
            self.end_arrangement_recording();
        }
        if values != (self.play_tempo(), self.play_signature()) {
            // A line changed the tempo, or the arrangement plays again: the
            // warped slot clips follow it.
            self.refresh_warp();
        }
    }

    /// The sample rate of the running output, or `None`.
    pub fn sample_rate(&self) -> Option<u32> {
        self.audio
            .as_ref()
            .map(|audio| audio.output.device().sample_rate())
    }

    /// The sample rate for a new import: the rate of the audio output, or
    /// 48 kHz while no output runs. The start of the output loads each file
    /// again that has another rate.
    pub(super) fn import_rate(&self) -> u32 {
        self.sample_rate().unwrap_or(48_000)
    }

    /// Make the clip model for imported audio, or give a notice and `None`.
    fn import_clip(&mut self, audio: &ImportedAudio, path: &std::path::Path) -> Option<ClipModel> {
        match self.importer.clip(audio, None) {
            Ok(clip) => Some(clip),
            Err(error) => {
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot open the stream of {}: {error}", path.display()),
                );
                None
            }
        }
    }

    /// Use the result of an import: make a new track, put clips on a track or
    /// into a slot, or replace audio after a sample rate change.
    fn handle_import(&mut self, done: ImportDone) {
        let ImportDone {
            kind,
            path,
            result,
            loop_tempo,
            level,
            before_level,
            reference,
        } = done;
        if kind == ImportKind::Reference {
            self.finish_reference(path, result, reference);
            return;
        }
        if let ImportKind::Try { ticket, .. } = kind {
            self.finish_try_load(ticket, result, (level, before_level));
            return;
        }
        let audio = match result {
            Ok(audio) => audio,
            Err(error) => {
                if matches!(kind, ImportKind::Render { .. }) {
                    self.render_import_done();
                }
                if matches!(
                    kind,
                    ImportKind::Open
                        | ImportKind::Sample(..)
                        | ImportKind::ReloadSample(..)
                        | ImportKind::Impulse
                ) {
                    self.notice(
                        NoticeKind::Error,
                        format!(
                            "Missing file {}: {error}. Its clips are silent. Relink it or skip it.",
                            path.display()
                        ),
                    );
                    self.add_missing(path);
                } else {
                    self.notice(
                        NoticeKind::Error,
                        format!("Cannot load {}: {error}", path.display()),
                    );
                }
                return;
            }
        };
        // Audio that a person loaded before the try makes its own undo step. It
        // must not keep the try.
        let on_try = self.trying().map(Try::track);
        if matches!(
            kind,
            ImportKind::NewTrack
                | ImportKind::Place { .. }
                | ImportKind::Slot { .. }
                | ImportKind::Render { .. }
        ) || matches!(kind, ImportKind::Sample(track, _) if Some(track) != on_try)
        {
            self.stop_try();
        }
        if let ImportKind::Sample(track, index) | ImportKind::ReloadSample(track, index) = kind {
            let user = matches!(kind, ImportKind::Sample(..));
            if user {
                self.end_try_of_sample(track, index);
            }
            self.set_sample(track, index, path, audio, user);
            return;
        }
        if let ImportKind::Impulse = kind {
            self.set_impulse_audio(&path, audio);
            return;
        }
        if let ImportKind::Preview = kind {
            let sound = match audio.source {
                sounder_io::import::ImportedSource::Memory(buffer) => level.map(|l| (buffer, l)),
                sounder_io::import::ImportedSource::Stream(_) => None,
            };
            self.play_preview(&path, sound);
            return;
        }
        let Some(clip) = self.import_clip(&audio, &path) else {
            return;
        };
        let clip_rate = clip.sample_rate;
        let name = file_name(&path);

        // The import to start again if the sample rate changed during this import.
        let reload = match kind {
            ImportKind::NewTrack => {
                let storage = if matches!(clip.source, ClipSource::Stream(_)) {
                    "streams from disk"
                } else {
                    "in memory"
                };
                let seconds = audio.frames as f64 / f64::from(audio.sample_rate);
                self.checkpoint(&format!("Load {name}"), None);
                let warp = self.new_loop_warp(&name, loop_tempo);
                let id = self
                    .project
                    .add_audio_track(name.clone(), Some(path.clone()), clip);
                if let Some(warp) = warp
                    && let Some(clip) = self.project.track(id).and_then(|t| t.clips.first())
                {
                    let clip = clip.id;
                    self.project.change_clip(clip, |clip| {
                        if let TimelineContent::Audio(audio) = &mut clip.content {
                            (audio.warp, audio.warp_mode) = (Some(warp.0), warp.1);
                        }
                    });
                    self.refresh_warp();
                }
                self.notice(
                    NoticeKind::Info,
                    format!("Track {id}: {name} ({seconds:.1} s, {storage})."),
                );
                ImportKind::ReloadClips
            }
            ImportKind::Place {
                track,
                placements,
                replace,
                takes,
            } => {
                if self.project.track(track).is_none() {
                    // The user removed the track during the import.
                    return;
                }
                self.checkpoint(&format!("Add {name}"), None);
                let tempo = self.settings.tempo;
                let count = placements.len();
                let warp = self.new_loop_warp(&name, loop_tempo);
                for (index, placement) in placements.iter().enumerate() {
                    let mut audio_clip = AudioTimelineClip::new(ClipModel {
                        params: placement.params(audio.frames, audio.sample_rate),
                        ..clip.clone()
                    });
                    if let Some((bpm, mode)) = warp {
                        (audio_clip.warp, audio_clip.warp_mode) = (Some(bpm), mode);
                    }
                    let content = TimelineContent::Audio(audio_clip);
                    let timeline_clip = TimelineClip {
                        color: None,
                        id: self.project.new_clip_id(),
                        name: name.clone(),
                        file: Some(path.clone()),
                        content,
                        envelopes: Vec::new(),
                    };
                    if takes {
                        self.project
                            .add_take(track, std::slice::from_ref(&timeline_clip));
                        // Only the last pass of a loop recording plays.
                        if index + 1 < count {
                            continue;
                        }
                    }
                    if replace {
                        let (start, end) = (timeline_clip.start(), timeline_clip.end(tempo));
                        let map = self.tempo_timeline_48k();
                        self.project.clear_range(track, start, end, &map);
                    }
                    self.project.insert_clip(track, timeline_clip);
                }
                if warp.is_some() {
                    self.refresh_warp();
                }
                ImportKind::ReloadClips
            }
            ImportKind::ReloadClips => {
                let frames = audio.frames;
                self.apply_everywhere(|project| {
                    for timeline_clip in project.clips_mut() {
                        if timeline_clip.file.as_ref() != Some(&path) {
                            continue;
                        }
                        let TimelineContent::Audio(old) = &mut timeline_clip.content else {
                            continue;
                        };
                        if old.clip.sample_rate == clip_rate {
                            continue;
                        }
                        let ratio = f64::from(clip_rate) / f64::from(old.clip.sample_rate);
                        old.reload_at_rate(clip.clone(), ratio, frames);
                    }
                });
                ImportKind::ReloadClips
            }
            ImportKind::Slot {
                track,
                scene,
                looped,
            } => {
                if self.check_slot(track, scene).is_err() {
                    return;
                }
                let warp = self.new_loop_warp(&name, loop_tempo);
                // A slot is narrow: its name has no file extension.
                let slot_name = path
                    .file_stem()
                    .map_or(name, |stem| stem.to_string_lossy().into_owned());
                let mut slot_clip = AudioTimelineClip::new(ClipModel {
                    params: ClipParams {
                        looped,
                        ..ClipParams::full(audio.frames, 0.0, audio.sample_rate as f32)
                    },
                    ..clip
                });
                if let Some((bpm, mode)) = warp {
                    let bpm = lines::whole_bar_tempo(&slot_clip, bpm, self.line_bar_ticks(scene));
                    (slot_clip.warp, slot_clip.warp_mode) = (Some(bpm), mode);
                }
                let slot =
                    SlotModel::new(slot_name, Some(path.clone()), SlotClip::Audio(slot_clip));
                self.checkpoint("Load into slot", None);
                let _ = self.project.set_slot(track, scene, Some(slot));
                if warp.is_some() {
                    self.refresh_warp();
                }
                ImportKind::ReloadSlot(track, scene)
            }
            ImportKind::ReloadSlot(track, scene) => {
                let frames = audio.frames;
                self.apply_everywhere(|project| {
                    if let Some(slot) = project.slot_mut(track, scene)
                        && slot.file.as_ref() == Some(&path)
                        && let SlotClip::Audio(old) = &mut slot.clip
                        && old.clip.sample_rate != clip_rate
                    {
                        let ratio = f64::from(clip_rate) / f64::from(old.clip.sample_rate);
                        old.reload_at_rate(clip.clone(), ratio, frames);
                    }
                });
                ImportKind::ReloadSlot(track, scene)
            }
            ImportKind::Open => {
                self.fill_opened_audio(&path, &clip, audio.frames);
                ImportKind::Open
            }
            ImportKind::Render {
                track,
                slot,
                regions,
            } => {
                let frames = audio.frames;
                let reload = match &slot {
                    None => ImportKind::ReloadClips,
                    Some((scene, ..)) => ImportKind::ReloadSlot(track, *scene),
                };
                self.place_rendered_audio(
                    track,
                    slot.map(|(scene, looped, template)| (scene, looped, *template.0)),
                    &regions,
                    path.clone(),
                    clip,
                    frames,
                );
                reload
            }
            ImportKind::Sample(..)
            | ImportKind::ReloadSample(..)
            | ImportKind::Preview
            | ImportKind::Reference
            | ImportKind::Try { .. }
            | ImportKind::Impulse => return,
        };

        match self.sample_rate() {
            Some(rate) if rate != clip_rate => self.importer.start(path, reload, rate),
            Some(_) => {
                self.rebuild_graph();
                self.refresh_warp();
            }
            // The next engine gets the clip in `start_audio`.
            None => {}
        }
    }

    fn handle_stream_events(&mut self) {
        let mut lost = false;
        if let Some(audio) = &mut self.audio {
            while let Some(event) = audio.output.poll_event() {
                match event {
                    StreamEvent::Xrun => {
                        self.xruns += 1;
                        self.load.add_underrun(Instant::now());
                        tracing::debug!(total = self.xruns, "Buffer underrun");
                    }
                    StreamEvent::Rerouted => tracing::info!("The driver moved the audio stream"),
                    StreamEvent::Warning(error) => tracing::warn!(%error, "Audio stream warning"),
                    StreamEvent::Lost(error) => {
                        tracing::warn!(%error, "Audio output lost");
                        lost = true;
                    }
                }
            }
        }
        if lost {
            self.notice(
                NoticeKind::Error,
                "Audio output lost. Sounder tries to open it again.".into(),
            );
            self.restart_audio();
        }
    }

    /// Try to open the output again. If the requested device is not
    /// available, use the default device.
    fn try_restart(&mut self) {
        let result = self.start_audio().or_else(|error| {
            if self.request.device_id.is_none() || self.refused_block_size(&error).is_some() {
                return Err(error);
            }
            tracing::warn!(%error, "Requested output device not available. Using the default device");
            self.request.device_id = None;
            self.start_audio()
        });
        let result = result.or_else(|error| {
            let Some(size) = self.refused_block_size(&error) else {
                return Err(error);
            };
            self.request.block_size = None;
            self.start_audio()?;
            self.notice(
                NoticeKind::Error,
                format!(
                    "The audio device does not take a block size of {size} frames. \
                     Sounder uses the block size of the driver."
                ),
            );
            Ok(())
        });
        match result {
            Ok(()) => {
                let name = self.device_info().map(|d| d.name).unwrap_or_default();
                self.notice(NoticeKind::Info, format!("Audio output started: {name}."));
            }
            Err(error) => {
                tracing::warn!(%error, "Cannot open the audio output. Trying again");
                self.restart_at = Some(Instant::now() + RESTART_INTERVAL);
            }
        }
    }

    /// Give the block size of the request if `error` says that the device does
    /// not take it.
    fn refused_block_size(&self, error: &anyhow::Error) -> Option<u32> {
        let refused = matches!(
            error.downcast_ref(),
            Some(audio::AudioError::BlockSizeOutOfRange { .. })
        );
        self.request.block_size.filter(|_| refused)
    }

    /// Restart the output when the system changes its default device.
    ///
    /// This applies only when the user did not select a device.
    fn follow_default_device(&mut self) {
        if self.request.device_id.is_some() {
            return;
        }
        let Some(audio) = &self.audio else {
            return;
        };
        let Some(default_id) = audio::default_output_device_id() else {
            return;
        };
        if default_id != audio.output.device().id() {
            tracing::info!(device = default_id, "Default output device changed");
            self.restart_audio();
        }
    }

    /// The link of the audio input to the engine, or `None` if the output does not run.
    fn input_link(&self) -> Option<Arc<sounder_core::input::InputLink>> {
        self.audio.as_ref().map(|audio| audio.engine.input_link())
    }

    /// Turn the cue output on with a volume in dB, or off (`None`). With the
    /// cue output on and an output device of 4 or more channels, the browser
    /// preview plays on channels 3 and 4 (headphones), not in the master.
    pub fn set_cue(&mut self, volume_db: Option<f32>) {
        self.cue = volume_db.map(|db| sounder_core::level::db_to_gain(db.clamp(-60.0, 12.0)));
        self.send(Command::SetCue(self.cue));
    }

    /// The cue output volume in dB, or `None` if the cue output is off.
    pub fn cue_db(&self) -> Option<f32> {
        self.cue.map(sounder_core::level::gain_to_db)
    }

    /// Tell if the browser preview plays on the cue output now: the cue
    /// output is on and the output device has 4 or more channels.
    pub fn cue_active(&self) -> bool {
        self.cue.is_some() && self.device_info().is_some_and(|d| d.channels >= 4)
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

/// Give the output devices for the user.
///
/// # Errors
///
/// Gives an error if the driver cannot list the devices.
pub fn output_devices() -> anyhow::Result<Vec<audio::DeviceInfo>> {
    Ok(audio::output_devices()?)
}

/// Make a controller without an audio output for the tests. The project changes
/// work, and no render graph goes anywhere.
#[cfg(test)]
pub(crate) fn offline_controller() -> Controller {
    let cache = sounder_test_dir::process_dir().join("cache");
    let importer = Importer::new(cache, 60.0).expect("the disk thread starts");
    Controller::new(OutputRequest::default(), importer, None)
}
