//! The CLAP plugin of a synth: entry, factory, extensions and the audio processor.
//!
//! The processor cuts each block at the event times, so notes, parameter
//! changes and controllers act at their exact frame. The sustain pedal holds
//! the note ends here: the engines never see the pedal.

use std::ffi::CStr;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::marker::PhantomData;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

pub use clack_plugin;

use clack_extensions::audio_ports::{
    AudioPortFlags, AudioPortInfo, AudioPortInfoWriter, AudioPortType, PluginAudioPorts,
    PluginAudioPortsImpl,
};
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
use clack_plugin::events::event_types::{TransportEvent, TransportFlags};
use clack_plugin::events::spaces::CoreEventSpace;
use clack_plugin::prelude::*;
use clack_plugin::stream::{InputStream, OutputStream};
use clack_plugin::utils::Cookie;
use sounder_core::wave::WavePatch;
use sounder_dsp::TransportInfo;
use sounder_modkit::{Kit, ModPatch};

use crate::engine::{StateData, SynthDef, SynthEngine};
use crate::expression::{Expression, MidiAction};
use crate::kit::{KitMailbox, decode_kit, encode_kit};
use crate::live_step::{LiveStep, LiveStepSource, PluginLiveStep};
use crate::live_view::{LiveView, LiveViewSource, PluginLiveView, WRITE_FRAMES};
use crate::mailbox::Mailbox;
use crate::params::{Params, decode_extra, encode_extra};
use crate::waves::{WaveBanks, decode_waves, encode_waves, encoded_line};

/// The number of MIDI keys.
const KEYS: usize = 128;

/// The CLAP plugin type of the synth `D`.
pub struct SynthPlugin<D>(PhantomData<fn() -> D>);

impl<D: SynthDef> Plugin for SynthPlugin<D> {
    type AudioProcessor<'a> = SynthProcessor<'a, D>;
    type Shared<'a> = SynthShared;
    type MainThread<'a> = SynthMainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&SynthShared>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginNotePorts>()
            .register::<PluginParams>()
            .register::<PluginState>()
            .register::<PluginLiveStep>()
            .register::<PluginLiveView>();
    }
}

/// The wavetables of the last state load.
#[derive(Default)]
struct SavedWaves {
    patch: WavePatch,
    /// The state line of `patch`, if the load had it: a save then does not write it again.
    line: Option<String>,
}

/// The data that all threads of one instance share: the parameter values and the extra state.
pub struct SynthShared {
    params: Params,
    /// The extra state of the engine as `f32` bits ([`SynthDef::EXTRA_STATE`] values).
    extra: Vec<AtomicU32>,
    /// Goes up at each state load: the audio thread then gives the new extra state to the engine.
    extra_generation: AtomicU32,
    /// The sections of the parameter list ([`SynthDef::GROUPS`]).
    groups: &'static [(usize, &'static str)],
    /// Tells if the synth has the Mod kit ([`SynthDef::KIT`]).
    has_kit: bool,
    /// The Mod kit patch of the last state load, for the next save. Only the
    /// main thread locks it.
    kit_patch: Mutex<ModPatch>,
    /// The new kits for the audio thread.
    kit: KitMailbox,
    /// Tells if the synth has user wavetables ([`SynthDef::WAVES`]).
    has_waves: bool,
    /// The wavetables of the last state load, for the next save. Only the
    /// main thread locks it.
    saved_waves: Mutex<SavedWaves>,
    /// The new wavetable banks for the audio thread.
    waves: Mailbox<WaveBanks>,
    /// The data line of the synth ([`SynthDef::DATA`]).
    data_def: Option<StateData>,
    /// The data line of the last state load (with its line end, empty for
    /// none), for the next save. Only the main thread locks it.
    data_line: Mutex<String>,
    /// The new data for the audio thread.
    data: Mailbox<Box<dyn std::any::Any + Send>>,
    /// The step that the sequencer of the synth plays now.
    live_step: LiveStep,
    /// The live values of the synth ([`SynthDef::LIVE_VALUES`]).
    live_view: LiveView,
}

