//! The instrument of a MIDI track, its samples and its zones.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sounder_core::buffer::AudioBuffer;
use sounder_core::warp::WarpMode;

use crate::device::DeviceModel;
use crate::plugin::PluginRef;
use crate::rack::RackModel;

/// The number of pads of the drum machine.
pub const DRUM_PADS: usize = 16;

/// The kind of instrument on a MIDI track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstrumentKind {
    /// The first built-in synth: "Synth (classic)" for people. Old projects keep it.
    Synth,
    /// The built-in synth version 2 (`sounder_dsp::synth2`): "Synth" for people.
    Synth2,
    /// The built-in sampler.
    Sampler,
    /// The built-in drum machine.
    Drums,
    /// An external plugin. [`InstrumentModel::plugin`] names it.
    Plugin,
    /// A rack of parallel instrument chains. [`InstrumentModel::rack`] has the chains.
    Rack,
    /// A hardware synth: the notes go out through the MIDI output of the
    /// track, the sound comes back on two channels of the audio input.
    External,
    /// A modular patch: the user builds the instrument from modules.
    /// [`InstrumentModel::patch`] has the patch.
    Patch,
}

impl InstrumentKind {
    /// All built-in kinds, in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::Synth2,
        Self::Patch,
        Self::Sampler,
        Self::Drums,
        Self::Rack,
        Self::External,
        Self::Synth,
    ];

    /// The built-in kinds that a chain of an instrument rack can have, in the order of the menu.
    pub const CHAIN: [Self; 4] = [Self::Synth2, Self::Patch, Self::Synth, Self::Sampler];

    /// The lower-case name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Synth => "synth",
            Self::Synth2 => "synth2",
            Self::Sampler => "sampler",
            Self::Drums => "drums",
            Self::Plugin => "plugin",
            Self::Rack => "instrumentrack",
            Self::External => "external",
            Self::Patch => "patch",
        }
    }

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Synth => "Synth (classic)",
            Self::Synth2 => "Synth",
            Self::Sampler => "Sampler",
            Self::Drums => "Drum machine",
            Self::Plugin => "Plugin",
            Self::Rack => "Instrument rack",
            Self::External => "External instrument",
            Self::Patch => "Sounder Patch",
        }
    }

    /// Read a lower-case name (see [`InstrumentKind::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.label() == text)
    }
}

/// One zone of a sampler: a sample, the keys and the velocities that play it.
///
/// A sampler without zones plays sample 0 on all keys. With zones, a note
/// plays the first zone that has its key and its velocity. Zones with the
/// same keys, the same velocities and the same `group` above 0 take turns
/// (round robin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SampleZone {
    /// The index of the sample in [`InstrumentModel::samples`].
    pub sample: usize,
    /// The lowest and the highest key, from 0 to 127.
    pub keys: (u8, u8),
    /// The key that plays the sample at its original speed.
    pub root: u8,
    /// The lowest and the highest velocity, from 1 to 127.
    pub velocities: (u8, u8),
    /// The round-robin group: 0 for none.
    #[serde(default)]
    pub group: u8,
}

impl SampleZone {
    /// Tell if the zone plays a note with this key and velocity.
    pub fn plays(&self, key: u8, velocity: u8) -> bool {
        (self.keys.0..=self.keys.1).contains(&key)
            && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }
}

/// A sample of a sampler or of a drum machine pad.
#[derive(Debug, Clone)]
pub struct SamplerSample {
    /// The audio. Its sample rate is the engine rate of the import.
    pub buffer: Arc<AudioBuffer>,
    /// The source audio file, or `None`.
    pub file: Option<PathBuf>,
    /// The warp of a sampler sample: the sample follows the project tempo
    /// ("Loop follows the tempo"), or `None`.
    pub warp: Option<SampleWarp>,
    /// The warp render for the current tempo, or `None` while it is not
    /// ready. The project file does not keep it.
    pub render: Option<SampleRender>,
}

impl SamplerSample {
    /// Make a sample without warp.
    pub fn new(buffer: Arc<AudioBuffer>, file: Option<PathBuf>) -> Self {
        Self {
            buffer,
            file,
            warp: None,
            render: None,
        }
    }

    /// Give the audio that the sampler plays: the warp render if it is
    /// ready, else the sample.
    pub fn playback(&self) -> &Arc<AudioBuffer> {
        match (&self.warp, &self.render) {
            (Some(_), Some(render)) => &render.buffer,
            _ => &self.buffer,
        }
    }
}

/// The warp of a sampler sample: its original tempo and the algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SampleWarp {
    /// The original tempo of the sample in BPM.
    pub tempo: f64,
    /// The algorithm of the warp render.
    #[serde(default)]
    pub mode: WarpMode,
}

