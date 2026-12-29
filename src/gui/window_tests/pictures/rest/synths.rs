//! The pages of the synths at rest: the built-in synths, the Sounder synth plugins and a synth in
//! a chain of an instrument rack.

use sounder_modkit::lfo::LfoDef;
use sounder_modkit::performer::LaneDef;
use sounder_modkit::{EnvDef, ModPatch, Route};

use super::*;
use crate::controller::InstrumentChoice;
use crate::controller::mods::ModOwner;

/// The size of the large window: the Mod page fits.
const LARGE: Vec2 = Vec2::new(1200.0, 1080.0);

/// The size of a window that is too narrow for the source rail.
const NARROW: Vec2 = Vec2::new(560.0, 960.0);

/// The number of pages of Synth v2, with the Mod page.
const SYNTH2_PAGES: usize = 11;

/// What a synth has before its pictures.
#[derive(Clone, Copy, PartialEq)]
enum State {
    /// The default values.
    Default,
    /// The last factory preset.
    Preset,
    /// Routes to the first knobs, and one modulator of each kind.
    Routes,
}

/// Take the pictures of each page of each synth.
pub(super) fn synth_pictures(album: &Album) {
    for kind in [InstrumentKind::Synth, InstrumentKind::Synth2] {
        let name = format!("{kind:?}").to_lowercase();
        synth_states(album, &name, &InstrumentChoice::Builtin(kind));
    }
    for id in [
        sounder_supernova::ID,
        sounder_mono::ID,
        sounder_mdrc::ID,
        sounder_fm6::ID,
        sounder_workstation::ID,
        sounder_sketch::ID,
    ] {
        let name = id.rsplit('.').next().unwrap_or(id).to_lowercase();
        synth_states(album, &name, &InstrumentChoice::Plugin(id.to_owned()));
    }
    chain_picture(album);
}

/// Take the pictures of the synth `choice` in each state, in a large and in a narrow window.
fn synth_states(album: &Album, name: &str, choice: &InstrumentChoice) {
    let states = [
        ("default", State::Default),
        ("preset", State::Preset),
        ("routes", State::Routes),
    ];
    for (state_name, state) in states {
        for (look, size) in [("large", LARGE), ("small", NARROW)] {
            let name = format!("synth-{name}-{state_name}-{look}");
            if album.wants(&name) {
                synth_pages(album, &name, choice, state, size);
            }
        }
    }
}

/// Take one picture of each page of a synth.
fn synth_pages(album: &Album, name: &str, choice: &InstrumentChoice, state: State, size: Vec2) {
    let mut harness = window_of(size);
    let live = controller_mut(&mut harness);
    add_synth_plugins(live);
    let track = live
        .add_track(NewTrack::Midi(Some(choice.clone())), None)
        .unwrap();
    match state {
        State::Default => {}
        State::Preset => {
            let owner = Owner::Instrument(track);
            let presets = live.presets(owner);
            let Some(preset) = presets.iter().rfind(|preset| preset.factory) else {
                return;
            };
            live.load_preset(owner, &preset.path).unwrap();
        }
        State::Routes => {
            if !add_routes(live, ModOwner::Track(track)) {
                return;
            }
        }
    }
    let tab = ViewTab::Devices(ChannelTarget::Track(track));
    harness.state_mut().tabs.set_active(tab, false);
    for page in 0..pages(choice) {
        synth_panel::set_page(&harness.ctx, track, page);
        synth_ui::set_plugin_page(&harness.ctx, track, page);
        settle(&mut harness);
        let area = view_area(&harness);
        album.add(&mut harness, &format!("{name}-{page}"), area);
    }
}

/// Give the number of pages of a synth, with its Mod page.
fn pages(choice: &InstrumentChoice) -> usize {
    match choice {
        InstrumentChoice::Plugin(id) => {
            let layout = synth_layouts::plugin_layout(id);
            layout.map_or(1, |layout| layout.pages.len() + 1)
        }
        InstrumentChoice::Builtin(InstrumentKind::Synth2) => SYNTH2_PAGES,
        InstrumentChoice::Builtin(_) => 1,
    }
}

/// Add a modulator of each kind and routes to the kit of `owner`. Tell if the synth has a kit.
fn add_routes(live: &mut Controller, owner: ModOwner) -> bool {
    let Ok(place) = live.mods(owner) else {
        return false;
    };
    let targets = (0..place.infos.len()).filter(|index| place.kit.is_target(*index));
    let sources = [
        Source::Lfo(0),
        Source::Env(0),
        Source::Velocity,
        Source::Macro(0),
    ];
    let amounts = [0.5, -0.25, 1.0];
    let routes = targets
        .flat_map(|index| [index, index])
        .zip(sources.iter().cycle());
    let mut patch = ModPatch {
        lfos: vec![LfoDef::default()],
        envelopes: vec![EnvDef::default()],
        lanes: vec![LaneDef::default()],
        ..ModPatch::default()
    };
    for (n, (index, source)) in routes.take(30).enumerate() {
        let mut route = Route::new(*source, index as u16, amounts[n % 3]);
        route.on = n % 7 != 0;
        patch.routes.push(route);
    }
    live.set_mods(owner, patch).unwrap();
    true
}

/// Take the picture of a Synth in a chain of a rack: the Mod kit is a section below its knobs.
fn chain_picture(album: &Album) {
    if !album.wants("synth-chain") {
        return;
    }
    let mut harness = window_of(LARGE);
    let live = controller_mut(&mut harness);
    let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
    let track = live.add_track(NewTrack::Midi(Some(rack)), None).unwrap();
    live.set_chain_instrument(track, 0, Some(InstrumentKind::Synth2))
        .unwrap();
    let owner = ModOwner::Chain(track, 0);
    add_routes(live, owner);
    let tab = ViewTab::Devices(ChannelTarget::Track(track));
    harness.state_mut().tabs.set_active(tab, false);
    settle(&mut harness);
    let area = view_area(&harness);
    album.add(&mut harness, "synth-chain", area);
}
