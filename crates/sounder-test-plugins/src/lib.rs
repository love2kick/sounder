//! CLAP test plugins of Sounder.
//!
//! The tests and the live checks of the plugin host use these plugins, because
//! the build machine has no CLAP plugins. One entry has these plugins:
//!
//! - [`GAIN_ID`]: a stereo gain effect with a mute switch. It delays the
//!   signal by [`GAIN_LATENCY`] frames and reports this latency.
//! - [`SINE_ID`]: a polyphonic sine instrument with a volume and a release time.
//!   For the transport tests, the parameter [`SINE_PARAM_TEMPO_PITCH`] plays
//!   all notes at a pitch in Hz that is the tempo of the host transport.
//! - [`FAULT_ID`]: an effect that passes the signal through, and stops its
//!   process or hangs on request ([`FAULT_PARAM_FAULT`]). Use it only in a
//!   separate plugin process. On Windows it tells that it has an embedded window.
//! - [`WINDOW_ID`](window_plugin::WINDOW_ID), on Linux, Windows and macOS: an effect
//!   with a small window (see [`window_plugin`]).
//!
//! All plugins save their parameter values with the state extension. Build
//! the crate (`cargo build -p sounder-test-plugins`) and copy
//! `libsounder_test_plugins.so` to a folder in `CLAP_PATH` as
//! `sounder-test.clap`.
//!
//! The same library has the VST3 test plugins (see [`vst3_plugins`]).

use std::ffi::CStr;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use clack_extensions::audio_ports::{
    AudioPortFlags, AudioPortInfo, AudioPortInfoWriter, AudioPortType, PluginAudioPorts,
    PluginAudioPortsImpl,
};
use clack_extensions::latency::{PluginLatency, PluginLatencyImpl};
use clack_extensions::note_ports::{
    NoteDialect, NoteDialects, NotePortInfo, NotePortInfoWriter, PluginNotePorts,
    PluginNotePortsImpl,
};
use clack_extensions::params::{
    ParamDisplayWriter, ParamInfo, ParamInfoFlags, ParamInfoWriter, PluginAudioProcessorParams,
    PluginMainThreadParams, PluginParams,
};
use clack_extensions::state::{PluginState, PluginStateImpl};
use clack_plugin::entry::prelude::*;
use clack_plugin::events::Pckn;
use clack_plugin::events::event_types::ParamValueEvent;
use clack_plugin::events::spaces::CoreEventSpace;
use clack_plugin::prelude::*;
use clack_plugin::stream::{InputStream, OutputStream};
use clack_plugin::utils::Cookie;

mod calls;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod slider_window;
pub mod vst3_plugins;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod vst3_view;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod window_plugin;

pub use calls::CALLS_FILE;
pub use vst3_plugins::{
    VST3_GAIN_CID, VST3_GAIN_LATENCY, VST3_GAIN_PARAM_GAIN, VST3_GAIN_PARAM_MODE, VST3_SINE_CID,
    VST3_SINE_PARAM_VOLUME, VST3_WINDOW_CID,
};

/// Find the library file of this crate that Cargo made for the running test program.
///
/// Up to Rust 1.99, Cargo puts all files into one folder (`target/debug/deps`).
/// From 1.100, each crate has its own folders
/// (`target/debug/build/<crate>/<hash>/out`): the newest library is the right one.
///
/// # Panics
///
/// Panics if there is no library file.
pub fn library_file() -> PathBuf {
    let exe = std::env::current_exe().expect("the test program has a path");
    let name = format!(
        "{}sounder_test_plugins{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let mut folders = exe.ancestors().skip(1);
    let near = folders.by_ref().take(2).map(|folder| folder.join(&name));
    if let Some(file) = near.into_iter().find(|file| file.is_file()) {
        return file;
    }
    folders
        .filter_map(|folder| std::fs::read_dir(folder.join("sounder-test-plugins")).ok())
        .flat_map(|builds| builds.flatten())
        .map(|build| build.path().join("out").join(&name))
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file)))
        .max()
        .map(|(_, file)| file)
        .expect("Cargo builds the test plugin file")
}

/// Give the plugin library `library` the second name `to`: a link, or a copy on
/// a system where links need special rights.
///
/// # Errors
///
/// Gives an error if the link or the copy cannot be made.
pub fn link_library(library: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(library, to);
    #[cfg(not(unix))]
    std::fs::copy(library, to).map(|_| ())
}

