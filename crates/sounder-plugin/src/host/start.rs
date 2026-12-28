//! The start of a plugin: its library, its instance and its processor for the render graph.

use std::ffi::CString;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use clack_host::prelude::*;
use sounder_dsp::{Device, Instrument};
use sounder_engine::{MissingPlugin, PluginProvider};
use sounder_model::{
    ChainInstrument, DeviceId, DeviceModel, InstrumentModel, PluginFormat, PluginParam, PluginRef,
    TrackId,
};

use super::clap_calls::{
    audio_channels, clap_latency, exact_value, extensions, flush_values, load_state, read_params,
};
use super::clap_handlers::{MainState, SharedState, SounderHost};
use super::clap_plugin::ClapPlugin;
use super::record::Record;
use super::running::Age;
use super::vst3_plugin::Vst3Plugin;
use super::{Owner, PluginHost};
use crate::catalog::PluginInfo;
use crate::clap_gui;
use crate::clap_runner::ClapRunner;
use crate::isolation::{HostProgram, Remote, RemoteProcessor, StartPlugin};
use crate::processor::{BLOCK_FRAMES, EchoFilter, KnownValues, PluginProcessor, Role, Runner};
use crate::run_loop::RunLoop;
use crate::vst3::{self, Vst3Instance};
use crate::{PluginError, load_entry};

/// The number of parameter changes from one plugin that wait for the UI thread.
const CHANGE_QUEUE_CAPACITY: usize = 1024;

/// The plugin instance that an owner in the project needs.
pub(crate) struct StartRequest<'a> {
    pub(crate) owner: Owner,
    /// The plugin of the project with its saved state.
    pub(crate) plugin: &'a PluginRef,
    /// The values of the project, in index order.
    pub(crate) params: &'a [f32],
    pub(crate) sample_rate: u32,
    pub(crate) role: Role,
}

/// The processor of a new or running instance.
enum Started {
    Local(PluginProcessor),
    Remote(Box<RemoteProcessor>),
}

impl PluginHost {
    fn entry(&mut self, path: &Path) -> Result<&PluginEntry, PluginError> {
        if !self.entries.contains_key(path) {
            let entry = load_entry(path)?;
            self.entries.insert(path.to_owned(), entry);
        }
        Ok(&self.entries[path])
    }

    fn vst3_module(&mut self, path: &Path) -> Result<Arc<vst3::Module>, PluginError> {
        if let Some(module) = self.vst3_modules.get(path) {
            return Ok(Arc::clone(module));
        }
        let module = Arc::new(vst3::Module::load(path)?);
        self.vst3_modules
            .insert(path.to_owned(), Arc::clone(&module));
        Ok(module)
    }

    pub(super) fn instantiate_vst3(
        &mut self,
        info: &PluginInfo,
    ) -> Result<Vst3Instance, PluginError> {
        let cid = vst3::cid_from_text(&info.id)
            .ok_or_else(|| PluginError::Load(format!("bad VST3 class ID {}", info.id)))?;
        let module = self.vst3_module(&info.path)?;
        Vst3Instance::new(module, &cid)
    }

    pub(super) fn instantiate(
        &mut self,
        info: &PluginInfo,
    ) -> Result<PluginInstance<SounderHost>, PluginError> {
        let id = CString::new(info.id.as_str()).map_err(|e| PluginError::Load(e.to_string()))?;
        let host_info = self.host_info.clone();
        let entry = self.entry(&info.path)?;
        PluginInstance::<SounderHost>::new(
            |_| SharedState::new(),
            |shared| MainState {
                shared,
                run_loop: RunLoop::default(),
            },
            entry,
            &id,
            &host_info,
        )
        .map_err(|e| PluginError::Load(e.to_string()))
    }

    /// Make and start a new instance: in a plugin process if the plugin is isolated, else in
    /// this process.
    fn start(&mut self, request: &StartRequest<'_>) -> Result<Started, PluginError> {
        match self
            .host_program
            .clone()
            .filter(|_| request.plugin.isolated)
        {
            Some(program) => self.start_remote(request, &program).map(Started::Remote),
            None => self.start_local(request).map(Started::Local),
        }
    }

    /// Start a plugin process with a new instance.
    fn start_remote(
        &mut self,
        request: &StartRequest<'_>,
        program: &HostProgram,
    ) -> Result<Box<RemoteProcessor>, PluginError> {
        let info = self.known_plugin(&request.plugin.id)?;
        let key = self.new_key();
        let format = info.format;
        let mut start = Remote::start(
            program,
            key,
            self.lag,
            StartPlugin {
                info,
                plugin: request.plugin.clone(),
                params: request.params.to_vec(),
                sample_rate: request.sample_rate,
                instrument: request.role == Role::Instrument,
            },
        )?;
        if let Some(params) = start.params.take() {
            self.param_updates.push((request.owner, params));
        }
        let alive = Arc::new(AtomicBool::new(true));
        start.processor.set_alive(Arc::clone(&alive));
        let plugin = Box::new(start.remote);
        let mut record = Record::new(request, format, &*start.processor, alive, plugin);
        record.has_window = start.window;
        self.add(request.owner, record);
        self.find_vst3_windows();
        Ok(start.processor)
    }

