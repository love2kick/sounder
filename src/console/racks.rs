//! Racks: chains, zones and macros.

use std::path::PathBuf;

use sounder_engine::{DeviceId, DeviceKind, InstrumentKind, TrackId};
use sounder_model::RackOwner;

use super::args::{
    parse_chain, parse_device, parse_instrument, parse_kind, parse_number, parse_param_index,
    parse_rack, parse_track,
};
use super::{Access, Line, Subject};
use crate::controller::{ChainChange, Controller, DeviceChoice};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Racks (RACK is a rack device, for example `d3`, or a track with an instrument rack, for example `4`):
  rack <RACK>         Show the chains, the zones, the devices and the macro mappings of a rack.
  addchain <RACK>     Add a chain to a rack. A chain of an instrument rack gets a synth.
  removechain <RACK> <CHAIN>  Remove a chain (from 1) with its devices.
  chainfx <RACK> <CHAIN> <KIND>  Add a device at the end of a chain.
  chaininst <TRACK> <CHAIN> synth|classic|patch|sampler|none|<PLUGIN>  Set the instrument of a chain of an instrument rack. PLUGIN is a plugin ID from `plugins`.
  chainsample <TRACK> <CHAIN> <PATH>  Load an audio file into the sampler of a chain.
  chainzone <RACK> <CHAIN> keys|vel|sel <LOW> <HIGH>  Set a zone of a chain (0 to 127).
  chainvol <RACK> <CHAIN> <DB>  Set the volume of a chain.
  macro <RACK> <M> <DEVICE> <N>  Connect macro M (1 to 8) to parameter N of a device in the rack.
  group <DEVICE>      Put a device into a new rack at its place.
";

/// A command of the racks.
#[derive(Debug, Clone, PartialEq)]
pub enum RackCommand {
    /// Show the chains of a rack.
    Rack(RackOwner),
    /// Add a chain to a rack.
    AddChain(RackOwner),
    /// Remove a chain (index from 0) of a rack.
    RemoveChain(RackOwner, usize),
    /// Add a device at the end of a chain (index from 0) of a rack.
    ChainFx(RackOwner, usize, DeviceKind),
    /// Set the built-in instrument of a chain (index from 0) of the instrument rack of a track.
    ChainInstrument(TrackId, usize, Option<InstrumentKind>),
    /// Put an instrument plugin (plugin ID) into a chain of the instrument rack of a track.
    ChainPlugin(TrackId, usize, String),
    /// Load an audio file into the sampler of a chain of the instrument rack of a track.
    ChainSample(TrackId, usize, PathBuf),
    /// Change a zone or the volume of a chain (index from 0) of a rack.
    ChainSet(RackOwner, usize, ChainChange),
    /// Connect a macro (from 0) of a rack to a device parameter.
    Macro(RackOwner, usize, DeviceId, usize),
    /// Put a device into a new rack.
    Group(DeviceId),
}