/// Put the plugin library `library` into `folder` as the bundle
/// `SounderTest.vst3` of this system.
///
/// # Errors
///
/// Gives an error if the bundle cannot be written.
pub fn add_vst3_bundle(library: &Path, folder: &Path) -> std::io::Result<()> {
    let arch = std::env::consts::ARCH;
    if cfg!(target_os = "macos") {
        return add_macos_bundle(library, &folder.join("SounderTest.vst3"));
    }
    let (binary, name) = if cfg!(windows) {
        (format!("{arch}-win"), "SounderTest.vst3")
    } else {
        (format!("{arch}-linux"), "SounderTest.so")
    };
    let binary = folder.join("SounderTest.vst3/Contents").join(binary);
    std::fs::create_dir_all(&binary)?;
    link_library(library, &binary.join(name))
}

/// Make the macOS bundle `bundle` with a copy of the plugin library `library`. The bundle is
/// for CLAP or VST3: the extension of its name tells it. As in many real plugins, the binary
/// has another name than the bundle: only `Info.plist` tells it.
///
/// # Errors
///
/// Gives an error if the bundle cannot be written.
pub fn add_macos_bundle(library: &Path, bundle: &Path) -> std::io::Result<()> {
    let contents = bundle.join("Contents");
    std::fs::create_dir_all(contents.join("MacOS"))?;
    std::fs::write(contents.join("Info.plist"), INFO_PLIST)?;
    std::fs::copy(library, contents.join("MacOS").join(MACOS_BINARY)).map(|_| ())
}

/// The name of the binary in a bundle of [`add_macos_bundle`].
pub const MACOS_BINARY: &str = "Test Binary";

const INFO_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>Test Binary</string>
  <key>CFBundleIdentifier</key>
  <string>org.sounder.test</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundlePackageType</key>
  <string>BNDL</string>
</dict>
</plist>
"#;

/// The ID of the gain effect.
pub const GAIN_ID: &str = "org.sounder.test.gain";

/// The ID of the sine instrument.
pub const SINE_ID: &str = "org.sounder.test.sine";

/// The ID of the fault effect.
pub const FAULT_ID: &str = "org.sounder.test.fault";

/// The parameter ID of the fault effect: 0 passes the signal, 1 stops the
/// process at once like a crash, 2 hangs in the audio thread, 3 asks the
/// host once for a restart (like a plugin with a new latency), 4 reports
/// each value of [`FAULT_PARAM_LEVEL`] back to the host (some plugins do),
/// 5 sets the level once to [`FAULT_EDIT_LEVEL`] like a window of the plugin.
///
/// The "crash" is an exit with [`FAULT_EXIT_CODE`], not `abort`: an abort
/// would leave a core dump in the system for each test run.
pub const FAULT_PARAM_FAULT: u32 = 1;

/// The parameter ID of a level (0 to 100) of the fault effect without a sound.
pub const FAULT_PARAM_LEVEL: u32 = 2;

/// The level that the fault effect sets itself.
pub const FAULT_EDIT_LEVEL: f64 = 77.0;

/// The exit code of the process when the fault effect "crashes".
pub const FAULT_EXIT_CODE: i32 = 70;

/// The latency of the gain effect in frames.
pub const GAIN_LATENCY: u32 = 16;

/// The parameter IDs of the gain effect: gain in dB and mute (0 or 1).
pub const GAIN_PARAM_GAIN: u32 = 1;
/// See [`GAIN_PARAM_GAIN`].
pub const GAIN_PARAM_MUTE: u32 = 2;

/// The parameter IDs of the sine instrument: volume in dB and release in seconds.
pub const SINE_PARAM_VOLUME: u32 = 1;
/// See [`SINE_PARAM_VOLUME`].
pub const SINE_PARAM_RELEASE: u32 = 2;
/// The parameter ID of the "tempo as pitch" switch of the sine instrument (0 or 1).
pub const SINE_PARAM_TEMPO_PITCH: u32 = 3;

/// The number of voices of the sine instrument.
const SINE_VOICES: usize = 8;

/// The description of one parameter.
struct ParamSpec {
    id: u32,
    name: &'static str,
    min: f64,
    max: f64,
    default: f64,
    stepped: bool,
}