    /// Make and start a new instance in this process.
    pub(crate) fn start_local(
        &mut self,
        request: &StartRequest<'_>,
    ) -> Result<PluginProcessor, PluginError> {
        let info = self.known_plugin(&request.plugin.id)?;
        if info.format == PluginFormat::Vst3 {
            self.start_vst3(request, &info)
        } else {
            self.start_clap(request, &info)
        }
    }

    /// Make and start a new CLAP instance in this process.
    fn start_clap(
        &mut self,
        request: &StartRequest<'_>,
        info: &PluginInfo,
    ) -> Result<PluginProcessor, PluginError> {
        let saved = &request.plugin.params;
        let mut instance = self.instantiate(info)?;
        if let Some(state) = &request.plugin.state {
            load_state(&mut instance, state);
        }
        self.note_params(request, read_params(&mut instance));
        give_start_values(&mut instance, request)?;
        let param_ids = (saved.iter())
            .filter_map(|p| ClapId::from_raw(p.id))
            .collect();
        let channels = audio_channels(&mut instance, request.role);
        let config = PluginAudioConfiguration {
            sample_rate: f64::from(request.sample_rate),
            min_frames_count: BLOCK_FRAMES as u32,
            max_frames_count: BLOCK_FRAMES as u32,
        };
        let has_window = clap_gui::has_window(&mut instance);
        let audio = instance
            .activate(|_, _| (), config)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        // A plugin knows its latency only after the activation.
        let latency = clap_latency(&mut instance);
        let (producer, changes) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        let known = KnownValues::new(saved.len());
        let echo = EchoFilter::new(Arc::clone(&known), saved.iter().map(|p| p.max - p.min));
        let runner = ClapRunner::new(audio.into(), param_ids, channels, producer, echo);
        let (mut processor, alive) = self.processor(request, Box::new(runner), latency);
        processor.set_any_thread(crate::builtin::is_builtin(&info.path));
        let plugin = Box::new(ClapPlugin {
            instance,
            changes,
            known,
            window: None,
            age: Age::start(),
        });
        let mut record = Record::new(request, info.format, &processor, alive, plugin);
        record.has_window = has_window;
        self.add(request.owner, record);
        Ok(processor)
    }

    /// Make and start a new VST3 instance in this process.
    fn start_vst3(
        &mut self,
        request: &StartRequest<'_>,
        info: &PluginInfo,
    ) -> Result<PluginProcessor, PluginError> {
        let saved = &request.plugin.params;
        let mut instance = self.instantiate_vst3(info)?;
        if let Some(state) = &request.plugin.state
            && let Err(error) = instance.load_state(state)
        {
            tracing::warn!(%error, "A VST3 plugin did not load its saved state");
        }
        self.note_params(request, instance.params());
        let (producer, changes) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        let known = KnownValues::new(saved.len());
        let (runner, latency) = instance.activate(
            request.sample_rate,
            request.role,
            saved,
            producer,
            Arc::clone(&known),
        )?;
        let sidechain = runner.has_side_input();
        let (processor, alive) = self.processor(request, Box::new(runner), latency);
        let plugin = Box::new(Vst3Plugin {
            instance,
            changes,
            known,
            age: Age::start(),
        });
        let mut record = Record::new(request, info.format, &processor, alive, plugin);
        record.sidechain = sidechain;
        self.add(request.owner, record);
        self.find_vst3_windows();
        Ok(processor)
    }

    /// Give the catalog entry of the plugin `id`.
    pub(super) fn known_plugin(&self, id: &str) -> Result<PluginInfo, PluginError> {
        self.catalog
            .find(id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(id.to_owned()))
    }

    /// Keep the parameter list `fresh` of the plugin for the project, if the project has an
    /// older description of the same parameters.
    fn note_params(&mut self, request: &StartRequest<'_>, fresh: Vec<PluginParam>) {
        let saved = &request.plugin.params;
        if fresh != *saved && keeps_ids(saved, &fresh) {
            self.param_updates.push((request.owner, fresh));
        }
    }

    /// Make the processor of a plugin in this process, and the flag that tells if it lives.
    fn processor(
        &mut self,
        request: &StartRequest<'_>,
        runner: Box<dyn Runner>,
        latency: u32,
    ) -> (PluginProcessor, Arc<AtomicBool>) {
        let alive = Arc::new(AtomicBool::new(true));
        let key = self.new_key();
        let mut processor =
            PluginProcessor::new(key, request.role, runner, latency, Arc::clone(&alive));
        // The values of the project win over the state: automation and MIDI learn change them.
        processor.set_start_params(request.params);
        (processor, alive)
    }

