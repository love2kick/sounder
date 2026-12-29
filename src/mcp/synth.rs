//! The synth tools for agents: `synth_patch_read`, `synth_patch_write`,
//! `mod_route` and `wavetable_make`.
//!
//! An agent reads the full state of a synth as one JSON object and writes
//! any part of the same shape back. The parts:
//!
//! - `params`: each parameter with its name, unit and text value. The write
//!   takes an object `{"Filter 1 cutoff": "800 Hz"}` or the list of the read.
//! - `fx_chain` (Synth v2): the effects in their order, on or off, with
//!   their knobs.
//! - `mods` (each synth with a Mod kit): the Mod kit routes by names
//!   (`"LFO 3"` → `"Filter 1 cutoff"`) and the kit LFOs, envelopes and lanes.
//! - `waves` (Synth v2, Supernova): the user wavetable and the remap curve
//!   of each oscillator (Supernova: one oscillator, its wavetable oscillator).
//! - `fm_routing` (FM6): the routing (an algorithm of the reference or the
//!   matrix of eight operators), the matrix links by operator numbers and
//!   the output levels.
//! - `route` (Synth v2): the links of the voice route by node names and the
//!   drawn filter responses.
//! - `patch` and `patch_params` (Sounder Patch): the patch (modules, cables,
//!   Core code, panel) and the module parameters by names.
//! - `sequencer` (Mono): the note sequencer, the steps of the first note
//!   lane of the Mod kit ([`plugin_parts`]).
//! - `zones` (Workstation): the sample zones ([`plugin_parts`]).
//! - `frame_tables` (MDRC): the wave, pitch, pulse and cutoff tables ([`frame_tables`]).
//!
//! The write reads the whole JSON first and gives each error with its path.
//! Then it applies the parts with the setters of the controller in one undo
//! step (see [`Controller::apply_synth_edit`]).

mod frame_tables;
mod mod_route;
mod moves;
mod plan;
mod plan_mods;
mod plan_route;
mod plan_waves;
mod plugin_parts;
mod read;
mod wavetable;
mod write;

pub use mod_route::mod_route;
pub use moves::{MoveBase, move_base};
pub use read::read;
pub use wavetable::wavetable_make;
pub use write::{variant_edits, write};

use sounder_core::wave::WavePatch;
use sounder_core::zones::ZoneMap;
use sounder_dsp::param::ParamInfo;
use sounder_engine::{InstrumentKind, TrackId};
use sounder_mdrc::FrameTables;
use sounder_model::InstrumentModel;
use sounder_modkit::ModPatch;
use sounder_patch::Patch;

use crate::controller::Controller;
use crate::controller::mods::{ModOwner, SynthKit};
use crate::controller::synth_edit::SynthOwner;
use read::padded;

/// The plugins whose full state the tools read and write.
const SYNTH_PLUGINS: [&str; 6] = [
    sounder_supernova::ID,
    sounder_mono::ID,
    sounder_mdrc::ID,
    sounder_sketch::ID,
    sounder_fm6::ID,
    sounder_workstation::ID,
];

/// A synth as the tools see it.
struct Synth<'a> {
    /// The name for people: `Synth v2`, the plugin name or `Sounder Patch`.
    name: String,
    infos: &'static [ParamInfo],
    /// The parameter values, with the defaults of missing parameters.
    values: Vec<f32>,
    /// The instrument model, or `None` for an effect device.
    instrument: Option<&'a InstrumentModel>,
    /// The Mod kit of the synth and its patch, or `None` without a kit.
    kit: Option<(&'static SynthKit, ModPatch)>,
    /// The patch of a Sounder Patch, or `None`.
    patch: Option<Patch>,
    /// The wavetables and the number of oscillators with a user table, or
    /// `None` for a synth without wavetables.
    waves: Option<(WavePatch, usize)>,
    /// The sample zones of a Workstation, or `None`.
    zones: Option<ZoneMap>,
    /// The frame tables of an MDRC, or `None`.
    frame_tables: Option<FrameTables>,
}

