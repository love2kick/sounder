//! Edits of the instruments: parameters, presets, Mod kit, wavetables, zones and patches.

use std::sync::Arc;

use sounder_core::route::{Node, RoutePatch};
use sounder_core::wave::{FRAME_SIZE, TableData};
use sounder_dsp::synth2;
use sounder_dsp::wavebank::TableForm;
use sounder_dsp::wavedit::WaveEdit;
use sounder_model::{InstrumentKind, SampleWarp, SampleZone};
use sounder_modkit::{LfoDef, ModPatch, Route, Source};
use sounder_patch::ModuleKind;
use sounder_plugin::Owner;

use super::Journal;
use super::test_song::Parts;
use crate::controller::mods::{ModOwner, Modulator};
use crate::controller::synth_edit::{SynthEdit, SynthOwner};
use crate::controller::{InstrumentChoice, NewTrack, PatchOwner, RoutePreset};

pub(super) fn edits(j: &mut Journal, p: &Parts) {
    params(j, p);
    states(j, p);
    mod_kit(j, p);
    waves(j, p);
    samples(j, p);
    frame_tables(j);
    patches(j, p);
}

fn params(j: &mut Journal, p: &Parts) {
    j.edit("set_instrument_param", |c| {
        c.set_instrument_param(p.synth, 2, 0.4)
    });
    j.edit("set_instrument_param, one drag", |c| {
        [0.3, 0.4, 0.5].map(|value| c.set_instrument_param(p.synth, 2, value))
    });
    j.edit("set_instrument_param, plugin", |c| {
        c.set_instrument_param(p.nova, 2, 0.4)
    });
    j.edit("set_instrument_param, gone", |c| {
        c.set_instrument_param(p.synth, 9_999, 0.4)
    });
    j.edit("set_instrument_params", |c| {
        c.set_instrument_params(p.synth, &[(1, 0.3), (2, 0.4)])
    });
    j.edit("set_pad_mute", |c| c.set_pad_mute(p.drums, 1, true));
    j.edit("set_pad_solo", |c| c.set_pad_solo(p.drums, 1, true));
    j.edit("clear_pad_mutes, no change", |c| c.clear_pad_mutes(p.drums));
    j.edit("copy_pad", |c| c.copy_pad((p.drums, 0), (p.drums, 5)));
    j.edit("apply_synth_edit", |c| {
        let edit = SynthEdit {
            params: vec![(synth2::FILTER1 + synth2::CUTOFF, 900.0)],
            mods: Some(lfo_patch()),
            ..SynthEdit::default()
        };
        c.apply_synth_edit(SynthOwner::Track(p.synth2), edit, "Agent sound")
    });
    j.edit("apply_synth_edit, wrong part", |c| {
        let edit = SynthEdit {
            params: vec![(1, 0.3)],
            mods: Some(lfo_patch()),
            ..SynthEdit::default()
        };
        c.apply_synth_edit(SynthOwner::Track(p.synth), edit, "Agent sound")
    });
}

/// The A/B compare, the plugin states and the plugin switches.
fn states(j: &mut Journal, p: &Parts) {
    let synth = Owner::Instrument(p.synth);
    let nova = Owner::Instrument(p.nova);
    j.edit("compare_copy", |c| c.compare_copy(synth));
    j.edit("compare_select, first time", |c| {
        c.compare_select(synth, true)
    });
    j.prepare(|c| {
        // The other side gets another sound: the swap is a step.
        c.compare_select(synth, false).unwrap();
        c.set_instrument_param(p.synth, 2, 0.4).unwrap();
    });
    j.edit("compare_select", |c| c.compare_select(synth, true));
    j.edit("mutate", |c| c.mutate(synth, 0.25, 7));
    j.edit("mutate, plugin", |c| c.mutate(nova, 0.25, 7));
    j.edit("apply_state", |c| {
        let state = c.preset_state(synth).unwrap();
        c.apply_state(synth, state, "Agent sound")
    });
    j.edit("apply_state, wrong state", |c| {
        c.apply_state(nova, b"no state".to_vec(), "Agent sound")
    });
    j.edit("apply_builtin_state", |c| {
        let state = c.preset_state(synth).unwrap();
        c.apply_builtin_state(synth, state, "Load state")
    });
    j.edit("toggle_favorite", |c| c.toggle_favorite(nova, 3));
    j.edit("set_plugin_isolated", |c| c.set_plugin_isolated(nova, true));
    j.edit("restart_plugin_defaults", |c| {
        c.restart_plugin_defaults(nova)
    });
}

