//! Edits of the devices and their parameters.

use sounder_model::{
    AutomationTarget, ChainRef, ChannelTarget, DeviceId, DeviceKind, LearnTarget, ProgramButton,
};
use sounder_plugin::Owner;

use super::Journal;
use super::test_song::Parts;
use crate::controller::DeviceChoice;

pub(super) fn edits(j: &mut Journal, p: &Parts) {
    let synth = ChannelTarget::Track(p.synth);
    let delay = DeviceChoice::Builtin(DeviceKind::Delay);
    let gone = DeviceId(9_999);
    j.edit("insert_device", |c| c.insert_device(synth, Some(0), &delay));
    j.edit("insert_device, missing plugin", |c| {
        c.insert_device(synth, None, &DeviceChoice::Plugin("missing".into()))
    });
    j.edit("insert_device, gone", |c| {
        let channel = ChannelTarget::Track(sounder_model::TrackId(99));
        c.insert_device(channel, None, &delay)
    });
    j.edit("replace_device", |c| c.replace_device(p.eq, &delay));
    j.edit("remove_device", |c| c.remove_device(p.eq));
    j.edit("remove_device, gone", |c| c.remove_device(gone));
    j.edit("move_device", |c| c.move_device(p.eq, 2));
    j.edit("move_device, same place", |c| c.move_device(p.eq, 0));
    j.edit("duplicate_device", |c| c.duplicate_device(p.eq));
    j.edit("copy_device", |c| c.copy_device(p.eq));
    j.edit("paste_device", |c| c.paste_device(synth, None));
    j.edit("cut_device", |c| c.cut_device(p.eq));
    j.edit("move_device_to", |c| {
        c.move_device_to(p.eq, synth, None, false)
    });
    j.edit("move_device_to, copy", |c| {
        c.move_device_to(p.eq, synth, None, true)
    });
    j.edit("move_device_to_chain", |c| {
        c.move_device_to_chain(p.eq, ChainRef::Rack(p.effect_rack, 0), None, false)
    });
    j.edit("move_device_to_chain, no chain", |c| {
        c.move_device_to_chain(p.eq, ChainRef::Rack(p.effect_rack, 9), None, false)
    });
    j.edit("set_device_bypass", |c| c.set_device_bypass(p.eq, true));
    j.edit("set_device_param", |c| {
        c.set_device_param(p.distortion, 0, 0.7)
    });
    j.edit("set_device_param, one drag", |c| {
        [0.5, 0.6, 0.7].map(|value| c.set_device_param(p.distortion, 0, value))
    });
    j.edit("set_device_param, two knobs", |c| {
        [0, 1].map(|index| c.set_device_param(p.distortion, index, 0.7))
    });
    j.edit("set_device_param, gone", |c| {
        c.set_device_param(gone, 0, 0.7)
    });
    j.edit("set_device_param, no parameter", |c| {
        c.set_device_param(p.eq, 9_999, 0.7)
    });
    let changes = [(0, 0.3), (1, 0.4)];
    j.edit("set_device_params", |c| {
        c.set_device_params(p.distortion, &changes)
    });
    j.edit("draw_device_params", |c| {
        [1, 1, 2].map(|stroke| c.draw_device_params(p.distortion, stroke, &changes))
    });
    j.edit("edit_device", |c| {
        c.edit_device(p.distortion, "Edit values", &changes)
    });
    j.edit("draw_device", |c| {
        [0.1, 0.2].map(|value| c.draw_device(p.distortion, "Draw values", &[(0, value)]))
    });
    j.edit("split_distortion_band", |c| {
        c.split_distortion_band(p.distortion, 1_000.0)
    });
    j.edit("split_distortion_band, no distortion", |c| {
        c.split_distortion_band(p.eq, 1_000.0)
    });
    j.prepare(|c| c.split_distortion_band(p.distortion, 1_000.0).unwrap());
    j.edit("copy_distortion_band", |c| {
        c.copy_distortion_band(p.distortion, 0)
    });
    j.edit("remove_distortion_band", |c| {
        c.remove_distortion_band(p.distortion, 0)
    });
    j.prepare(|c| c.undo().unwrap());
    j.edit("add_eq_point", |c| c.add_eq_point(p.eq, 1_000.0, 3.0));
    j.edit("set_impulse", |c| {
        c.set_impulse(p.convolution, Some(p.loops[0].clone()))
    });
    j.edit("set_impulse, no file", |c| {
        c.set_impulse(p.convolution, Some(p.folder.join("missing.wav")))
    });
    modulation(j, p);
}

/// The modulators and the mapped controls.
fn modulation(j: &mut Journal, p: &Parts) {
    let depth = AutomationTarget::Device(p.distortion, 0);
    j.edit("add_lfo_on", |c| {
        c.add_lfo_on(LearnTarget::Device(p.distortion, 0))
    });
    j.edit("set_modulation", |c| {
        c.set_modulation(p.lfo, depth, Some(0.5))
    });
    j.edit("set_modulation, one drag", |c| {
        [0.1, 0.2].map(|amount| c.set_modulation(p.lfo, depth, Some(amount)))
    });
    j.edit("map_modulation", |c| {
        c.set_modulation_mapping(Some(p.lfo));
        c.map_modulation(LearnTarget::Device(p.distortion, 0))
    });
    j.prepare(|c| c.set_modulation(p.lfo, depth, Some(0.5)).unwrap());
    j.edit("set_modulation_polarity", |c| {
        c.set_modulation_polarity(p.lfo, depth, false)
    });
    j.edit("set_modulation, amount", |c| {
        c.set_modulation(p.lfo, depth, Some(0.75))
    });
    j.edit("set_modulation, remove", |c| {
        c.set_modulation(p.lfo, depth, None)
    });
    j.edit("remove_device, with its modulation", |c| {
        c.remove_device(p.distortion)
    });
    j.prepare(|c| c.undo().unwrap());
    j.prepare(|c| {
        c.start_key_learn(LearnTarget::Mute(ChannelTarget::Track(p.synth)));
        c.press_key("K")
    });
    j.edit("press_key", |c| c.press_key("K"));
    j.prepare(|c| {
        c.start_key_learn(LearnTarget::Program(ProgramButton::Loop));
        c.press_key("L");
        c.press_key("L")
    });
    j.edit("run_program_presses", |c| c.run_program_presses());
    j.edit("toggle_favorite, no plugin", |c| {
        c.toggle_favorite(Owner::Device(p.eq), 0)
    });
}