    fn new_key(&mut self) -> u64 {
        let key = self.next_key;
        self.next_key += 1;
        key
    }

    fn add(&mut self, owner: Owner, record: Record) {
        self.records.insert(owner, record);
        self.missing.remove(&owner);
    }

    /// Give the processor for `request`: a stand-in if the instance runs in the
    /// graph now, or a new instance.
    fn provide(&mut self, request: &StartRequest<'_>) -> Option<Started> {
        let (owner, plugin) = (request.owner, request.plugin);
        if let Some(record) = self.records.get(&owner) {
            let same = record.plugin_id == plugin.id
                && record.sample_rate == request.sample_rate
                && record.isolated() == (plugin.isolated && self.host_program.is_some());
            if same && record.has_processor() {
                // The swap moves the running processor into the new graph.
                let mut stand_in = PluginProcessor::stand_in(
                    record.key,
                    request.role,
                    record.latency,
                    record.takes_input,
                );
                stand_in.set_any_thread(!record.isolated() && self.is_builtin(&plugin.id));
                return Some(Started::Local(stand_in));
            }
            self.retire(owner);
        }
        match self.start(request) {
            Ok(processor) => Some(processor),
            Err(error) => {
                let reason = error.to_string();
                let waits = self.scan_running && matches!(error, PluginError::NotFound(_));
                if self.missing.insert(owner, reason.clone()).is_none() && !waits {
                    self.messages
                        .push(format!("Plugin {} does not run: {reason}", plugin.name));
                }
                None
            }
        }
    }

    /// Give the instrument of `owner`, or a stand-in that plays silence.
    fn provide_instrument(
        &mut self,
        owner: Owner,
        plugin: Option<&PluginRef>,
        params: &[f32],
        sample_rate: u32,
    ) -> Box<dyn Instrument> {
        let request = plugin.map(|plugin| StartRequest {
            owner,
            plugin,
            params,
            sample_rate,
            role: Role::Instrument,
        });
        match request.and_then(|request| self.provide(&request)) {
            Some(Started::Local(processor)) => Box::new(processor),
            Some(Started::Remote(processor)) => processor,
            None => Box::new(MissingPlugin),
        }
    }
}

impl PluginProvider for PluginHost {
    fn effect(&mut self, device: &DeviceModel, sample_rate: u32) -> Box<dyn Device> {
        let request = device.plugin.as_ref().map(|plugin| StartRequest {
            owner: Owner::Device(device.id),
            plugin,
            params: &device.params,
            sample_rate,
            role: Role::Effect,
        });
        match request.and_then(|request| self.provide(&request)) {
            Some(Started::Local(processor)) => Box::new(processor),
            Some(Started::Remote(processor)) => processor,
            None => Box::new(MissingPlugin),
        }
    }

    fn instrument(
        &mut self,
        track: TrackId,
        instrument: &InstrumentModel,
        sample_rate: u32,
    ) -> Box<dyn Instrument> {
        self.provide_instrument(
            Owner::Instrument(track),
            instrument.plugin.as_ref(),
            &instrument.params,
            sample_rate,
        )
    }

    fn chain_instrument(
        &mut self,
        id: DeviceId,
        instrument: &ChainInstrument,
        sample_rate: u32,
    ) -> Box<dyn Instrument> {
        self.provide_instrument(
            Owner::Chain(id),
            instrument.plugin.as_ref(),
            &instrument.params,
            sample_rate,
        )
    }
}

/// Give the values of the project to a new CLAP instance that has other values from its state.
///
/// The values of the project win over the state. The plugin gets them
/// before its first block: thus a song starts with its own values, not
/// with a glide from the values of an older state.
fn give_start_values(
    instance: &mut PluginInstance<SounderHost>,
    request: &StartRequest<'_>,
) -> Result<(), PluginError> {
    let params = &request.plugin.params;
    let stale: Vec<(usize, f32)> = params
        .iter()
        .zip(request.params)
        .enumerate()
        .filter(|(_, (param, value))| {
            // Exact: 0.2 as `f64` in a state is not the 0.2 of the project.
            exact_value(instance, param.id) != Some(f64::from(**value))
        })
        .map(|(index, (_, value))| (index, *value))
        .collect();
    match extensions(instance).and_then(|e| e.params) {
        Some(params_ext) if !stale.is_empty() => flush_values(instance, params_ext, params, &stale),
        _ => Ok(()),
    }
}

/// Tell if the parameter list `fresh` of a plugin keeps the IDs of the saved
/// list `old` in the same order. A new version of a plugin can add
/// parameters at the end: the saved values and automation keep their indices.
pub(super) fn keeps_ids(old: &[PluginParam], fresh: &[PluginParam]) -> bool {
    fresh.len() >= old.len() && old.iter().zip(fresh).all(|(a, b)| a.id == b.id)
}