/// Give a Mod kit patch with one LFO on the cutoff of Synth v2.
fn lfo_patch() -> ModPatch {
    ModPatch {
        routes: vec![cutoff_route()],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    }
}

/// Give a route from the first LFO of the kit to the cutoff of Synth v2.
fn cutoff_route() -> Route {
    let cutoff = (synth2::FILTER1 + synth2::CUTOFF) as u16;
    Route::new(Source::Lfo(2), cutoff, 0.5)
}

fn mod_kit(j: &mut Journal, p: &Parts) {
    let owner = ModOwner::Track(p.synth2);
    j.edit("set_mods", |c| c.set_mods(owner, lfo_patch()));
    j.edit("add_mod_route", |c| c.add_mod_route(owner, cutoff_route()));
    j.edit("add_mod_route, no kit", |c| {
        c.add_mod_route(ModOwner::Track(p.synth), cutoff_route())
    });
    j.edit("set_mod_modulator", |c| {
        let settings = [("rate".to_owned(), "3".to_owned())];
        c.set_mod_modulator(owner, Modulator::Lfo, 3, &settings)
    });
    j.prepare(|c| c.add_mod_route(owner, cutoff_route()).unwrap());
    j.edit("change_mod_route", |c| {
        c.change_mod_route(owner, 0, |route| route.amount = 0.25)
    });
    j.edit("change_mod_route, one drag", |c| {
        [0.1, 0.2].map(|amount| c.change_mod_route(owner, 0, |route| route.amount = amount))
    });
    j.edit("remove_mod_route", |c| c.remove_mod_route(owner, 0));
    j.edit("remove_mod_route, gone", |c| c.remove_mod_route(owner, 9));
    j.prepare(|c| c.undo().unwrap());

    let (filter, insert) = (Node::Filter(1), Node::Insert(0));
    j.edit("set_route", |c| {
        let route = RoutePatch {
            links: RoutePatch::classic_links(true),
            ..RoutePatch::default()
        };
        c.set_route(owner, route, &[(synth2::FILTER1 + synth2::CUTOFF, 900.0)])
    });
    j.edit("route_preset", |c| {
        c.route_preset(owner, RoutePreset::Parallel)
    });
    j.edit("link_nodes", |c| c.link_nodes(owner, filter, insert, 0.5));
    j.edit("link_nodes, one drag", |c| {
        [0.5, 0.6].map(|level| c.link_nodes(owner, filter, insert, level))
    });
    j.edit("link_nodes, wrong way", |c| {
        c.link_nodes(owner, Node::Out, Node::Filter(0), 1.0)
    });
    j.edit("unlink_nodes", |c| c.unlink_nodes(owner, filter, Node::Out));
    j.prepare(|c| c.link_nodes(owner, filter, insert, 0.5).unwrap());
    j.edit("clear_route_links", |c| c.clear_route_links(owner));
    j.prepare(|c| c.undo().unwrap());
    j.edit("set_filter_response", |c| {
        c.set_filter_response(owner, 0, vec![[0.0, 0.0], [0.5, 1.0], [1.0, 0.0]])
    });
}

fn waves(j: &mut Journal, p: &Parts) {
    let owner = ModOwner::Track(p.synth2);
    let saw = (0..FRAME_SIZE * 2).map(|n| (n % 64) as f32 / 32.0 - 1.0);
    let saw = TableData::new("Saw", saw.collect()).unwrap();
    j.edit("set_wavetable", |c| {
        c.set_wavetable(owner, 0, Some(saw.clone()))
    });
    j.edit("set_waves", |c| {
        let mut waves = c.waves(owner).unwrap().into_owned();
        waves.tables[1] = Some(Arc::new(saw));
        c.set_waves(owner, waves, &[(synth2::FILTER1 + synth2::CUTOFF, 900.0)])
    });
    j.edit("factory_wavetable", |c| {
        c.factory_wavetable(owner, 0, "pwm")
    });
    j.edit("import_wavetable", |c| {
        c.import_wavetable(owner, 0, &p.loops[1], TableForm::Cut(8))
    });
    j.edit("wavetable_from_clip", |c| {
        c.wavetable_from_clip(owner, 0, p.clips[1], TableForm::Cut(8))
    });
    j.edit("wavetable_from_clip_part", |c| {
        let part = Some((0.0, 0.5));
        c.wavetable_from_clip_part(owner, 0, p.clips[1], part, TableForm::Cut(4))
    });
    j.edit("set_remap", |c| {
        c.set_remap(owner, 0, vec![[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]])
    });
    j.prepare(|c| c.factory_wavetable(owner, 0, "pwm").unwrap());
    j.edit("edit_wavetable", |c| {
        c.edit_wavetable(owner, 0, &WaveEdit::RemoveFrame(1))
    });
    j.edit("edit_wavetable, no frame", |c| {
        c.edit_wavetable(owner, 0, &WaveEdit::RemoveFrame(9_999))
    });
    j.prepare(|c| c.undo().unwrap());
}