const GAIN_PARAMS: [ParamSpec; 2] = [
    ParamSpec {
        id: GAIN_PARAM_GAIN,
        name: "Gain",
        min: -60.0,
        max: 12.0,
        default: 0.0,
        stepped: false,
    },
    ParamSpec {
        id: GAIN_PARAM_MUTE,
        name: "Mute",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        stepped: true,
    },
];

const SINE_PARAMS: [ParamSpec; 3] = [
    ParamSpec {
        id: SINE_PARAM_VOLUME,
        name: "Volume",
        min: -48.0,
        max: 6.0,
        default: -12.0,
        stepped: false,
    },
    ParamSpec {
        id: SINE_PARAM_RELEASE,
        name: "Release",
        min: 0.005,
        max: 2.0,
        default: 0.2,
        stepped: false,
    },
    ParamSpec {
        id: SINE_PARAM_TEMPO_PITCH,
        name: "Tempo as pitch",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        stepped: true,
    },
];

const FAULT_PARAMS: [ParamSpec; 2] = [
    ParamSpec {
        id: FAULT_PARAM_FAULT,
        name: "Fault",
        min: 0.0,
        max: 5.0,
        default: 0.0,
        stepped: true,
    },
    ParamSpec {
        id: FAULT_PARAM_LEVEL,
        name: "Level",
        min: 0.0,
        max: 100.0,
        default: 0.0,
        stepped: false,
    },
];

/// Parameter values that the main thread and the audio thread share.
pub struct Params {
    specs: &'static [ParamSpec],
    values: Vec<AtomicU64>,
}

impl Params {
    fn new(specs: &'static [ParamSpec]) -> Self {
        calls::note("create");
        Self {
            specs,
            values: specs
                .iter()
                .map(|s| AtomicU64::new(s.default.to_bits()))
                .collect(),
        }
    }

    fn index(&self, id: u32) -> Option<usize> {
        self.specs.iter().position(|s| s.id == id)
    }

    fn get(&self, id: u32) -> Option<f64> {
        let index = self.index(id)?;
        Some(f64::from_bits(self.values[index].load(Ordering::Relaxed)))
    }

    fn set(&self, id: u32, value: f64) {
        if let Some(index) = self.index(id) {
            let spec = &self.specs[index];
            let value = value.clamp(spec.min, spec.max);
            self.values[index].store(value.to_bits(), Ordering::Relaxed);
        }
    }

    /// Apply the parameter events of a block.
    fn apply(&self, events: &InputEvents) {
        for event in events {
            if let Some(CoreEventSpace::ParamValue(event)) = event.as_core_event() {
                self.apply_one(event);
            }
        }
    }

    fn apply_one(&self, event: &ParamValueEvent) {
        if let Some(id) = event.param_id() {
            self.set(id.get(), event.value());
        }
    }

    fn info(&self, index: u32, writer: &mut ParamInfoWriter) {
        let Some(spec) = self.specs.get(index as usize) else {
            return;
        };
        let mut flags = ParamInfoFlags::IS_AUTOMATABLE;
        if spec.stepped {
            flags |= ParamInfoFlags::IS_STEPPED;
        }
        writer.set(&ParamInfo {
            id: ClapId::new(spec.id),
            flags,
            cookie: Cookie::empty(),
            name: spec.name.as_bytes(),
            module: b"",
            min_value: spec.min,
            max_value: spec.max,
            default_value: spec.default,
        });
    }

    /// Write all values as little-endian `f64`, in the order of the specs.
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        calls::note("save state");
        for value in &self.values {
            let bits = value.load(Ordering::Relaxed);
            output
                .write_all(&f64::from_bits(bits).to_le_bytes())
                .map_err(|_| PluginError::Message("cannot write the state"))?;
        }
        Ok(())
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        calls::note("load state");
        let mut bytes = Vec::new();
        input
            .read_to_end(&mut bytes)
            .map_err(|_| PluginError::Message("cannot read the state"))?;
        let (chunks, _) = bytes.as_chunks::<8>();
        for (spec, chunk) in self.specs.iter().zip(chunks) {
            self.set(spec.id, f64::from_le_bytes(*chunk));
        }
        Ok(())
    }
}

impl Drop for Params {
    fn drop(&mut self) {
        calls::note("destroy");
    }
}

impl PluginShared<'_> for Params {}