impl SynthShared {
    fn new<D: SynthDef>() -> Self {
        Self {
            params: Params::new(D::PARAMS),
            extra: (0..D::EXTRA_STATE).map(|_| AtomicU32::new(0)).collect(),
            extra_generation: AtomicU32::new(0),
            groups: D::GROUPS,
            has_kit: D::KIT,
            kit_patch: Mutex::new(ModPatch::default()),
            kit: KitMailbox::default(),
            has_waves: D::WAVES,
            saved_waves: Mutex::new(SavedWaves::default()),
            waves: Mailbox::default(),
            data_def: D::DATA,
            data_line: Mutex::new(String::new()),
            data: Mailbox::default(),
            live_step: LiveStep::default(),
            live_view: LiveView::new(D::LIVE_VALUES),
        }
    }

    /// Give the data line of the last state load.
    fn data_line(&self) -> String {
        // A panic of another main thread call cannot leave a half line: use it.
        self.data_line
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Keep the data line of `state` for the saves and give its data to the
    /// audio thread. The same line as before keeps the data, unless `force`.
    fn set_data_line(&self, state: &str, force: bool) {
        let Some(def) = self.data_def else {
            return;
        };
        let line = state
            .lines()
            .find(|line| line.split(' ').next() == Some(def.word))
            .map(|line| format!("{line}\n"))
            .unwrap_or_default();
        let mut kept = self
            .data_line
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *kept == line && !force {
            return;
        }
        self.data.post(Box::new((def.prepare)(line.trim_end())));
        *kept = line;
    }

    /// Give the Mod kit patch of the last state load.
    fn kit_patch(&self) -> ModPatch {
        // A panic of another main thread call cannot leave a half patch: use it.
        self.kit_patch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Keep `patch` for the saves and give its kit to the audio thread.
    fn set_kit_patch(&self, patch: ModPatch) {
        self.kit.post(Box::new(Kit::new(&patch)));
        *self
            .kit_patch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = patch;
    }

    /// Lock the wavetables of the last state load.
    fn saved_waves(&self) -> std::sync::MutexGuard<'_, SavedWaves> {
        // A panic of another main thread call cannot leave a half patch: use it.
        self.saved_waves
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Give the state line of the wavetables of the last state load.
    fn waves_line(&self) -> String {
        let saved = self.saved_waves();
        let Some(line) = &saved.line else {
            return encode_waves(&saved.patch);
        };
        debug_assert!(*line == encode_waves(&saved.patch));
        line.clone()
    }

    /// Give the banks of the wavetables of the last state load to the audio thread.
    fn post_waves(&self) {
        let banks = WaveBanks::new(&self.saved_waves().patch);
        self.waves.post(Box::new(banks));
    }

    fn extra_values(&self) -> Vec<f32> {
        self.extra
            .iter()
            .map(|v| f32::from_bits(v.load(Ordering::Relaxed)))
            .collect()
    }
}

impl PluginShared<'_> for SynthShared {}

impl LiveStepSource for SynthShared {
    fn live_step(&self) -> &LiveStep {
        &self.live_step
    }
}

impl LiveViewSource for SynthShared {
    fn live_view(&self) -> &LiveView {
        &self.live_view
    }
}

/// The main thread part: parameter information, display text and state.
pub struct SynthMainThread<'a> {
    shared: &'a SynthShared,
}

impl<'a> PluginMainThread<'a, SynthShared> for SynthMainThread<'a> {}

impl PluginMainThreadParams for SynthMainThread<'_> {
    fn count(&self) -> u32 {
        self.shared.params.specs().len() as u32
    }

