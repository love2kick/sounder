//! The parts of the synths: the Mod kit, wavetables, the voice route, the frame tables, the effect chain and the patch.

use sounder_engine::TrackId;

use super::frame_table::{FrameTableCommand, parse_frame_table, run_frame_table};
use super::modulation::{ModCommand, parse_mod, run_mod};
use super::patch::{PatchCommand, parse_patch};
use super::patch_run::run_patch;
use super::route::{RouteCommand, parse_route, run_route};
use super::synth_fx::{SynthFxCommand, parse_synthfx, run_synth_fx};
use super::wavetable::{WavetableCommand, parse_wavetable, run_wavetable};
use super::{Access, Line, Subject};
use crate::controller::Controller;

/// A command of a part of a synth.
#[derive(Debug, Clone, PartialEq)]
pub enum SynthCommand {
    /// Show or change the Mod kit routes of the instrument of a track.
    Mod(TrackId, ModCommand),
    /// Show or change the user wavetables of the Synth v2 of a track.
    Wavetable(TrackId, WavetableCommand),
    /// Show or change the voice route of the Synth v2 of a track.
    Route(TrackId, RouteCommand),
    /// Show or change the frame tables of the MDRC of a track.
    FrameTable(TrackId, FrameTableCommand),
    /// Show or change the effect chain of the Synth v2 of a track.
    SynthFx(TrackId, SynthFxCommand),
    /// Show or change the patch of a Sounder Patch instrument or effect.
    Patch(crate::controller::PatchOwner, PatchCommand),
}

impl Subject for SynthCommand {
    const WORDS: &'static [&'static str] = &[
        "mod",
        "wavetable",
        "route",
        "frametable",
        "synthfx",
        "patch",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        let rest = line.rest();
        match line.name {
            "mod" => parse_mod(rest),
            "wavetable" => parse_wavetable(rest),
            "route" => parse_route(rest),
            "frametable" => parse_frame_table(rest),
            "synthfx" => parse_synthfx(rest),
            "patch" => parse_patch(rest),
            _ => return Ok(None),
        }
        .map(Some)
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Mod(track, command) => run_mod(controller, track, command),
            Self::Wavetable(track, command) => run_wavetable(controller, track, command),
            Self::Route(track, command) => run_route(controller, track, command),
            Self::FrameTable(track, command) => run_frame_table(controller, track, command),
            Self::SynthFx(track, command) => run_synth_fx(controller, track, command),
            Self::Patch(owner, command) => run_patch(controller, owner, command),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Wavetable(_, command) => command.access(),
            Self::Patch(_, command) => command.access(),
            Self::Mod(..) | Self::Route(..) | Self::FrameTable(..) | Self::SynthFx(..) => {
                Access::Free
            }
        }
    }
}