/// The main thread part of both plugins: it reads and writes the shared values.
pub struct MainThread<'a> {
    params: &'a Params,
    latency: u32,
    /// Tells if the plugin has an audio input (an effect) or not (an instrument).
    has_input: bool,
}

impl<'a> PluginMainThread<'a, Params> for MainThread<'a> {}

impl PluginMainThreadParams for MainThread<'_> {
    fn count(&self) -> u32 {
        self.params.specs.len() as u32
    }

    fn get_info(&self, param_index: u32, info: &mut ParamInfoWriter) {
        self.params.info(param_index, info);
    }

    fn get_value(&self, param_id: ClapId) -> Option<f64> {
        self.params.get(param_id.get())
    }

    fn value_to_text(
        &self,
        _param_id: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> std::fmt::Result {
        write!(writer, "{value:.2}")
    }

    fn text_to_value(&self, _param_id: ClapId, text: &CStr) -> Option<f64> {
        text.to_str().ok()?.trim().parse().ok()
    }

    fn flush(&self, input: &InputEvents, _output: &mut OutputEvents) {
        self.params.apply(input);
    }
}

impl PluginStateImpl for MainThread<'_> {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        self.params.save(output)
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        self.params.load(input)
    }
}

impl PluginLatencyImpl for MainThread<'_> {
    fn get(&self) -> u32 {
        self.latency
    }
}

impl PluginAudioPortsImpl for MainThread<'_> {
    fn count(&self, is_input: bool) -> u32 {
        u32::from(!is_input || self.has_input)
    }

    fn get(&self, index: u32, _is_input: bool, writer: &mut AudioPortInfoWriter) {
        if index == 0 {
            writer.set(&AudioPortInfo {
                id: ClapId::new(0),
                name: b"Main",
                channel_count: 2,
                flags: AudioPortFlags::IS_MAIN,
                port_type: Some(AudioPortType::STEREO),
                in_place_pair: None,
            });
        }
    }
}

impl PluginNotePortsImpl for MainThread<'_> {
    fn count(&self, is_input: bool) -> u32 {
        u32::from(is_input)
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut NotePortInfoWriter) {
        if index == 0 && is_input {
            writer.set(&NotePortInfo {
                id: ClapId::new(0),
                name: b"Notes",
                supported_dialects: NoteDialects::CLAP | NoteDialects::MIDI,
                preferred_dialect: Some(NoteDialect::Clap),
            });
        }
    }
}

/// Give the linear gain for a level in dB.
fn db_to_gain(db: f64) -> f32 {
    10.0_f64.powf(db / 20.0) as f32
}

// --- Gain effect ---

/// The gain effect.
pub struct GainPlugin;

impl Plugin for GainPlugin {
    type AudioProcessor<'a> = GainProcessor<'a>;
    type Shared<'a> = Params;
    type MainThread<'a> = MainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&Params>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginParams>()
            .register::<PluginState>()
            .register::<PluginLatency>();
    }
}

/// The audio processor of the gain effect.
pub struct GainProcessor<'a> {
    params: &'a Params,
    /// The delay lines of both sides, [`GAIN_LATENCY`] frames long.
    delay: [Vec<f32>; 2],
    position: usize,
}

impl<'a> PluginAudioProcessor<'a, Params, MainThread<'a>> for GainProcessor<'a> {
    fn activate(
        _host: HostAudioProcessorHandle<'a>,
        _main_thread: &MainThread<'a>,
        shared: &'a Params,
        _config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        calls::note("activate");
        let line = vec![0.0; GAIN_LATENCY as usize];
        Ok(Self {
            params: shared,
            delay: [line.clone(), line],
            position: 0,
        })
    }

    fn deactivate(self, _main_thread: &MainThread<'a>) {
        calls::note("deactivate");
    }

    fn start_processing(&mut self) -> Result<(), PluginError> {
        calls::note("start");
        Ok(())
    }

    fn stop_processing(&mut self) {
        calls::note("stop");
    }