    fn get_info(&self, param_index: u32, info: &mut ParamInfoWriter) {
        let Some(spec) = self.shared.params.specs().get(param_index as usize) else {
            return;
        };
        let mut flags = ParamInfoFlags::IS_AUTOMATABLE;
        if spec.is_stepped() {
            flags |= ParamInfoFlags::IS_STEPPED;
        }
        info.set(&ParamInfo {
            id: ClapId::new(spec.id),
            flags,
            cookie: Cookie::empty(),
            name: spec.name.as_bytes(),
            module: crate::engine::group_of(self.shared.groups, param_index as usize).as_bytes(),
            min_value: spec.min,
            max_value: spec.max,
            default_value: spec.default,
        });
    }

    fn get_value(&self, param_id: ClapId) -> Option<f64> {
        self.shared.params.get_by_id(param_id.get())
    }

    fn value_to_text(
        &self,
        param_id: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> std::fmt::Result {
        match self.shared.params.index(param_id.get()) {
            Some(index) => self.shared.params.specs()[index].format(value, writer),
            None => write!(writer, "{value}"),
        }
    }

    fn text_to_value(&self, param_id: ClapId, text: &CStr) -> Option<f64> {
        let index = self.shared.params.index(param_id.get())?;
        self.shared.params.specs()[index].parse(text.to_str().ok()?)
    }

    fn flush(&self, input: &InputEvents, _output: &mut OutputEvents) {
        for event in input {
            if let Some(CoreEventSpace::ParamValue(event)) = event.as_core_event()
                && let Some(id) = event.param_id()
            {
                self.shared.params.set_by_id(id.get(), event.value());
            }
        }
    }
}

impl PluginStateImpl for SynthMainThread<'_> {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        let mut text = self.shared.params.save() + &encode_extra(&self.shared.extra_values());
        if self.shared.has_kit {
            text += &encode_kit(&self.shared.kit_patch());
        }
        if self.shared.has_waves {
            text += &self.shared.waves_line();
        }
        text += &self.shared.data_line();
        output
            .write_all(text.as_bytes())
            .map_err(|_| PluginError::Message("cannot write the state"))
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        let mut text = String::new();
        input
            .read_to_string(&mut text)
            .map_err(|_| PluginError::Message("cannot read the state"))?;
        self.shared
            .params
            .load(&text)
            .map_err(|_| PluginError::Message("the state is not a Sounder synth state"))?;
        if !self.shared.extra.is_empty() {
            let mut values = vec![0.0; self.shared.extra.len()];
            decode_extra(&text, &mut values);
            for (slot, value) in self.shared.extra.iter().zip(values) {
                slot.store(value.to_bits(), Ordering::Relaxed);
            }
            self.shared.extra_generation.fetch_add(1, Ordering::Release);
        }
        if self.shared.has_kit {
            self.shared.set_kit_patch(decode_kit(&text));
        }
        if self.shared.has_waves {
            *self.shared.saved_waves() = SavedWaves {
                line: encoded_line(&text),
                patch: decode_waves(&text),
            };
            self.shared.post_waves();
        }
        self.shared.set_data_line(&text, false);
        Ok(())
    }
}

