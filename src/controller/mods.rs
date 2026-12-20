//! The routes and the modulators of the Mod kit of an instrument.
//!
//! Synth v2 keeps a [`ModPatch`] in its instrument model. Each change makes
//! one undo step and goes to the engine as the small edits of
//! [`ModPatch::diff`], so the synth plays on without a click. A change with
//! more edits than [`MAX_LIVE_EDITS`] makes a new render graph instead.

use sounder_dsp::param::ParamInfo;
use sounder_dsp::synth2::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO};
use sounder_engine::{Command, InstrumentKind, TrackId, instrument_model_params};
use sounder_modkit::source::{MAX_ENVELOPES, MAX_LANES, MAX_LFOS};
use sounder_modkit::{
    EnvDef, LaneDef, LfoDef, LfoMode, ModPatch, Point, Route, Source, Step, Target,
};

use super::Controller;

/// The most edits that a change sends to the engine one by one.
const MAX_LIVE_EDITS: usize = 256;

/// Give the source with the name `name`: a source of the kit (`LFO 3`,
/// `Velocity`) or a Synth v2 name of envelopes 1 to 3 (`Amp env`).
///
/// # Errors
///
/// Gives a message with the source names for an unknown name.
pub fn parse_source(name: &str) -> Result<Source, String> {
    Source::all()
        .find(|s| sounder_dsp::synth2::source_name(*s).eq_ignore_ascii_case(name.trim()))
        .or_else(|| Source::parse(name))
        .filter(|s| *s != Source::Off)
        .ok_or_else(|| {
            let names: Vec<&str> = Source::all()
                .skip(1)
                .map(sounder_dsp::synth2::source_name)
                .collect();
            format!(
                "`{name}` is not a source. Use one of: {}.",
                names.join(", ")
            )
        })
}

/// Give the index of the parameter with the name `name` (case does not
/// matter, a unique part of a name is enough) or the number `name` (from 1).
///
/// # Errors
///
/// Gives a message for an unknown name or a name that fits more than one parameter.
pub fn parse_target(infos: &[ParamInfo], name: &str) -> Result<u16, String> {
    let name = name.trim();
    if let Ok(number) = name.parse::<usize>() {
        return (1..=infos.len())
            .contains(&number)
            .then(|| (number - 1) as u16)
            .ok_or_else(|| format!("The parameter number must be 1 to {}.", infos.len()));
    }
    if let Some(index) = infos.iter().position(|i| i.name.eq_ignore_ascii_case(name)) {
        return Ok(index as u16);
    }
    let lower = name.to_lowercase();
    let found: Vec<usize> = (0..infos.len())
        .filter(|i| infos[*i].name.to_lowercase().contains(&lower))
        .collect();
    match found.as_slice() {
        [index] => Ok(*index as u16),
        [] => Err(format!("No parameter `{name}`.")),
        _ => Err(format!(
            "More than one parameter fits `{name}`: {}.",
            found
                .iter()
                .map(|i| infos[*i].name)
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Check that a route can modulate `target` of Synth v2.
///
/// # Errors
///
/// Gives a message for a parameter with steps or another parameter that the
/// synth does not modulate (see [`sounder_dsp::synth2::is_mod_target`]).
fn check_target(infos: &[ParamInfo], target: Target) -> Result<(), String> {
    match target {
        Target::Param(param) if !sounder_dsp::synth2::is_mod_target(usize::from(param)) => {
            Err(format!(
                "{} cannot have a modulation. Use a continuous parameter.",
                infos
                    .get(usize::from(param))
                    .map_or("This parameter", |i| i.name)
            ))
        }
        _ => Ok(()),
    }
}

/// A modulator of the Mod kit with settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modulator {
    /// An LFO with a drawn shape.
    Lfo,
    /// A DAHDSR envelope.
    Env,
    /// A performer lane.
    Lane,
}

/// Make sure that the patch has the kit modulators that `source` reads: a
/// route from LFO 5 gets LFOs 3 to 5 with the default settings.
fn add_modulators(mods: &mut ModPatch, source: Source) {
    match source {
        Source::Lfo(n) if usize::from(n) >= FIRST_KIT_LFO => {
            let count = usize::from(n) + 1 - FIRST_KIT_LFO;
            if mods.lfos.len() < count {
                mods.lfos.resize(count, LfoDef::default());
            }
        }
        Source::Env(n) if usize::from(n) >= FIRST_KIT_ENVELOPE => {
            let count = usize::from(n) + 1 - FIRST_KIT_ENVELOPE;
            if mods.envelopes.len() < count {
                mods.envelopes.resize(count, EnvDef::default());
            }
        }
        Source::Lane(n) => {
            let count = usize::from(n) + 1;
            if mods.lanes.len() < count {
                mods.lanes.resize(count, LaneDef::default());
            }
        }
        _ => {}
    }
}

/// Read a number of a setting.
fn number(key: &str, value: &str) -> Result<f32, String> {
    value
        .trim()
        .parse()
        .map_err(|_| format!("Setting `{key}={value}` has no correct number."))
}

/// Read `on` or `off` of a setting.
fn on_off(key: &str, value: &str) -> Result<bool, String> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("Type `{key}=on` or `{key}=off`.")),
    }
}