impl Subject for RackCommand {
    const WORDS: &'static [&'static str] = &[
        "rack",
        "addchain",
        "removechain",
        "chainfx",
        "chaininst",
        "chainsample",
        "chainzone",
        "chainvol",
        "macro",
        "group",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("rack", [rack]) => Self::Rack(parse_rack(rack)?),
            ("addchain", [rack]) => Self::AddChain(parse_rack(rack)?),
            ("removechain", [rack, chain]) => {
                Self::RemoveChain(parse_rack(rack)?, parse_chain(chain)?)
            }
            ("chainfx", [rack, chain, kind]) => {
                Self::ChainFx(parse_rack(rack)?, parse_chain(chain)?, parse_kind(kind)?)
            }
            ("chaininst", [track, chain, kind]) => {
                let (track, chain) = (parse_track(track)?, parse_chain(chain)?);
                match parse_instrument(kind) {
                    Ok(kind) => Self::ChainInstrument(track, chain, kind),
                    Err(_) if kind.contains('.') => {
                        Self::ChainPlugin(track, chain, (*kind).to_owned())
                    }
                    Err(error) => return Err(error),
                }
            }
            ("chainsample", [track, chain, path]) => {
                Self::ChainSample(parse_track(track)?, parse_chain(chain)?, path.into())
            }
            ("chainzone", [rack, chain, which, low, high]) => {
                let zone = sounder_model::Zone {
                    low: parse_number(low)?,
                    high: parse_number(high)?,
                };
                if zone.low > 127 || zone.high > 127 {
                    return Err("Zone values are 0 to 127.".into());
                }
                let change = match *which {
                    "keys" => ChainChange::Keys(zone),
                    "vel" => ChainChange::Velocities(zone),
                    "sel" => ChainChange::Selector(zone),
                    _ => return Err(format!("Type keys, vel or sel, not `{which}`.")),
                };
                Self::ChainSet(parse_rack(rack)?, parse_chain(chain)?, change)
            }
            ("chainvol", [rack, chain, db]) => Self::ChainSet(
                parse_rack(rack)?,
                parse_chain(chain)?,
                ChainChange::Volume(parse_number(db)?),
            ),
            ("macro", [rack, index, device, param]) => {
                let index: usize = parse_number(index)?;
                if !(1..=8).contains(&index) {
                    return Err("Macro numbers are 1 to 8.".into());
                }
                Self::Macro(
                    parse_rack(rack)?,
                    index - 1,
                    parse_device(device)?,
                    parse_param_index(param)?,
                )
            }
            ("group", [device]) => Self::Group(parse_device(device)?),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Rack(owner) => views::print_rack(controller.project(), owner),
            Self::AddChain(owner) => controller
                .add_rack_chain(owner)
                .map(|index| say!("Chain {} added.", index + 1)),
            Self::RemoveChain(owner, index) => controller.remove_rack_chain(owner, index),
            Self::ChainFx(owner, chain, kind) => add_chain_device(controller, owner, chain, kind),
            Self::ChainSet(owner, chain, change) => {
                controller.change_rack_chain(owner, chain, change)
            }
            Self::ChainInstrument(track, chain, kind) => {
                controller.set_chain_instrument(track, chain, kind)
            }
            Self::ChainPlugin(track, chain, plugin) => {
                controller.set_chain_plugin(track, chain, &plugin)
            }
            Self::ChainSample(track, chain, path) => {
                controller.load_chain_sample(track, chain, path)
            }
            Self::Macro(owner, index, device, param) => {
                map_macro(controller, owner, index, device, param)
            }
            Self::Group(id) => controller
                .group_into_rack(id)
                .map(|rack| say!("Rack {rack} holds {id}.")),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::ChainSample(_, _, path) => Access::Paths(vec![path]),
            Self::Rack(_)
            | Self::AddChain(_)
            | Self::RemoveChain(..)
            | Self::ChainFx(..)
            | Self::ChainInstrument(..)
            | Self::ChainPlugin(..)
            | Self::ChainSet(..)
            | Self::Macro(..)
            | Self::Group(_) => Access::Free,
        }
    }
}

/// Add a device to a chain of a rack.
fn add_chain_device(
    controller: &mut Controller,
    owner: RackOwner,
    chain: usize,
    kind: DeviceKind,
) -> Result<(), String> {
    controller
        .insert_chain_device(
            sounder_model::Project::rack_chain(owner, chain),
            None,
            &DeviceChoice::Builtin(kind),
        )
        .map(|id| {
            say!(
                "Device {id}: {} in chain {}.",
                controller.device_label(id),
                chain + 1
            )
        })
}

/// Connect a macro of a rack to a device parameter.
fn map_macro(
    controller: &mut Controller,
    owner: RackOwner,
    index: usize,
    device: DeviceId,
    param: usize,
) -> Result<(), String> {
    controller
        .map_macro(
            owner,
            index,
            sounder_model::MacroTarget::Device(device, param),
        )
        .map(|()| {
            say!(
                "Macro {} controls parameter {} of {device}.",
                index + 1,
                param + 1
            )
        })
}
