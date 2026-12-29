//! The panel of a Sounder Patch in a chain of an instrument rack.
//!
//! It has what the instrument box of a track has: the presets with the A/B
//! compare, the output meter, the hot-swap and the editor of the patch. The
//! knobs also take the macros of the rack.

use eframe::egui::Ui;
use sounder_engine::{DeviceId, instrument_params};
use sounder_model::{ChainInstrument, InstrumentKind, RackOwner};
use sounder_plugin::Owner;

use super::actions::{Action, DeviceAction};
use super::params::{MacroSource, ParamTarget};
use super::synth_header::SynthHeader;
use super::{browser, devices, patch_editor};
use crate::controller::{Controller, LearnTarget, PatchOwner, Place};

/// Give the macros that a knob of the Sounder Patch `id` in a chain takes: the
/// rack and the chain. `None` for a patch that is not in a chain.
pub fn mapping(controller: &Controller, id: DeviceId) -> Option<(RackOwner, MacroSource)> {
    controller.project().chain_patch(id)?;
    let (track, chain) = controller.project().chain_instrument_place(id)?;
    Some((
        RackOwner::Instrument(track),
        MacroSource::ChainInstrument(chain),
    ))
}

/// Show the output meter and the hot-swap of the chain patch `id` in the title row.
pub fn title_row(ui: &mut Ui, controller: &Controller, id: DeviceId, actions: &mut Vec<Action>) {
    let place = Place::Replace(Owner::Chain(id));
    let sample = controller.sample_place(place).is_some();
    let name = InstrumentKind::Patch.name();
    browser::hot_swap_button(ui, place, name, sample, actions);
    let status = controller.device_status(id);
    devices::output_meter(
        ui,
        status.map_or(0.0, |s| s.peak),
        status.map_or(0.0, |s| s.load),
    );
}

/// Show the presets and the editor of the Sounder Patch `instrument` of a
/// chain. `favorites` are the favourite browser items of the settings.
///
/// The project gives each chain patch an ID: without one there is nothing to show.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    instrument: &ChainInstrument,
    favorites: &[String],
    actions: &mut Vec<Action>,
) {
    let Some(id) = instrument.id else {
        return;
    };
    let header = SynthHeader {
        owner: Owner::Chain(id),
        infos: instrument_params(instrument.kind),
        values: &instrument.params,
        favorites,
        compact: false,
        has_large: false,
    };
    header.show(ui, controller, actions);
    let target = ParamTarget {
        learn: |index| Some(LearnTarget::Device(id, index)),
        action: |index, value| Action::Device(DeviceAction::Param(id, index, value)),
        favorites_of: None,
        favorites: Vec::new(),
        mapping: mapping(controller, id),
    };
    patch_editor::device(
        ui,
        controller,
        PatchOwner::Device(id),
        &instrument.params,
        &target,
        false,
        actions,
    );
}