    fn process(
        &mut self,
        _process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        self.params.apply(events.input);
        let mute = self.params.get(GAIN_PARAM_MUTE).unwrap_or(0.0) >= 0.5;
        let gain = if mute {
            0.0
        } else {
            db_to_gain(self.params.get(GAIN_PARAM_GAIN).unwrap_or(0.0))
        };

        let mut port = audio
            .port_pair(0)
            .ok_or(PluginError::Message("no audio port"))?;
        let mut channels = port
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("no 32-bit audio"))?;
        let start = self.position;
        for (side, pair) in channels.iter_mut().enumerate().take(2) {
            let line = &mut self.delay[side];
            let mut position = start;
            let mut step = |sample: f32| {
                let out = line[position];
                line[position] = sample * gain;
                position = (position + 1) % line.len();
                out
            };
            match pair {
                ChannelPair::InputOutput(input, output) => {
                    for (out, sample) in output.iter_mut().zip(input) {
                        *out = step(*sample);
                    }
                }
                ChannelPair::InPlace(buffer) => {
                    for sample in buffer.iter_mut() {
                        *sample = step(*sample);
                    }
                }
                ChannelPair::OutputOnly(buffer) => buffer.fill(0.0),
                ChannelPair::InputOnly(_) => {}
            }
        }
        let frames = audio.frames_count() as usize;
        self.position = (start + frames) % GAIN_LATENCY as usize;
        Ok(ProcessStatus::Continue)
    }
}

impl PluginAudioProcessorParams for GainProcessor<'_> {
    fn flush(&mut self, input: &InputEvents, _output: &mut OutputEvents) {
        self.params.apply(input);
    }
}

// --- Fault effect ---

/// The fault effect.
pub struct FaultPlugin;

impl Plugin for FaultPlugin {
    type AudioProcessor<'a> = FaultProcessor<'a>;
    type Shared<'a> = Params;
    type MainThread<'a> = MainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&Params>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginParams>()
            .register::<PluginState>();
    }
}

/// The audio processor of the fault effect.
pub struct FaultProcessor<'a> {
    params: &'a Params,
    host: HostAudioProcessorHandle<'a>,
    /// Tells if the processor asked for its restart already.
    restart_asked: bool,
    /// Tells if the processor made its edit of the level already.
    edited: bool,
}

impl FaultProcessor<'_> {
    /// Tell the host the level, like a plugin window.
    fn report_level(&self, output: &mut OutputEvents) -> Result<(), PluginError> {
        let level = self.params.get(FAULT_PARAM_LEVEL).unwrap_or(0.0);
        let id = ClapId::new(FAULT_PARAM_LEVEL);
        output
            .try_push(ParamValueEvent::new(0, id, Pckn::match_all(), level))
            .map_err(|_| PluginError::Message("cannot report the level"))
    }
}

impl<'a> PluginAudioProcessor<'a, Params, MainThread<'a>> for FaultProcessor<'a> {
    fn activate(
        host: HostAudioProcessorHandle<'a>,
        _main_thread: &MainThread<'a>,
        shared: &'a Params,
        _config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        Ok(Self {
            params: shared,
            host,
            restart_asked: false,
            edited: false,
        })
    }

    fn process(
        &mut self,
        _process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        self.params.apply(events.input);
        match self.params.get(FAULT_PARAM_FAULT).unwrap_or(0.0).round() as u32 {
            1 => std::process::exit(FAULT_EXIT_CODE),
            2 => loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
            },
            3 if !self.restart_asked => {
                self.restart_asked = true;
                self.host.request_restart();
            }
            4 => self.report_level(events.output)?,
            5 if !self.edited => {
                self.edited = true;
                self.params.set(FAULT_PARAM_LEVEL, FAULT_EDIT_LEVEL);
                self.report_level(events.output)?;
            }
            _ => {}
        }
        let mut port = audio
            .port_pair(0)
            .ok_or(PluginError::Message("no audio port"))?;
        let mut channels = port
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("no 32-bit audio"))?;
        for pair in channels.iter_mut().take(2) {
            match pair {
                ChannelPair::InputOutput(input, output) => output.copy_from_slice(input),
                ChannelPair::OutputOnly(buffer) => buffer.fill(0.0),
                ChannelPair::InPlace(_) | ChannelPair::InputOnly(_) => {}
            }
        }
        Ok(ProcessStatus::Continue)
    }
}

impl PluginAudioProcessorParams for FaultProcessor<'_> {
    fn flush(&mut self, input: &InputEvents, _output: &mut OutputEvents) {
        self.params.apply(input);
    }
}

// --- Sine instrument ---

/// The sine instrument.
pub struct SinePlugin;