impl Synth<'_> {
    /// Tell if the synth is a Synth v2: it has the effect chain, the
    /// wavetables and the voice route.
    fn is_synth2(&self) -> bool {
        self.instrument
            .is_some_and(|i| i.kind == InstrumentKind::Synth2 && i.plugin.is_none())
    }

    /// Give the value of parameter `index`.
    fn value(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or_default()
    }

    /// Tell if the synth is the plugin FM6: it has the routing part.
    fn is_fm6(&self) -> bool {
        self.is_plugin(sounder_fm6::ID)
    }

    /// Tell if the synth is the plugin Mono: it has the sequencer part.
    fn is_mono(&self) -> bool {
        self.is_plugin(sounder_mono::ID)
    }

    /// Tell if the synth is the plugin with the ID `id`.
    fn is_plugin(&self, id: &str) -> bool {
        self.instrument
            .and_then(|i| i.plugin.as_ref())
            .is_some_and(|p| p.id == id)
    }
}

/// Give the owner of the input: `track` for its instrument, or `device`.
///
/// # Errors
///
/// Gives a message if the input has none or both.
pub fn owner_of(track: Option<u32>, device: Option<u32>) -> Result<SynthOwner, String> {
    match (track, device) {
        (Some(track), None) => Ok(SynthOwner::Track(TrackId(track))),
        (None, Some(device)) => Ok(SynthOwner::Device(sounder_engine::DeviceId(device))),
        _ => Err(
            "Give `track` for the instrument of a track, or `device` for a Sounder Patch effect \
             or a Sounder Patch in a rack chain."
                .into(),
        ),
    }
}

/// Give the synth of `owner`.
fn synth_of(c: &Controller, owner: SynthOwner) -> Result<Synth<'_>, String> {
    match owner {
        SynthOwner::Track(track) => {
            let instrument = c
                .project()
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
            let name = match (&instrument.plugin, instrument.kind) {
                (None, InstrumentKind::Synth2) => "Synth v2".to_owned(),
                (None, InstrumentKind::Patch) => "Sounder Patch".to_owned(),
                (Some(plugin), _) if SYNTH_PLUGINS.contains(&plugin.id.as_str()) => {
                    plugin.name.clone()
                }
                _ => {
                    return Err(format!(
                        "The instrument of track {track} is not a synth of Sounder. The synth tools \
                         read Synth v2, Supernova, Mono, MDRC, Sketch, FM6, Workstation and Sounder Patch. \
                         Use params_read."
                    ));
                }
            };
            let infos = sounder_engine::instrument_model_params(instrument);
            let kit = c
                .mods(ModOwner::Track(track))
                .ok()
                .map(|place| (place.kit, place.mods.into_owned()));
            let patch = (instrument.kind == InstrumentKind::Patch)
                .then(|| c.patch(crate::controller::PatchOwner::Track(track)))
                .transpose()?;
            let owner = ModOwner::Track(track);
            let waves = c
                .waves(owner)
                .ok()
                .map(std::borrow::Cow::into_owned)
                .zip(c.wave_oscillators(owner).ok());
            Ok(Synth {
                name,
                infos,
                values: padded(infos, &instrument.params),
                instrument: Some(instrument),
                kit,
                patch,
                waves,
                zones: c.zones(owner).ok(),
                frame_tables: c.frame_tables(owner).ok(),
            })
        }
        SynthOwner::Device(id) => {
            // An effect, or the instrument of a rack chain: both have a device ID.
            let patch = c.patch(crate::controller::PatchOwner::Device(id))?;
            let infos = c.device_param_list(id).unwrap_or_default();
            Ok(Synth {
                name: "Sounder Patch".to_owned(),
                infos,
                values: padded(infos, c.device_param_values(id).unwrap_or_default()),
                instrument: None,
                kit: None,
                patch: Some(patch),
                waves: None,
                zones: None,
                frame_tables: None,
            })
        }
    }
}

#[cfg(test)]
mod chain_tests;

#[cfg(test)]
mod frame_tables_tests;

#[cfg(test)]
mod tests;