fn samples(j: &mut Journal, p: &Parts) {
    let owner = ModOwner::Track(p.zones);
    j.edit("add_zone_files", |c| c.add_zone_files(owner, &p.loops, 48));
    j.edit("add_zone_clip", |c| c.add_zone_clip(owner, p.clips[0], 60));
    j.edit("set_zones", |c| {
        let mut map = c.zones(owner).unwrap();
        map.zones.push(Default::default());
        c.set_zones(owner, map)
    });
    j.edit("drag_zones", |c| {
        // The steps of one drag: one undo step.
        for tune in [10.0, 20.0, 30.0] {
            let mut map = c.zones(owner).unwrap();
            map.zones.resize_with(1, Default::default);
            map.zones[0].tune = tune;
            c.drag_zones(owner, map, "0 tune")?;
        }
        Ok::<_, String>(())
    });
    j.edit("set_sample_warp", |c| {
        let warp = SampleWarp {
            tempo: 100.0,
            mode: Default::default(),
        };
        c.set_sample_warp(p.sampler, 0, Some(warp))
    });
    j.edit("turn_sample_warp_on", |c| {
        c.turn_sample_warp_on(p.sampler, 0)
    });
    j.edit("set_sample_zones", |c| {
        let zone = SampleZone {
            sample: 0,
            keys: (40, 60),
            root: 50,
            velocities: (1, 127),
            group: 0,
        };
        c.set_sample_zones(p.sampler, vec![zone])
    });
    j.edit("clear_sample", |c| c.clear_sample(p.sampler, 0));
    j.edit("clear_sample, no sampler", |c| c.clear_sample(p.synth, 0));
}

/// The frame tables of an MDRC: a track that only these edits need.
fn frame_tables(j: &mut Journal) {
    let mut track = None;
    j.prepare(|c| {
        let choice = InstrumentChoice::Plugin(sounder_mdrc::ID.to_owned());
        track = c.add_track(NewTrack::Midi(Some(choice)), None).ok();
    });
    let owner = ModOwner::Track(track.unwrap());
    j.edit("set_frame_tables", |c| {
        let tables = "frametables 1 pitch:o1,s1,l0,r-:+0,+4,+7";
        c.set_frame_tables(owner, &sounder_mdrc::decode_frame_tables(tables))
    });
    j.edit("set_frame_tables_merged, one drag", |c| {
        ["+1", "+2"].map(|step| {
            let line = format!("frametables 1 pitch:o1,s1,l0,r-:{step}");
            let tables = sounder_mdrc::decode_frame_tables(&line);
            c.set_frame_tables_merged(owner, &tables, Some("draw"))
        })
    });
    j.prepare(|c| c.undo().unwrap());
    j.prepare(|c| c.undo().unwrap());
}

fn patches(j: &mut Journal, p: &Parts) {
    let owner = PatchOwner::Track(p.patch);
    j.edit("edit_patch", |c| {
        c.edit_patch(owner, "Add module", |patch| {
            patch.graph.add(ModuleKind::Noise)
        })
    });
    j.edit("edit_patch, no patch", |c| {
        c.edit_patch(PatchOwner::Track(p.synth), "Add module", |patch| {
            patch.graph.add(ModuleKind::Noise)
        })
    });
    j.edit("set_patch", |c| {
        let mut patch = c.patch(owner).unwrap();
        patch.name = "Renamed".into();
        c.set_patch(owner, patch, "Patch name")
    });
    j.edit("set_patch_merged", |c| {
        ["A", "B"].map(|name| {
            let mut patch = c.patch(owner).unwrap();
            patch.name = name.into();
            c.set_patch_merged(owner, patch, "Patch name", Some("name"))
        })
    });
    j.edit("load_patch, gone", |c| c.load_patch(owner, "no such patch"));
    j.edit("clear_patch_sample, no sample", |c| {
        c.clear_patch_sample(owner, 0)
    });
    j.edit("set_instrument, patch", |c| {
        let choice = InstrumentChoice::Builtin(InstrumentKind::Patch);
        c.set_instrument(p.synth, Some(choice))
    });
}