/// Change the settings of an LFO of the kit with `key=value` pairs.
fn set_lfo(lfo: &mut LfoDef, settings: &[(String, String)]) -> Result<(), String> {
    for (key, value) in settings {
        let s = &mut lfo.settings;
        match key.as_str() {
            "rate" => s.rate = number(key, value)?,
            "sync" => s.sync = number(key, value)?,
            "phase" => s.phase = number(key, value)?,
            "delay" => s.delay = number(key, value)?,
            "rise" => s.rise = number(key, value)?,
            "sustain" => s.sustain = number(key, value)?,
            "mode" => {
                s.mode = match value.as_str() {
                    "retrigger" => LfoMode::Retrigger,
                    "free" => LfoMode::Free,
                    "oneshot" => LfoMode::OneShot,
                    "envelope" => LfoMode::Envelope,
                    _ => return Err("Use mode=retrigger, free, oneshot or envelope.".into()),
                };
            }
            "shape" => {
                lfo.points = match value.as_str() {
                    "sine" => LfoDef::sine(),
                    "triangle" => LfoDef::triangle(),
                    "saw" => LfoDef::saw(),
                    "ramp" => LfoDef::ramp_down(),
                    "square" => LfoDef::square(),
                    _ => return Err("Use shape=sine, triangle, saw, ramp or square.".into()),
                };
            }
            "points" => lfo.points = parse_points(value)?,
            _ => {
                return Err(format!(
                    "Unknown LFO setting `{key}`. Type `help` to see the settings."
                ));
            }
        }
    }
    Ok(())
}

/// Read the points of a shape: `x:y` for a line to the next point, `x:y:c`
/// for a curve `c`, `x:y:step` for a step, separated by commas.
fn parse_points(text: &str) -> Result<Vec<Point>, String> {
    text.split(',')
        .map(|part| {
            let fields: Vec<&str> = part.trim().split(':').collect();
            let (x, y, rest) = match fields.as_slice() {
                [x, y] => (x, y, None),
                [x, y, rest] => (x, y, Some(*rest)),
                _ => {
                    return Err(format!(
                        "Point `{part}` is not correct. Type x:y or x:y:curve."
                    ));
                }
            };
            let mut point = Point::new(number("points", x)?, number("points", y)?);
            match rest {
                Some("step") => point.step = true,
                Some(curve) => point.curve = number("points", curve)?,
                None => {}
            }
            Ok(point)
        })
        .collect()
}

/// Change the settings of an envelope of the kit with `key=value` pairs.
fn set_envelope(env: &mut EnvDef, settings: &[(String, String)]) -> Result<(), String> {
    for (key, value) in settings {
        let value = number(key, value)?;
        match key.as_str() {
            "delay" => env.delay = value,
            "attack" => env.attack = value,
            "hold" => env.hold = value,
            "decay" => env.decay = value,
            "sustain" => env.sustain = value,
            "release" => env.release = value,
            "attack_curve" => env.attack_curve = value,
            "decay_curve" => env.decay_curve = value,
            "release_curve" => env.release_curve = value,
            _ => {
                return Err(format!(
                    "Unknown envelope setting `{key}`. Type `help` to see the settings."
                ));
            }
        }
    }
    Ok(())
}