impl Plugin for SinePlugin {
    type AudioProcessor<'a> = SineProcessor<'a>;
    type Shared<'a> = Params;
    type MainThread<'a> = MainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&Params>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginNotePorts>()
            .register::<PluginParams>()
            .register::<PluginState>();
    }
}

/// One voice of the sine instrument.
#[derive(Clone, Copy, Default)]
struct SineVoice {
    key: Option<u16>,
    phase: f32,
    step: f32,
    level: f32,
    velocity: f32,
    releasing: bool,
}

/// The audio processor of the sine instrument.
pub struct SineProcessor<'a> {
    params: &'a Params,
    sample_rate: f32,
    voices: [SineVoice; SINE_VOICES],
    /// The frequency factor of the MIDI pitch bend (two semitones to each side).
    bend: f32,
    /// The tempo of the host transport in the current block, if the host gives it.
    tempo: Option<f64>,
}

impl SineProcessor<'_> {
    fn note_on(&mut self, key: u16, velocity: f64) {
        let index = self
            .voices
            .iter()
            .position(|v| v.key.is_none() && v.level == 0.0)
            .unwrap_or(0);
        let frequency = 440.0 * 2.0_f32.powf((f32::from(key) - 69.0) / 12.0);
        self.voices[index] = SineVoice {
            key: Some(key),
            phase: 0.0,
            step: frequency / self.sample_rate,
            level: 0.0,
            velocity: velocity as f32,
            releasing: false,
        };
    }

    fn note_off(&mut self, key: u16) {
        for voice in &mut self.voices {
            if voice.key == Some(key) {
                voice.releasing = true;
                voice.key = None;
            }
        }
    }

    fn next_frame(&mut self, attack: f32, release: f32) -> f32 {
        let tempo_step = self
            .tempo
            .filter(|_| self.params.get(SINE_PARAM_TEMPO_PITCH).unwrap_or(0.0) >= 0.5)
            .map(|tempo| tempo as f32 / self.sample_rate);
        let mut sum = 0.0;
        for voice in &mut self.voices {
            if voice.releasing {
                voice.level = (voice.level - release).max(0.0);
            } else if voice.key.is_some() {
                voice.level = (voice.level + attack).min(1.0);
            }
            if voice.level > 0.0 {
                sum += (voice.phase * std::f32::consts::TAU).sin() * voice.level * voice.velocity;
                let step = tempo_step.unwrap_or(voice.step * self.bend);
                voice.phase = (voice.phase + step).fract();
            }
        }
        sum
    }
}

impl<'a> PluginAudioProcessor<'a, Params, MainThread<'a>> for SineProcessor<'a> {
    fn activate(
        _host: HostAudioProcessorHandle<'a>,
        _main_thread: &MainThread<'a>,
        shared: &'a Params,
        config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        Ok(Self {
            params: shared,
            sample_rate: config.sample_rate as f32,
            voices: [SineVoice::default(); SINE_VOICES],
            bend: 1.0,
            tempo: None,
        })
    }

    fn process(
        &mut self,
        process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        self.tempo = process.transport.map(|t| t.tempo);
        let frames = audio.frames_count();
        let mut port = audio
            .output_port(0)
            .ok_or(PluginError::Message("no audio port"))?;
        let mut channels = port
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("no 32-bit audio"))?;

        let attack = 1.0 / (0.005 * self.sample_rate);
        let mut events = events.input.iter().peekable();
        for frame in 0..frames {
            while let Some(event) = events.next_if(|e| e.header().time() <= frame) {
                match event.as_core_event() {
                    Some(CoreEventSpace::NoteOn(note)) => {
                        if let Some(key) = note.key().into_specific() {
                            self.note_on(key, note.velocity());
                        }
                    }
                    Some(CoreEventSpace::NoteOff(note)) => {
                        if let Some(key) = note.key().into_specific() {
                            self.note_off(key);
                        }
                    }
                    Some(CoreEventSpace::ParamValue(event)) => self.params.apply_one(event),
                    Some(CoreEventSpace::Midi(event)) => {
                        let [status, low, high] = event.data();
                        if status & 0xf0 == 0xe0 {
                            let value = f32::from(u16::from(high) << 7 | u16::from(low));
                            let semitones = (value / 8192.0 - 1.0) * 2.0;
                            self.bend = 2.0_f32.powf(semitones / 12.0);
                        }
                    }
                    _ => {}
                }
            }
            let volume = db_to_gain(self.params.get(SINE_PARAM_VOLUME).unwrap_or(-12.0));
            let release_seconds = self.params.get(SINE_PARAM_RELEASE).unwrap_or(0.2) as f32;
            let release = 1.0 / (release_seconds * self.sample_rate);
            let value = self.next_frame(attack, release) * volume;
            for channel in channels.iter_mut().take(2) {
                channel[frame as usize] = value;
            }
        }
        Ok(ProcessStatus::Continue)
    }
}

