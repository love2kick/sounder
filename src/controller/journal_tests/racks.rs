//! Edits of the racks: chains, chain instruments and macros.

use sounder_model::{ChainRef, DeviceKind, InstrumentKind, MacroTarget, RackOwner, Zone};

use super::Journal;
use super::test_song::Parts;
use crate::controller::{ChainChange, DeviceChoice};

pub(super) fn edits(j: &mut Journal, p: &Parts) {
    let instrument = RackOwner::Instrument(p.rack);
    let effect = RackOwner::Device(p.effect_rack);
    let chain = ChainRef::InstrumentRack(p.rack, 0);
    j.edit("insert_chain_device", |c| {
        let delay = DeviceChoice::Builtin(DeviceKind::Delay);
        c.insert_chain_device(chain, None, &delay)
    });
    j.edit("group_into_rack", |c| c.group_into_rack(p.eq));
    j.edit("add_rack_chain", |c| c.add_rack_chain(effect));
    j.edit("remove_rack_chain", |c| c.remove_rack_chain(instrument, 1));
    j.edit("remove_rack_chain, gone", |c| {
        c.remove_rack_chain(instrument, 9)
    });
    let keys = Zone { low: 36, high: 60 };
    for (name, change) in [
        ("name", ChainChange::Name("Low".into())),
        ("volume", ChainChange::Volume(0.5)),
        ("pan", ChainChange::Pan(0.5)),
        ("mute", ChainChange::Mute(true)),
        ("solo", ChainChange::Solo(true)),
        ("keys", ChainChange::Keys(keys)),
    ] {
        j.edit(&format!("change_rack_chain, {name}"), |c| {
            c.change_rack_chain(instrument, 0, change)
        });
    }
    j.edit("change_rack_chain, one drag", |c| {
        [0.5, 0.6].map(|volume| c.change_rack_chain(instrument, 0, ChainChange::Volume(volume)))
    });
    j.edit("change_rack_chain, gone", |c| {
        c.change_rack_chain(instrument, 9, ChainChange::Mute(true))
    });
    j.edit("set_chain_instrument", |c| {
        c.set_chain_instrument(p.rack, 0, Some(InstrumentKind::Sampler))
    });
    j.edit("set_chain_instrument, wrong kind", |c| {
        c.set_chain_instrument(p.rack, 0, Some(InstrumentKind::Drums))
    });
    j.edit("set_chain_plugin", |c| {
        c.set_chain_plugin(p.rack, 0, sounder_mono::ID)
    });
    j.edit("set_chain_instrument_param", |c| {
        c.set_chain_instrument_param(p.rack, 0, 1, 0.4)
    });
    j.edit("set_chain_instrument_param, one drag", |c| {
        [0.4, 0.5].map(|value| c.set_chain_instrument_param(p.rack, 0, 1, value))
    });
    j.prepare(|c| c.set_chain_plugin(p.rack, 0, sounder_mono::ID).unwrap());
    j.edit("set_chain_plugin_param", |c| {
        let id = c.project.chain_plugin_ids()[0];
        c.set_chain_plugin_param(id, 1, 0.4)
    });
    j.prepare(|c| c.undo().unwrap());

    let target = MacroTarget::Device(p.racked, 1);
    j.edit("map_macro", |c| c.map_macro(effect, 0, target));
    j.edit("map_macro, not in the rack", |c| {
        c.map_macro(effect, 0, MacroTarget::Device(p.eq, 1))
    });
    j.prepare(|c| c.map_macro(effect, 0, target).unwrap());
    j.edit("set_macro_range", |c| {
        c.set_macro_range(effect, 0, 0.25, 0.5)
    });
    j.edit("rename_macro", |c| c.rename_macro(effect, 0, "Tone"));
    j.edit("unmap_macro", |c| c.unmap_macro(effect, 0));
    j.edit("unmap_macro, gone", |c| c.unmap_macro(effect, 9));
    j.edit("set_device_param, macro", |c| {
        c.set_device_param(p.effect_rack, 0, 0.5)
    });
    j.prepare(|c| c.undo().unwrap());
}