/// The warp render of a sampler sample.
#[derive(Debug, Clone)]
pub struct SampleRender {
    /// The project tempo of the render in BPM.
    pub tempo: f64,
    /// The warp of the render.
    pub warp: SampleWarp,
    /// The rendered audio. Its sample rate is the sample rate of the sample.
    pub buffer: Arc<AudioBuffer>,
}

impl SampleRender {
    /// Tell if the render fits the warp `warp` at the project tempo `tempo`.
    pub fn fits(&self, warp: &SampleWarp, tempo: f64) -> bool {
        self.warp == *warp && (self.tempo - tempo).abs() < 1e-9
    }
}

/// The instrument of a MIDI track.
#[derive(Debug, Clone)]
pub struct InstrumentModel {
    /// The kind of instrument.
    pub kind: InstrumentKind,
    /// The parameter values, in the index order of the instrument.
    pub params: Vec<f32>,
    /// The samples: one for a sampler, one for each pad of a drum machine.
    /// An entry is `None` for no sample. The list can be shorter than the
    /// number of pads: the missing entries have no sample.
    pub samples: Vec<Option<SamplerSample>>,
    /// The external plugin of an [`InstrumentKind::Plugin`] instrument, or `None`.
    pub plugin: Option<PluginRef>,
    /// The chains of an [`InstrumentKind::Rack`] instrument, or `None`.
    pub rack: Option<Box<RackModel>>,
    /// The effect chain of each drum machine pad. The list can be shorter
    /// than the number of pads: the missing pads have no chain.
    pub pad_chains: Vec<Vec<DeviceModel>>,
    /// The zones of a sampler (see [`SampleZone`]). Empty: sample 0 on all keys.
    pub zones: Vec<SampleZone>,
    /// The routes and the modulators of the Mod kit (Synth v2). Empty for
    /// the other kinds.
    pub mods: sounder_modkit::ModPatch,
    /// The user wavetables and the remap curves of the oscillators (Synth
    /// v2). Empty for the other kinds.
    pub waves: sounder_core::wave::WavePatch,
    /// The voice route and the drawn filter responses (Synth v2). Empty for
    /// the other kinds and for the fixed flow.
    pub route: sounder_core::route::RoutePatch,
    /// The modules and cables of a Sounder Patch instrument, or `None` for
    /// the other kinds (a patch instrument without one plays the default patch).
    pub patch: Option<Box<sounder_patch::Patch>>,
    /// The A/B compare: the state that does not play now, or `None` before its first use.
    pub compare: Option<crate::compare::Compare>,
}

impl InstrumentModel {
    /// Give the sample with this index (the pad of a drum machine), or `None`.
    pub fn sample(&self, index: usize) -> Option<&SamplerSample> {
        self.samples.get(index).and_then(Option::as_ref)
    }

    /// Set the sample with this index. The list grows if necessary.
    pub fn set_sample(&mut self, index: usize, sample: Option<SamplerSample>) {
        if self.samples.len() <= index {
            self.samples.resize(index + 1, None);
        }
        self.samples[index] = sample;
    }

    /// The effect chain of drum pad `pad`, or an empty list.
    pub fn pad_chain(&self, pad: usize) -> &[DeviceModel] {
        self.pad_chains.get(pad).map_or(&[], Vec::as_slice)
    }

    /// The effect chain of drum pad `pad`, for a change. The list grows if necessary.
    pub fn pad_chain_mut(&mut self, pad: usize) -> &mut Vec<DeviceModel> {
        if self.pad_chains.len() <= pad {
            self.pad_chains.resize_with(pad + 1, Vec::new);
        }
        &mut self.pad_chains[pad]
    }

    /// The device lists of the instrument: the chains of a rack and the pad chains.
    pub fn device_lists(&self) -> impl Iterator<Item = &Vec<DeviceModel>> {
        let rack = self
            .rack
            .iter()
            .flat_map(|r| r.chains.iter().map(|c| &c.devices));
        rack.chain(&self.pad_chains)
    }

    /// The device lists of the instrument, for a change.
    pub fn device_lists_mut(&mut self) -> impl Iterator<Item = &mut Vec<DeviceModel>> {
        let rack = self
            .rack
            .iter_mut()
            .flat_map(|r| r.chains.iter_mut().map(|c| &mut c.devices));
        rack.chain(&mut self.pad_chains)
    }

    /// The name for people: the plugin name or the kind name.
    pub fn name(&self) -> &str {
        match &self.plugin {
            Some(plugin) => &plugin.name,
            None => self.kind.name(),
        }
    }
}