impl PluginAudioProcessorParams for SineProcessor<'_> {
    fn flush(&mut self, input: &InputEvents, _output: &mut OutputEvents) {
        self.params.apply(input);
    }
}

// --- Entry ---

/// The plugin factory with the test plugins.
pub struct TestFactory {
    gain: PluginDescriptor,
    sine: PluginDescriptor,
    fault: PluginDescriptor,
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    window: PluginDescriptor,
}

impl PluginFactoryImpl for TestFactory {
    fn plugin_count(&self) -> u32 {
        if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
            4
        } else {
            3
        }
    }

    fn plugin_descriptor(&self, index: u32) -> Option<&PluginDescriptor> {
        match index {
            0 => Some(&self.gain),
            1 => Some(&self.sine),
            2 => Some(&self.fault),
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            3 => Some(&self.window),
            _ => None,
        }
    }

    fn create_plugin<'a>(
        &'a self,
        host_info: HostInfo<'a>,
        plugin_id: &CStr,
    ) -> Option<PluginInstance<'a>> {
        if plugin_id == self.gain.id()? {
            Some(PluginInstance::new::<GainPlugin>(
                host_info,
                &self.gain,
                |_| Ok(Params::new(&GAIN_PARAMS)),
                |_, params| {
                    Ok(MainThread {
                        params,
                        latency: GAIN_LATENCY,
                        has_input: true,
                    })
                },
            ))
        } else if plugin_id == self.sine.id()? {
            Some(PluginInstance::new::<SinePlugin>(
                host_info,
                &self.sine,
                |_| Ok(Params::new(&SINE_PARAMS)),
                |_, params| {
                    Ok(MainThread {
                        params,
                        latency: 0,
                        has_input: false,
                    })
                },
            ))
        } else if plugin_id == self.fault.id()? {
            Some(PluginInstance::new::<FaultPlugin>(
                host_info,
                &self.fault,
                |_| Ok(Params::new(&FAULT_PARAMS)),
                |_, params| {
                    Ok(MainThread {
                        params,
                        latency: 0,
                        has_input: true,
                    })
                },
            ))
        } else {
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            if plugin_id == self.window.id()? {
                return Some(window_plugin::new(host_info, &self.window));
            }
            None
        }
    }
}

/// The entry of the test plugins.
pub struct TestEntry {
    factory: PluginFactoryWrapper<TestFactory>,
}

impl Drop for TestEntry {
    fn drop(&mut self) {
        calls::note("unload library");
    }
}

impl Entry for TestEntry {
    fn new(_bundle_path: Option<&CStr>) -> Result<Self, EntryLoadError> {
        calls::note("load library");
        let gain = PluginDescriptor::new(GAIN_ID, "Sounder Test Gain")
            .with_vendor("Sounder")
            .with_version("1.0.0")
            .with_features([c"audio-effect", c"stereo"]);
        let sine = PluginDescriptor::new(SINE_ID, "Sounder Test Sine")
            .with_vendor("Sounder")
            .with_version("1.0.0")
            .with_features([c"instrument", c"synthesizer"]);
        let fault = PluginDescriptor::new(FAULT_ID, "Sounder Test Fault")
            .with_vendor("Sounder")
            .with_version("1.0.0")
            .with_features([c"audio-effect", c"stereo"]);
        Ok(Self {
            factory: PluginFactoryWrapper::new(TestFactory {
                gain,
                sine,
                fault,
                #[cfg(any(target_os = "linux", target_os = "macos", windows))]
                window: window_plugin::descriptor(),
            }),
        })
    }

    fn declare_factories<'a>(&'a self, builder: &mut EntryFactories<'a>) {
        builder.register_factory(&self.factory);
    }
}

clack_export_entry!(TestEntry);
