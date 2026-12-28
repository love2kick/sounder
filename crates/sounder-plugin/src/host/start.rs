//! The start of a plugin: its library, its instance and its processor for the render graph.

use std::ffi::CString;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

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
use super::record::{Backend, Record, Started};
use super::{Owner, PluginHost};
use crate::catalog::PluginInfo;
use crate::clap_gui;
use crate::clap_runner::ClapRunner;
use crate::isolation::{Remote, StartPlugin};
use crate::processor::{BLOCK_FRAMES, EchoFilter, KnownValues, PluginProcessor, Role};
use crate::run_loop::RunLoop;
use crate::vst3::{self, Vst3Instance};
use crate::{PluginError, load_entry};

/// The number of parameter changes from one plugin that wait for the UI thread.
const CHANGE_QUEUE_CAPACITY: usize = 1024;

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

    /// Make and start a new instance of `plugin` with the values `params`:
    /// in a plugin process if the plugin is isolated, else in this process.
    fn start(
        &mut self,
        owner: Owner,
        plugin: &PluginRef,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Result<Started, PluginError> {
        let Some(program) = self.host_program.clone().filter(|_| plugin.isolated) else {
            return self
                .start_local(owner, plugin, params, sample_rate, role)
                .map(Started::Local);
        };
        let info = self
            .catalog
            .find(&plugin.id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin.id.clone()))?;
        let key = self.next_key;
        self.next_key += 1;
        let format = info.format;
        let mut start = Remote::start(
            &program,
            key,
            self.lag,
            StartPlugin {
                info,
                plugin: plugin.clone(),
                params: params.to_vec(),
                sample_rate,
                instrument: role == Role::Instrument,
            },
        )?;
        if let Some(params) = start.params.take() {
            self.param_updates.push((owner, params));
        }
        let alive = Arc::new(AtomicBool::new(true));
        start.processor.set_alive(Arc::clone(&alive));
        self.records.insert(
            owner,
            Record {
                key,
                plugin_id: plugin.id.clone(),
                format,
                sample_rate,
                latency: start.processor.latency(),
                backend: Backend::Remote(Box::new(start.remote)),
                params: plugin.params.clone(),
                alive,
                has_window: start.window,
                sidechain: false,
                takes_input: start.processor.takes_audio_input(),
                base: None,
            },
        );
        self.missing.remove(&owner);
        self.find_vst3_windows();
        Ok(Started::Remote(start.processor))
    }

    /// Make and start a new instance of `plugin` in this process, with the values `params`.
    pub(crate) fn start_local(
        &mut self,
        owner: Owner,
        plugin: &PluginRef,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Result<PluginProcessor, PluginError> {
        let info = self
            .catalog
            .find(&plugin.id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin.id.clone()))?;
        if info.format == PluginFormat::Vst3 {
            return self.start_vst3(owner, &info, plugin, params, sample_rate, role);
        }
        let mut instance = self.instantiate(&info)?;
        if let Some(state) = &plugin.state {
            load_state(&mut instance, state);
        }
        let fresh = read_params(&mut instance);
        if fresh != plugin.params && keeps_ids(&plugin.params, &fresh) {
            self.param_updates.push((owner, fresh));
        }
        // The values of the project win over the state. The plugin gets them
        // before its first block: thus a song starts with its own values, not
        // with a glide from the values of an older state.
        let stale: Vec<(usize, f32)> = plugin
            .params
            .iter()
            .zip(params)
            .enumerate()
            .filter(|(_, (param, value))| {
                // Exact: 0.2 as `f64` in a state is not the 0.2 of the project.
                exact_value(&mut instance, param.id) != Some(f64::from(**value))
            })
            .map(|(index, (_, value))| (index, *value))
            .collect();
        if let Some(params_ext) = extensions(&instance).and_then(|e| e.params)
            && !stale.is_empty()
        {
            flush_values(&mut instance, params_ext, &plugin.params, &stale)?;
        }
        let param_ids: Vec<ClapId> = plugin
            .params
            .iter()
            .filter_map(|p| ClapId::from_raw(p.id))
            .collect();
        let channels = audio_channels(&mut instance, role);
        let config = PluginAudioConfiguration {
            sample_rate: f64::from(sample_rate),
            min_frames_count: BLOCK_FRAMES as u32,
            max_frames_count: BLOCK_FRAMES as u32,
        };
        let has_window = clap_gui::has_window(&mut instance);
        let processor = instance
            .activate(|_, _| (), config)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        // A plugin knows its latency only after the activation.
        let plugin_latency = clap_latency(&mut instance);
        let (producer, consumer) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        let known = KnownValues::new(plugin.params.len());
        let echo = EchoFilter::new(
            Arc::clone(&known),
            plugin.params.iter().map(|p| p.max - p.min),
        );
        let alive = Arc::new(AtomicBool::new(true));
        let key = self.next_key;
        self.next_key += 1;
        let mut processor = PluginProcessor::new(
            key,
            role,
            Box::new(ClapRunner::new(
                processor.into(),
                param_ids,
                channels,
                producer,
                echo,
            )),
            plugin_latency,
            Arc::clone(&alive),
        );
        processor.set_start_params(params);
        processor.set_any_thread(crate::builtin::is_builtin(&info.path));
        self.records.insert(
            owner,
            Record {
                key,
                plugin_id: plugin.id.clone(),
                format: info.format,
                sample_rate,
                latency: processor.latency(),
                backend: Backend::Local {
                    instance,
                    changes: consumer,
                    known,
                    window: None,
                    started: Instant::now(),
                },
                params: plugin.params.clone(),
                alive,
                has_window,
                sidechain: false,
                takes_input: processor.takes_audio_input(),
                base: None,
            },
        );
        self.missing.remove(&owner);
        Ok(processor)
    }

    /// Make and start a new VST3 instance of `plugin` in this process, with the values `params`.
    fn start_vst3(
        &mut self,
        owner: Owner,
        info: &PluginInfo,
        plugin: &PluginRef,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Result<PluginProcessor, PluginError> {
        let mut instance = Box::new(self.instantiate_vst3(info)?);
        if let Some(state) = &plugin.state
            && let Err(error) = instance.load_state(state)
        {
            tracing::warn!(%error, "A VST3 plugin did not load its saved state");
        }
        let fresh = instance.params();
        if fresh != plugin.params && keeps_ids(&plugin.params, &fresh) {
            self.param_updates.push((owner, fresh));
        }
        let (producer, consumer) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        let known = KnownValues::new(plugin.params.len());
        let (runner, plugin_latency) = instance.activate(
            sample_rate,
            role,
            &plugin.params,
            producer,
            Arc::clone(&known),
        )?;
        let sidechain = runner.has_side_input();
        let alive = Arc::new(AtomicBool::new(true));
        let key = self.next_key;
        self.next_key += 1;
        let mut processor = PluginProcessor::new(
            key,
            role,
            Box::new(runner),
            plugin_latency,
            Arc::clone(&alive),
        );
        // The values of the project win over the state: automation and MIDI learn change them.
        processor.set_start_params(params);
        self.records.insert(
            owner,
            Record {
                key,
                plugin_id: plugin.id.clone(),
                format: info.format,
                sample_rate,
                latency: processor.latency(),
                backend: Backend::Vst3 {
                    instance,
                    changes: consumer,
                    known,
                    started: Instant::now(),
                },
                params: plugin.params.clone(),
                alive,
                has_window: false,
                sidechain,
                takes_input: processor.takes_audio_input(),
                base: None,
            },
        );
        self.missing.remove(&owner);
        self.find_vst3_windows();
        Ok(processor)
    }

    /// Give the processor of `owner`: a stand-in if the instance runs in the
    /// graph now, or a new instance.
    fn provide(
        &mut self,
        owner: Owner,
        plugin: Option<&PluginRef>,
        params: &[f32],
        sample_rate: u32,
        role: Role,
    ) -> Option<Started> {
        let plugin = plugin?;
        if let Some(record) = self.records.get(&owner) {
            let same = record.plugin_id == plugin.id
                && record.sample_rate == sample_rate
                && record.isolated() == (plugin.isolated && self.host_program.is_some());
            if same && record.alive.load(Ordering::Acquire) {
                // The swap moves the running processor into the new graph.
                let mut stand_in =
                    PluginProcessor::stand_in(record.key, role, record.latency, record.takes_input);
                stand_in.set_any_thread(
                    matches!(record.backend, Backend::Local { .. }) && self.is_builtin(&plugin.id),
                );
                return Some(Started::Local(stand_in));
            }
            self.retire(owner);
        }
        match self.start(owner, plugin, params, sample_rate, role) {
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
}

impl PluginProvider for PluginHost {
    fn effect(&mut self, device: &DeviceModel, sample_rate: u32) -> Box<dyn Device> {
        match self.provide(
            Owner::Device(device.id),
            device.plugin.as_ref(),
            &device.params,
            sample_rate,
            Role::Effect,
        ) {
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
        match self.provide(
            Owner::Instrument(track),
            instrument.plugin.as_ref(),
            &instrument.params,
            sample_rate,
            Role::Instrument,
        ) {
            Some(Started::Local(processor)) => Box::new(processor),
            Some(Started::Remote(processor)) => processor,
            None => Box::new(MissingPlugin),
        }
    }

    fn chain_instrument(
        &mut self,
        id: DeviceId,
        instrument: &ChainInstrument,
        sample_rate: u32,
    ) -> Box<dyn Instrument> {
        match self.provide(
            Owner::Chain(id),
            instrument.plugin.as_ref(),
            &instrument.params,
            sample_rate,
            Role::Instrument,
        ) {
            Some(Started::Local(processor)) => Box::new(processor),
            Some(Started::Remote(processor)) => processor,
            None => Box::new(MissingPlugin),
        }
    }
}

/// Tell if the parameter list `fresh` of a plugin keeps the IDs of the saved
/// list `old` in the same order. A new version of a plugin can add
/// parameters at the end: the saved values and automation keep their indices.
pub(super) fn keeps_ids(old: &[PluginParam], fresh: &[PluginParam]) -> bool {
    fresh.len() >= old.len() && old.iter().zip(fresh).all(|(a, b)| a.id == b.id)
}
