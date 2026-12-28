//! The parts of the synths: the Mod kit, wavetables, the voice route, the effect chain and the patch.

use sounder_engine::TrackId;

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
    /// Show or change the effect chain of the Synth v2 of a track.
    SynthFx(TrackId, SynthFxCommand),
    /// Show or change the patch of a Sounder Patch instrument or effect.
    Patch(crate::controller::PatchOwner, PatchCommand),
}

impl Subject for SynthCommand {
    const WORDS: &'static [&'static str] = &["mod", "wavetable", "route", "synthfx", "patch"];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        // The name stands before one space: `quoted_words` reads the rest of the line.
        let command = match line.name {
            "mod" => line.after("mod").map(parse_mod),
            "wavetable" => line.after("wavetable").map(parse_wavetable),
            "route" => line.after("route").map(parse_route),
            "synthfx" => line.after("synthfx").map(parse_synthfx),
            "patch" => line.after("patch").map(parse_patch),
            _ => return Ok(None),
        };
        command.ok_or_else(|| line.unknown())?.map(Some)
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Mod(track, command) => run_mod(controller, track, command),
            Self::Wavetable(track, command) => run_wavetable(controller, track, command),
            Self::Route(track, command) => run_route(controller, track, command),
            Self::SynthFx(track, command) => run_synth_fx(controller, track, command),
            Self::Patch(owner, command) => run_patch(controller, owner, command),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Wavetable(_, command) => command.access(),
            Self::Patch(_, command) => command.access(),
            Self::Mod(..) | Self::Route(..) | Self::SynthFx(..) => Access::Free,
        }
    }
}
