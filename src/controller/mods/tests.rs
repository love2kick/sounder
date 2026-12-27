use sounder_dsp::synth2;
use sounder_modkit::LfoDef;

use super::*;
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

fn synth_track(controller: &mut Controller) -> ModOwner {
    let track = controller
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
            None,
        )
        .unwrap();
    ModOwner::Track(track)
}

fn routes(c: &Controller, owner: ModOwner) -> Vec<Route> {
    c.mods(owner).unwrap().mods.into_owned().routes
}

#[test]
fn routes_change_with_undo_steps_and_edits() {
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    let cutoff = (synth2::FILTER1 + synth2::CUTOFF) as u16;
    c.sent.clear();
    let index = c
        .add_mod_route(track, Route::new(Source::Lfo(2), cutoff, 0.5))
        .unwrap();
    assert_eq!(index, 0);
    // The route and the new LFO 3 that it reads go to the engine as edits.
    assert!(c.sent.len() > 2, "{:?}", c.sent);
    assert!(c.sent.iter().all(|s| s.starts_with("EditInstrumentMods")));
    c.change_mod_route(track, 0, |r| r.amount = 0.25).unwrap();
    assert_eq!(routes(&c, track)[0].amount, 0.25);
    c.undo().unwrap();
    assert_eq!(routes(&c, track)[0].amount, 0.5);
    c.remove_mod_route(track, 0).unwrap();
    assert!(routes(&c, track).is_empty());
    assert!(c.remove_mod_route(track, 0).is_err());
    let wave = synth2::osc_param(0, synth2::WAVE) as u16;
    let error = c
        .add_mod_route(track, Route::new(Source::ModWheel, wave, 0.5))
        .unwrap_err();
    assert!(error.starts_with("Osc 1 wave cannot"), "{error}");
}

#[test]
fn a_patch_with_an_lfo_goes_to_the_project_file() {
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    let mods = ModPatch {
        routes: vec![Route::new(Source::Lfo(2), 36, 0.5)],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    };
    c.set_mods(track, mods.clone()).unwrap();
    let (file, _) = sounder_model::ProjectFile::new(
        c.project(),
        super::super::project::transport_file(&c.settings),
        None,
    );
    let text = file.to_text().unwrap();
    let back = sounder_model::ProjectFile::from_text(&text)
        .unwrap()
        .into_project(None)
        .project;
    let ModOwner::Track(id) = track else {
        unreachable!()
    };
    let instrument = back.track(id).unwrap().instrument.as_ref().unwrap();
    assert_eq!(instrument.mods, mods);
}

#[test]
fn a_route_adds_its_modulators_and_settings_change_them() {
    let mut c = offline_controller();
    let track = synth_track(&mut c);
    c.add_mod_route(track, Route::new(Source::Lfo(4), 36, 0.5))
        .unwrap();
    assert_eq!(c.mods(track).unwrap().mods.lfos.len(), 3);
    let settings = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    c.set_mod_modulator(
        track,
        Modulator::Lfo,
        5,
        &settings(&[
            ("rate", "4"),
            ("mode", "oneshot"),
            ("points", "0:1,0.5:-1:step"),
        ]),
    )
    .unwrap();
    let lfo = c.mods(track).unwrap().mods.lfos[2].clone();
    assert_eq!(lfo.settings.rate, 4.0);
    assert_eq!(lfo.settings.mode, LfoMode::OneShot);
    assert!(lfo.points[1].step);
    c.set_mod_modulator(
        track,
        Modulator::Lane,
        2,
        &settings(&[("steps", "1,0,-1"), ("glide", "on")]),
    )
    .unwrap();
    let mods = c.mods(track).unwrap().mods.into_owned();
    assert_eq!(mods.lanes.len(), 2);
    assert_eq!(mods.lanes[1].settings.length, 3);
    assert!(mods.lanes[1].steps[2].glide);
    c.set_mod_modulator(track, Modulator::Env, 4, &settings(&[("attack", "0.2")]))
        .unwrap();
    assert_eq!(c.mods(track).unwrap().mods.envelopes[0].attack, 0.2);
    assert!(c.set_mod_modulator(track, Modulator::Lfo, 2, &[]).is_err());
    assert!(c.set_mod_modulator(track, Modulator::Env, 7, &[]).is_err());
    assert!(
        c.set_mod_modulator(track, Modulator::Lfo, 3, &settings(&[("speed", "1")]))
            .is_err()
    );
}

#[test]
fn other_instruments_have_no_kit() {
    let mut c = offline_controller();
    let track = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Sampler))),
            None,
        )
        .unwrap();
    assert!(
        c.add_mod_route(ModOwner::Track(track), Route::default())
            .is_err()
    );
}

#[test]
fn names_of_sources_and_targets() {
    let kit = &SYNTH2_KIT;
    assert_eq!(kit.parse_source("amp env"), Ok(Source::Env(0)));
    assert_eq!(kit.parse_source("LFO 3"), Ok(Source::Lfo(2)));
    assert!(kit.parse_source("Off").is_err());
    assert_eq!(SUPERNOVA_KIT.parse_source("pitch env"), Ok(Source::Env(2)));
    assert!(MONO_KIT.parse_source("Macro 1").is_err());
    let infos = &synth2::PARAMS;
    assert_eq!(
        parse_target(infos, "filter 1 cutoff"),
        Ok((synth2::FILTER1 + synth2::CUTOFF) as u16)
    );
    assert!(parse_target(infos, "cutoff").is_err());
    let routes = [Route {
        bipolar: true,
        aux: Source::ModWheel,
        ..Route::new(Source::Env(1), 36, 0.5)
    }];
    assert_eq!(
        describe_route(kit, infos, &routes, 0),
        "1: Filter env → Filter 1 cutoff +50 %, bipolar, aux Mod wheel"
    );
}

#[test]
fn supernova_keeps_its_routes_in_the_plugin_state() {
    use sounder_plugin::catalog::{self, Scanner};

    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.plugins
        .set_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
    let track = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Plugin(sounder_supernova::ID.into()))),
            None,
        )
        .unwrap();
    let owner = ModOwner::Track(track);
    let cutoff = sounder_supernova::index::CUTOFF as u16;
    c.add_mod_route(owner, Route::new(Source::Lfo(2), cutoff, 0.5))
        .unwrap();
    let state = c
        .plugin_ref(Owner::Instrument(track))
        .and_then(|p| p.state.clone())
        .unwrap();
    let patch = decode_kit(&String::from_utf8_lossy(&state));
    assert_eq!(patch.routes, routes(&c, owner));
    assert_eq!(patch.lfos.len(), 1);
    // Supernova has no macros, and the volume is not a voice parameter.
    assert!(
        c.add_mod_route(owner, Route::new(Source::Macro(0), cutoff, 0.5))
            .is_err()
    );
    let volume = sounder_supernova::index::VOLUME as u16;
    assert!(
        c.add_mod_route(owner, Route::new(Source::Lfo(0), volume, 0.5))
            .is_err()
    );
    c.undo().unwrap();
    assert!(routes(&c, owner).is_empty());
}