/// Change the settings of a performer lane with `key=value` pairs.
fn set_lane(lane: &mut LaneDef, settings: &[(String, String)]) -> Result<(), String> {
    for (key, value) in settings {
        let s = &mut lane.settings;
        match key.as_str() {
            "steps" => {
                lane.steps = value
                    .split(',')
                    .map(|v| number(key, v).map(Step::new))
                    .collect::<Result<_, _>>()?;
                s.length = lane.steps.len().clamp(1, 64) as u8;
            }
            "length" => s.length = number(key, value)?.clamp(1.0, 64.0) as u8,
            "sync" => s.sync = number(key, value)?,
            "rate" => s.rate = number(key, value)?,
            "retrigger" => s.retrigger = on_off(key, value)?,
            "glide" => {
                let glide = on_off(key, value)?;
                for step in &mut lane.steps {
                    step.glide = glide;
                }
            }
            _ => {
                return Err(format!(
                    "Unknown lane setting `{key}`. Type `help` to see the settings."
                ));
            }
        }
    }
    Ok(())
}

/// Give one line for people that describes route `index` of an instrument
/// with the parameters `infos`, for example `2: LFO 3 → Filter 1 cutoff 50 %`.
pub fn describe_route(infos: &[ParamInfo], routes: &[Route], index: usize) -> String {
    let Some(route) = routes.get(index) else {
        return String::new();
    };
    let target = match route.target {
        Target::Param(param) => infos
            .get(usize::from(param))
            .map_or_else(|| format!("parameter {}", param + 1), |i| i.name.to_owned()),
        Target::Route(other) => format!("amount of route {}", other + 1),
    };
    let mut text = format!(
        "{}: {} → {target} {:+.0} %",
        index + 1,
        sounder_dsp::synth2::source_name(route.source),
        route.amount * 100.0
    );
    if route.bipolar {
        text.push_str(", bipolar");
    }
    if route.curve != 0.0 {
        text.push_str(&format!(", curve {:+.2}", route.curve));
    }
    if route.aux != Source::Off {
        text.push_str(&format!(
            ", aux {}",
            sounder_dsp::synth2::source_name(route.aux)
        ));
    }
    if !route.on {
        text.push_str(", off");
    }
    text
}

impl Controller {
    /// The Mod kit patch of the instrument of a track and its parameters.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument with the kit.
    pub fn instrument_mods(
        &self,
        track: TrackId,
    ) -> Result<(&ModPatch, &'static [ParamInfo]), String> {
        let instrument = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
        if instrument.kind != InstrumentKind::Synth2 {
            return Err(format!(
                "The instrument of track {track} has no Mod kit. Synth v2 has it."
            ));
        }
        Ok((&instrument.mods, instrument_model_params(instrument)))
    }

    /// Replace the Mod kit patch of the instrument of a track in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument with the kit.
    pub fn set_instrument_mods(&mut self, track: TrackId, mods: ModPatch) -> Result<(), String> {
        let mods = mods.normalized();
        let (old, _) = self.instrument_mods(track)?;
        if *old == mods {
            return Ok(());
        }
        let edits = mods.diff(old);
        // Fast changes of the values of the same routes give one undo step.
        let merge = (mods.routes.len() == old.routes.len()).then(|| format!("mods {track}"));
        self.checkpoint("Modulation", merge.as_deref());
        if let Some(instrument) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        {
            instrument.mods = mods;
        }
        if edits.len() > MAX_LIVE_EDITS {
            self.rebuild_graph();
        } else {
            for edit in edits {
                self.send(Command::EditInstrumentMods(track, edit));
            }
        }
        Ok(())
    }

    /// Add a route to the instrument of a track. Give the index of the route.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument with the kit or the route list is full.
    pub fn add_mod_route(&mut self, track: TrackId, route: Route) -> Result<usize, String> {
        let (mods, infos) = self.instrument_mods(track)?;
        check_target(infos, route.target)?;
        let mut mods = mods.clone();
        add_modulators(&mut mods, route.source);
        add_modulators(&mut mods, route.aux);
        let index = mods
            .add_route(route)
            .ok_or("The route list is full. Remove a route first.")?;
        self.set_instrument_mods(track, mods)?;
        Ok(index)
    }

    /// Change route `index` of the instrument of a track with `change`.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument with the kit or no route `index`.
    pub fn change_mod_route(
        &mut self,
        track: TrackId,
        index: usize,
        change: impl FnOnce(&mut Route),
    ) -> Result<(), String> {
        let mut mods = self.instrument_mods(track)?.0.clone();
        let route = mods
            .routes
            .get_mut(index)
            .ok_or_else(|| format!("Route {} does not exist.", index + 1))?;
        change(route);
        self.set_instrument_mods(track, mods)
    }