impl PluginAudioPortsImpl for SynthMainThread<'_> {
    fn count(&self, is_input: bool) -> u32 {
        u32::from(!is_input)
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut AudioPortInfoWriter) {
        if index == 0 && !is_input {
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

impl PluginNotePortsImpl for SynthMainThread<'_> {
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

/// The audio processor of the synth `D`.
pub struct SynthProcessor<'a, D: SynthDef> {
    shared: &'a SynthShared,
    engine: D::Engine,
    /// The parameter values that the engine has.
    applied: Vec<f64>,
    expression: Expression,
    /// The channel of each key whose note end waits for the sustain pedal.
    sustained: [Option<u8>; KEYS],
    left: Vec<f32>,
    right: Vec<f32>,
    sample_rate: f32,
    /// The extra state generation that the engine has.
    extra_seen: u32,
    /// A buffer for the extra state at a load, made at the activation.
    extra: Vec<f32>,
    /// A buffer for the live values, made at the activation.
    live: Vec<f32>,
    /// Tells if a window looks at the live values.
    is_watched: bool,
    /// The frames since the last write of the live values.
    unwritten: u32,
}

impl<D: SynthDef> SynthProcessor<'_, D> {
    /// Give a new extra state to the engine after a state load, and copy a changed extra state
    /// of the engine for the next save.
    fn sync_extra_state(&mut self) {
        if self.extra.is_empty() {
            return;
        }
        let generation = self.shared.extra_generation.load(Ordering::Acquire);
        if generation != self.extra_seen {
            self.extra_seen = generation;
            for (value, slot) in self.extra.iter_mut().zip(&self.shared.extra) {
                *value = f32::from_bits(slot.load(Ordering::Relaxed));
            }
            self.engine.load_extra_state(&self.extra);
        } else if self.engine.take_extra_state_change() {
            for (slot, value) in self.shared.extra.iter().zip(self.engine.extra_state()) {
                slot.store(value.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// Tell the engine if a window looks at its live values in a block of `frames`.
    fn watch(&mut self, frames: u32) {
        let watched = self.shared.live_view.pass(frames);
        if watched != self.is_watched {
            self.is_watched = watched;
            self.unwritten = 0;
            self.engine.watch(watched);
        }
    }

    /// Write the live values after a block of `frames` while a window looks at them.
    fn show_live(&mut self, frames: u32) {
        if !self.is_watched {
            return;
        }
        self.unwritten = self.unwritten.saturating_add(frames);
        if self.unwritten >= WRITE_FRAMES {
            self.unwritten = 0;
            self.engine.live_values(&mut self.live);
            self.shared.live_view.write(&self.live);
        }
    }

    /// Give the parameter values that changed outside the audio thread to the engine.
    fn sync_params(&mut self) {
        for (index, applied) in self.applied.iter_mut().enumerate() {
            let value = self.shared.params.get(index);
            if value.to_bits() != applied.to_bits() {
                *applied = value;
                self.engine.set_param(index, value as f32);
            }
        }
    }

    fn note_on(&mut self, channel: u8, key: u8, velocity: f32) {
        self.sustained[usize::from(key)] = None;
        self.engine.note_on_channel(channel, key, velocity);
    }

    fn note_off(&mut self, channel: u8, key: u8) {
        if self.expression.sustain {
            self.sustained[usize::from(key)] = Some(channel);
        } else {
            self.engine.note_off_channel(channel, key);
        }
    }

    /// End the notes that the pedal held, if the pedal is up.
    fn release_sustained(&mut self) {
        if self.expression.sustain {
            return;
        }
        for key in 0..KEYS {
            if let Some(channel) = self.sustained[key].take() {
                self.engine.note_off_channel(channel, key as u8);
            }
        }
    }

    fn handle(&mut self, event: &UnknownEvent) {
        match event.as_core_event() {
            Some(CoreEventSpace::NoteOn(note)) => {
                if let Some(key) = note.key().into_specific() {
                    let channel = note_channel(note.channel().into_specific());
                    self.note_on(channel, key.min(127) as u8, note.velocity() as f32);
                }
            }
            Some(CoreEventSpace::NoteOff(note)) => {
                if let Some(key) = note.key().into_specific() {
                    let channel = note_channel(note.channel().into_specific());
                    let key = key.min(127) as u8;
                    self.engine
                        .set_release_velocity(key, note.velocity().clamp(0.0, 1.0) as f32);
                    self.note_off(channel, key);
                }
            }
            Some(CoreEventSpace::ParamValue(change)) => {
                if let Some(index) = change
                    .param_id()
                    .and_then(|id| self.shared.params.index(id.get()))
                {
                    self.shared.params.set(index, change.value());
                    let value = self.shared.params.get(index);
                    self.applied[index] = value;
                    self.engine.set_param(index, value as f32);
                }
            }
            Some(CoreEventSpace::Midi(midi)) => {
                let channel = midi.data()[0] & 0x0f;
                self.handle_midi(channel, midi.data());
            }
            _ => {}
        }
    }

    fn handle_midi(&mut self, channel: u8, data: [u8; 3]) {
        match self.expression.apply_midi(data) {
            MidiAction::NoteOn(key, velocity) => self.note_on(channel, key, velocity),
            MidiAction::NoteOff(key) => self.note_off(channel, key),
            MidiAction::Expression => {
                self.engine.set_expression(&self.expression);
                self.release_sustained();
            }
            MidiAction::AllNotesOff => {
                self.sustained = [None; KEYS];
                for key in 0..KEYS as u8 {
                    self.engine.note_off_channel(channel, key);
                }
            }
            MidiAction::None => {}
        }
    }
}

/// Give the MIDI channel (0 to 15) of a note event. A note for all channels uses channel 0.
fn note_channel(channel: Option<u16>) -> u8 {
    channel.map_or(0, |c| c.min(15) as u8)
}

/// Give the transport of a CLAP transport event.
fn transport_info(event: &TransportEvent, sample_rate: f32) -> TransportInfo {
    let defaults = TransportInfo::default();
    let tempo = if event.flags.contains(TransportFlags::HAS_TEMPO) && event.tempo > 0.0 {
        event.tempo
    } else {
        defaults.tempo
    };
    let signature = event.flags.contains(TransportFlags::HAS_TIME_SIGNATURE);
    TransportInfo {
        playing: event.flags.contains(TransportFlags::IS_PLAYING),
        tempo,
        beats: event.song_pos_beats.to_float(),
        beats_per_frame: tempo / 60.0 / f64::from(sample_rate),
        numerator: if signature {
            event.time_signature_numerator
        } else {
            defaults.numerator
        },
        denominator: if signature {
            event.time_signature_denominator
        } else {
            defaults.denominator
        },
        bar_origin: defaults.bar_origin,
    }
}

impl<'a, D: SynthDef> PluginAudioProcessor<'a, SynthShared, SynthMainThread<'a>>
    for SynthProcessor<'a, D>
{
    fn activate(
        _host: HostAudioProcessorHandle<'a>,
        _main_thread: &SynthMainThread<'a>,
        shared: &'a SynthShared,
        config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        let sample_rate = config.sample_rate as f32;
        let frames = config.max_frames_count as usize;
        if shared.has_kit {
            // The new engine has no routes: the first block gets the kit of the state.
            shared.set_kit_patch(shared.kit_patch());
        }
        if shared.has_waves {
            // The new engine has no tables: the first block gets the tables of the state.
            shared.post_waves();
        }
        // The new engine has no data: the first block gets the data of the state.
        shared.set_data_line(&shared.data_line(), true);
        Ok(Self {
            shared,
            engine: D::engine(sample_rate),
            // NaN differs from each value: the first block gives all values to the engine.
            applied: vec![f64::NAN; shared.params.specs().len()],
            expression: Expression::default(),
            sustained: [None; KEYS],
            left: vec![0.0; frames],
            right: vec![0.0; frames],
            sample_rate,
            // A different generation: the first block gives the extra state to the engine.
            extra_seen: shared
                .extra_generation
                .load(Ordering::Acquire)
                .wrapping_sub(1),
            extra: vec![0.0; D::EXTRA_STATE],
            live: vec![0.0; D::LIVE_VALUES],
            is_watched: false,
            unwritten: 0,
        })
    }

    fn process(
        &mut self,
        process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        let mut transport = process
            .transport
            .map(|event| transport_info(event, self.sample_rate))
            .unwrap_or_default();
        self.sync_params();
        self.sync_extra_state();
        if self.shared.has_kit {
            let engine = &mut self.engine;
            self.shared.kit.take(|kit| engine.swap_kit(kit));
        }
        if self.shared.has_waves {
            let engine = &mut self.engine;
            self.shared.waves.take(|banks| engine.swap_waves(banks));
        }
        if self.shared.data_def.is_some() {
            let engine = &mut self.engine;
            self.shared.data.take(|data| engine.swap_data(data));
        }
        let frames = (audio.frames_count() as usize).min(self.left.len());
        self.watch(frames as u32);
        let mut start = 0;
        for event in events.input {
            let time = (event.header().time() as usize).min(frames);
            if time > start {
                self.engine.render(
                    &mut self.left[start..time],
                    &mut self.right[start..time],
                    &transport,
                );
                transport = transport.advanced((time - start) as u32);
                start = time;
            }
            self.handle(event);
        }
        if frames > start {
            self.engine.render(
                &mut self.left[start..frames],
                &mut self.right[start..frames],
                &transport,
            );
        }
        self.shared.live_step.set(self.engine.live_step());
        self.show_live(frames as u32);

        let mut port = audio
            .output_port(0)
            .ok_or(PluginError::Message("no audio port"))?;
        let mut channels = port
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("no 32-bit audio"))?;
        for (index, channel) in channels.iter_mut().enumerate().take(2) {
            let source = if index == 0 { &self.left } else { &self.right };
            let count = frames.min(channel.len());
            channel[..count].copy_from_slice(&source[..count]);
        }
        Ok(ProcessStatus::Continue)
    }

    fn reset(&mut self) {
        self.engine.reset();
        self.sustained = [None; KEYS];
    }
}

impl<D: SynthDef> PluginAudioProcessorParams for SynthProcessor<'_, D> {
    fn flush(&mut self, input: &InputEvents, _output: &mut OutputEvents) {
        for event in input {
            self.handle(event);
        }
    }
}

/// The plugin factory with the one plugin of the synth `D`.
pub struct SynthFactory<D> {
    descriptor: PluginDescriptor,
    _def: PhantomData<fn() -> D>,
}

impl<D: SynthDef> PluginFactoryImpl for SynthFactory<D> {
    fn plugin_count(&self) -> u32 {
        1
    }

    fn plugin_descriptor(&self, index: u32) -> Option<&PluginDescriptor> {
        (index == 0).then_some(&self.descriptor)
    }

    fn create_plugin<'a>(
        &'a self,
        host_info: HostInfo<'a>,
        plugin_id: &CStr,
    ) -> Option<PluginInstance<'a>> {
        (plugin_id == self.descriptor.id()?).then(|| {
            PluginInstance::new::<SynthPlugin<D>>(
                host_info,
                &self.descriptor,
                |_| Ok(SynthShared::new::<D>()),
                |_, shared| Ok(SynthMainThread { shared }),
            )
        })
    }
}

/// The CLAP entry of the synth `D`. [`crate::export_synth!`] exports it.
pub struct SynthEntry<D> {
    factory: PluginFactoryWrapper<SynthFactory<D>>,
}

impl<D: SynthDef> Entry for SynthEntry<D> {
    fn new(bundle_path: Option<&CStr>) -> Result<Self, EntryLoadError> {
        if let Some(path) = bundle_path.and_then(|p| p.to_str().ok()) {
            D::set_bundle_path(std::path::Path::new(path));
        }
        let descriptor = PluginDescriptor::new(D::ID, D::NAME)
            .with_vendor("Sounder")
            .with_version(D::VERSION)
            .with_description(D::DESCRIPTION)
            .with_features(D::FEATURES.iter().copied());
        Ok(Self {
            factory: PluginFactoryWrapper::new(SynthFactory {
                descriptor,
                _def: PhantomData,
            }),
        })
    }

    fn declare_factories<'a>(&'a self, builder: &mut EntryFactories<'a>) {
        builder.register_factory(&self.factory);
    }
}