    /// Change the settings of a modulator of the kit with `key=value` pairs.
    /// `number` is the number of the modulator in the synth, from 1: LFO 3 to
    /// 8, Env 4 to 6 and lane 1 to 4. A new number adds the modulators up to it.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument with the kit, the
    /// number is not a kit modulator or a setting is not correct.
    pub fn set_mod_modulator(
        &mut self,
        track: TrackId,
        modulator: Modulator,
        number: usize,
        settings: &[(String, String)],
    ) -> Result<(), String> {
        let mut mods = self.instrument_mods(track)?.0.clone();
        let wrong = |name: &str, first: usize, last: usize| {
            format!("Use {name} {first} to {last}: the others are not in the Mod kit.")
        };
        match modulator {
            Modulator::Lfo => {
                let index = number
                    .checked_sub(FIRST_KIT_LFO + 1)
                    .filter(|i| *i < MAX_LFOS - FIRST_KIT_LFO)
                    .ok_or_else(|| wrong("LFO", FIRST_KIT_LFO + 1, MAX_LFOS))?;
                add_modulators(&mut mods, Source::Lfo((number - 1) as u8));
                set_lfo(&mut mods.lfos[index], settings)?;
            }
            Modulator::Env => {
                let index = number
                    .checked_sub(FIRST_KIT_ENVELOPE + 1)
                    .filter(|i| *i < MAX_ENVELOPES - FIRST_KIT_ENVELOPE)
                    .ok_or_else(|| wrong("Env", FIRST_KIT_ENVELOPE + 1, MAX_ENVELOPES))?;
                add_modulators(&mut mods, Source::Env((number - 1) as u8));
                set_envelope(&mut mods.envelopes[index], settings)?;
            }
            Modulator::Lane => {
                let index = number
                    .checked_sub(1)
                    .filter(|i| *i < MAX_LANES)
                    .ok_or_else(|| wrong("lane", 1, MAX_LANES))?;
                add_modulators(&mut mods, Source::Lane(index as u8));
                set_lane(&mut mods.lanes[index], settings)?;
            }
        }
        self.set_instrument_mods(track, mods)
    }

    /// Remove route `index` of the instrument of a track, and the routes that modulate it.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument with the kit or no route `index`.
    pub fn remove_mod_route(&mut self, track: TrackId, index: usize) -> Result<(), String> {
        let mut mods = self.instrument_mods(track)?.0.clone();
        if index >= mods.routes.len() {
            return Err(format!("Route {} does not exist.", index + 1));
        }
        mods.remove_route(index);
        self.set_instrument_mods(track, mods)
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::synth2;
    use sounder_modkit::LfoDef;

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    fn synth_track(controller: &mut Controller) -> TrackId {
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap()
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
        assert_eq!(c.instrument_mods(track).unwrap().0.routes[0].amount, 0.25);
        c.undo().unwrap();
        assert_eq!(c.instrument_mods(track).unwrap().0.routes[0].amount, 0.5);
        c.remove_mod_route(track, 0).unwrap();
        assert!(c.instrument_mods(track).unwrap().0.routes.is_empty());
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
        c.set_instrument_mods(track, mods.clone()).unwrap();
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
        let instrument = back.track(track).unwrap().instrument.as_ref().unwrap();
        assert_eq!(instrument.mods, mods);
    }

    #[test]
    fn a_route_adds_its_modulators_and_settings_change_them() {
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        c.add_mod_route(track, Route::new(Source::Lfo(4), 36, 0.5))
            .unwrap();
        assert_eq!(c.instrument_mods(track).unwrap().0.lfos.len(), 3);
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
        let lfo = &c.instrument_mods(track).unwrap().0.lfos[2];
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
        let mods = c.instrument_mods(track).unwrap().0;
        assert_eq!(mods.lanes.len(), 2);
        assert_eq!(mods.lanes[1].settings.length, 3);
        assert!(mods.lanes[1].steps[2].glide);
        c.set_mod_modulator(track, Modulator::Env, 4, &settings(&[("attack", "0.2")]))
            .unwrap();
        assert_eq!(c.instrument_mods(track).unwrap().0.envelopes[0].attack, 0.2);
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
        assert!(c.add_mod_route(track, Route::default()).is_err());
    }

    #[test]
    fn names_of_sources_and_targets() {
        assert_eq!(parse_source("amp env"), Ok(Source::Env(0)));
        assert_eq!(parse_source("LFO 3"), Ok(Source::Lfo(2)));
        assert!(parse_source("Off").is_err());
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
            describe_route(infos, &routes, 0),
            "1: Filter env → Filter 1 cutoff +50 %, bipolar, aux Mod wheel"
        );
    }
}
