//! The routes and the modulators of the Mod kit of an instrument.
//!
//! Synth v2 keeps a [`ModPatch`] in its instrument model. Each change makes
//! one undo step and goes to the engine as the small edits of
//! [`ModPatch::diff`], so the synth plays on without a click. A change with
//! more edits than [`MAX_LIVE_EDITS`] makes a new render graph instead. A
//! Synth v2 in a rack chain gets a new render graph for each change.
//!
//! The plugins Supernova and Mono keep the patch in their plugin state (see
//! [`sounder_synths::kit`]). A change loads the state with the new patch
//! into the running plugin and keeps it in the plugin reference of the
//! model. Undo and redo load the state of the model again.

use std::borrow::Cow;

use sounder_dsp::param::ParamInfo;
use sounder_engine::{Command, InstrumentKind, TrackId, instrument_model_params};
use sounder_model::{PluginRef, RackOwner};
use sounder_modkit::source::{MAX_ENVELOPES, MAX_LANES, MAX_LFOS};
use sounder_modkit::{
    EnvDef, LaneDef, LfoDef, LfoMode, ModPatch, Point, Route, Source, Step, Target,
};
use sounder_plugin::Owner;
use sounder_synths::kit::{decode_kit, replace_kit};
use sounder_synths::waves::{decode_waves, replace_waves};

use super::Controller;

/// The most edits that a change sends to the engine one by one.
const MAX_LIVE_EDITS: usize = 256;

/// The instrument whose Mod kit a change edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModOwner {
    /// The instrument of a MIDI track.
    Track(TrackId),
    /// The instrument of chain `index` of the instrument rack of a track.
    Chain(TrackId, usize),
}

impl std::fmt::Display for ModOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Track(track) => write!(f, "track {track}"),
            Self::Chain(track, chain) => write!(f, "chain {} of track {track}", chain + 1),
        }
    }
}

/// What a synth with the Mod kit has.
#[derive(Debug)]
pub struct SynthKit {
    /// The number of the first LFO of the patch (from 0): the synth has the LFOs before it.
    pub first_lfo: usize,
    /// The number of the first envelope of the patch (from 0).
    pub first_envelope: usize,
    /// The names of the envelopes of the synth, from Env 1.
    pub envelopes: &'static [&'static str],
    /// The single sources that the synth gives (see [`Source`]): velocity,
    /// key, the controllers and others. All synths have the LFOs, the
    /// envelopes and the lanes.
    singles: &'static [Source],
    /// Tells if the synth has the 8 macros.
    macros: bool,
    /// Tells if a route can modulate a parameter.
    is_target: fn(usize) -> bool,
}

/// The single sources of all synths with the kit.
const COMMON_SOURCES: [Source; 9] = [
    Source::Velocity,
    Source::ReleaseVelocity,
    Source::Key,
    Source::ModWheel,
    Source::Aftertouch,
    Source::PitchBend,
    Source::Random,
    Source::NoteOn,
    Source::NoteOff,
];

/// The single sources of Synth v2: all.
const SYNTH2_SOURCES: [Source; 14] = [
    Source::Velocity,
    Source::ReleaseVelocity,
    Source::Key,
    Source::ModWheel,
    Source::Aftertouch,
    Source::PitchBend,
    Source::Random,
    Source::NoteOn,
    Source::NoteOff,
    Source::NotePressure,
    Source::NoteSlide,
    Source::NoteBend,
    Source::Voice,
    Source::Follower,
];

/// The single sources of Supernova: no MPE slide and bend, no follower.
const SUPERNOVA_SOURCES: [Source; 11] = [
    Source::Velocity,
    Source::ReleaseVelocity,
    Source::Key,
    Source::ModWheel,
    Source::Aftertouch,
    Source::PitchBend,
    Source::Random,
    Source::NoteOn,
    Source::NoteOff,
    Source::NotePressure,
    Source::Voice,
];

/// The Mod kit of Synth v2.
pub static SYNTH2_KIT: SynthKit = SynthKit {
    first_lfo: sounder_dsp::synth2::FIRST_KIT_LFO,
    first_envelope: sounder_dsp::synth2::FIRST_KIT_ENVELOPE,
    envelopes: &["Amp env", "Filter env", "Mod env"],
    singles: &SYNTH2_SOURCES,
    macros: true,
    is_target: sounder_dsp::synth2::is_mod_target,
};

/// The Mod kit of the plugin Supernova.
pub static SUPERNOVA_KIT: SynthKit = SynthKit {
    first_lfo: sounder_supernova::FIRST_KIT_LFO,
    first_envelope: sounder_supernova::FIRST_KIT_ENVELOPE,
    envelopes: &sounder_supernova::ENVELOPE_NAMES,
    singles: &SUPERNOVA_SOURCES,
    macros: false,
    is_target: |index| sounder_supernova::MOD_TARGETS.contains(&index),
};

/// The Mod kit of the plugin Mono.
pub static MONO_KIT: SynthKit = SynthKit {
    first_lfo: sounder_mono::FIRST_KIT_LFO,
    first_envelope: sounder_mono::FIRST_KIT_ENVELOPE,
    envelopes: &sounder_mono::ENVELOPE_NAMES,
    singles: &COMMON_SOURCES,
    macros: false,
    is_target: |index| sounder_mono::MOD_TARGETS.contains(&index),
};

/// The Mod kit of the plugin FM6: the LFO of the synth is LFO 1, all
/// envelopes are kit envelopes.
pub static FM6_KIT: SynthKit = SynthKit {
    first_lfo: sounder_fm6::FIRST_KIT_LFO,
    first_envelope: sounder_fm6::FIRST_KIT_ENVELOPE,
    envelopes: &[],
    singles: &COMMON_SOURCES,
    macros: false,
    is_target: |index| sounder_fm6::MOD_TARGETS.contains(&index),
};

/// The single sources of Workstation: the note and the controllers.
const WORKSTATION_SOURCES: [Source; 6] = [
    Source::Velocity,
    Source::Key,
    Source::ModWheel,
    Source::Aftertouch,
    Source::PitchBend,
    Source::Random,
];

/// The Mod kit of the plugin Workstation: the routes modulate the voices of
/// the Edit program.
pub static WORKSTATION_KIT: SynthKit = SynthKit {
    first_lfo: sounder_workstation::FIRST_KIT_LFO,
    first_envelope: sounder_workstation::FIRST_KIT_ENVELOPE,
    envelopes: &sounder_workstation::ENVELOPE_NAMES,
    singles: &WORKSTATION_SOURCES,
    macros: false,
    is_target: |index| sounder_workstation::MOD_TARGETS.contains(&index),
};

/// Give the Mod kit of an instrument of `kind` with the plugin `plugin`, or
/// `None` for an instrument without the kit.
pub fn synth_kit(kind: InstrumentKind, plugin: Option<&PluginRef>) -> Option<&'static SynthKit> {
    match (kind, plugin.map(|p| p.id.as_str())) {
        (InstrumentKind::Synth2, None) => Some(&SYNTH2_KIT),
        (_, Some(sounder_supernova::ID)) => Some(&SUPERNOVA_KIT),
        (_, Some(sounder_mono::ID)) => Some(&MONO_KIT),
        (_, Some(sounder_fm6::ID)) => Some(&FM6_KIT),
        (_, Some(sounder_workstation::ID)) => Some(&WORKSTATION_KIT),
        _ => None,
    }
}

impl SynthKit {
    /// Tell if a route can modulate parameter `index`.
    pub fn is_target(&self, index: usize) -> bool {
        (self.is_target)(index)
    }

    /// Tell if the synth gives a value for `source`.
    pub fn has(&self, source: Source) -> bool {
        match source {
            Source::Off => false,
            Source::Lfo(_) | Source::Env(_) | Source::Lane(_) => true,
            Source::Macro(_) => self.macros,
            single => self.singles.contains(&single),
        }
    }

    /// Give the sources of the synth in index order.
    pub fn sources(&self) -> impl Iterator<Item = Source> + '_ {
        Source::all().filter(|source| self.has(*source))
    }

    /// Give the name of `source` in this synth: the names of its own
    /// envelopes (`Amp env`), else the name of the kit (`LFO 3`).
    pub fn source_name(&self, source: Source) -> &'static str {
        match source {
            Source::Env(n) => self
                .envelopes
                .get(usize::from(n))
                .copied()
                .unwrap_or_else(|| source.name()),
            other => other.name(),
        }
    }

    /// Give the source with the name `name`.
    ///
    /// # Errors
    ///
    /// Gives a message with the source names for an unknown name.
    pub fn parse_source(&self, name: &str) -> Result<Source, String> {
        self.sources()
            .find(|s| self.source_name(*s).eq_ignore_ascii_case(name.trim()))
            .or_else(|| Source::parse(name).filter(|s| self.has(*s)))
            .ok_or_else(|| {
                let names: Vec<&str> = self.sources().map(|s| self.source_name(s)).collect();
                format!(
                    "`{name}` is not a source. Use one of: {}.",
                    names.join(", ")
                )
            })
    }

    /// Check that a route can modulate `target`.
    ///
    /// # Errors
    ///
    /// Gives a message for a parameter that the synth does not modulate.
    pub fn check_target(&self, infos: &[ParamInfo], target: Target) -> Result<(), String> {
        match target {
            Target::Param(param) if !self.is_target(usize::from(param)) => Err(format!(
                "{} cannot have a modulation. Use a continuous parameter of the voice.",
                infos
                    .get(usize::from(param))
                    .map_or("This parameter", |i| i.name)
            )),
            _ => Ok(()),
        }
    }

    /// Make sure that the patch has the kit modulators that `source` reads: a
    /// route from LFO 5 gets LFOs 3 to 5 with the default settings.
    pub fn add_modulators(&self, mods: &mut ModPatch, source: Source) {
        match source {
            Source::Lfo(n) if usize::from(n) >= self.first_lfo => {
                let count = usize::from(n) + 1 - self.first_lfo;
                if mods.lfos.len() < count {
                    mods.lfos.resize(count, LfoDef::default());
                }
            }
            Source::Env(n) if usize::from(n) >= self.first_envelope => {
                let count = usize::from(n) + 1 - self.first_envelope;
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
                // The names of `synth_patch_read` (`Free`, `OneShot`) are correct too.
                s.mode = match value.to_lowercase().as_str() {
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
pub fn describe_route(
    kit: &SynthKit,
    infos: &[ParamInfo],
    routes: &[Route],
    index: usize,
) -> String {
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
        kit.source_name(route.source),
        route.amount * 100.0
    );
    if route.bipolar {
        text.push_str(", bipolar");
    }
    if route.curve != 0.0 {
        text.push_str(&format!(", curve {:+.2}", route.curve));
    }
    if route.aux != Source::Off {
        text.push_str(&format!(", aux {}", kit.source_name(route.aux)));
    }
    if !route.on {
        text.push_str(", off");
    }
    text
}

/// The Mod kit of an instrument and where it keeps its patch.
pub struct ModPlace<'a> {
    /// The patch.
    pub mods: Cow<'a, ModPatch>,
    /// The parameters of the instrument.
    pub infos: &'static [ParamInfo],
    /// What the synth has.
    pub kit: &'static SynthKit,
    /// The plugin instance of a plugin, or `None` for Synth v2.
    plugin: Option<Owner>,
}

impl Controller {
    /// Give the Mod kit of the instrument of `owner`: the patch, the
    /// parameters and the kit of the synth.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or has no Mod kit.
    pub fn mods(&self, owner: ModOwner) -> Result<ModPlace<'_>, String> {
        let (kind, plugin, mods, infos, plugin_owner) = match owner {
            ModOwner::Track(track) => {
                let instrument = self
                    .project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
                (
                    instrument.kind,
                    instrument.plugin.as_ref(),
                    &instrument.mods,
                    instrument_model_params(instrument),
                    Some(Owner::Instrument(track)),
                )
            }
            ModOwner::Chain(track, chain) => {
                let instrument = self
                    .project
                    .rack(RackOwner::Instrument(track))
                    .and_then(|r| r.chains.get(chain))
                    .and_then(|c| c.instrument.as_ref())
                    .ok_or_else(|| format!("The {owner} has no instrument."))?;
                let infos = match &instrument.plugin {
                    Some(plugin) => sounder_engine::plugin_params(plugin),
                    None => sounder_engine::instrument_params(instrument.kind),
                };
                let plugin_owner = instrument.id.map(Owner::Chain);
                (
                    instrument.kind,
                    instrument.plugin.as_ref(),
                    &instrument.mods,
                    infos,
                    plugin_owner,
                )
            }
        };
        let kit = synth_kit(kind, plugin).ok_or_else(|| {
            format!(
                "The instrument of the {owner} has no Mod kit. Synth v2, Supernova, Mono, FM6 and Workstation have it."
            )
        })?;
        let mods = match plugin {
            Some(plugin) => Cow::Owned(
                plugin
                    .state
                    .as_deref()
                    .map(|state| decode_kit(&String::from_utf8_lossy(state)))
                    .unwrap_or_default(),
            ),
            None => Cow::Borrowed(mods),
        };
        Ok(ModPlace {
            mods,
            infos,
            kit,
            plugin: plugin.and(plugin_owner),
        })
    }

    /// Replace the Mod kit patch of the instrument of `owner` in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument has no Mod kit or a plugin cannot load the patch.
    pub fn set_mods(&mut self, owner: ModOwner, mods: ModPatch) -> Result<(), String> {
        let mods = mods.normalized();
        let place = self.mods(owner)?;
        if *place.mods == mods {
            return Ok(());
        }
        let edits = mods.diff(&place.mods);
        // Fast changes of the values of the same routes give one undo step.
        let merge = (mods.routes.len() == place.mods.routes.len()).then(|| format!("mods {owner}"));
        if let Some(plugin) = place.plugin {
            let state = self
                .plugin_state_with(plugin, |state| replace_kit(state, &mods))
                .map_err(|e| format!("The plugin cannot load the routes: {e}."))?;
            self.checkpoint("Modulation", merge.as_deref());
            if let Some(plugin_ref) = self.plugin_ref_mut(plugin) {
                plugin_ref.state = Some(state);
            }
            return Ok(());
        }
        self.checkpoint("Modulation", merge.as_deref());
        match owner {
            ModOwner::Track(track) => {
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
            }
            ModOwner::Chain(track, chain) => {
                if let Some(instrument) = self
                    .project
                    .rack_mut(RackOwner::Instrument(track))
                    .and_then(|r| r.chains.get_mut(chain))
                    .and_then(|c| c.instrument.as_mut())
                {
                    instrument.mods = mods;
                }
                // The chain instruments have no command: a new graph moves the voices.
                self.rebuild_graph();
            }
        }
        Ok(())
    }

    /// Give the state of the plugin of `plugin` with the change `edit` (a
    /// new kit or wavetable line) and the parameter values of the project,
    /// and load the change into the plugin if the plugin runs.
    ///
    /// The state comes from the running plugin (it has the newest values),
    /// else from the model. The running plugin keeps the values that
    /// automation gives it now.
    ///
    /// # Errors
    ///
    /// Gives the message of the plugin if it cannot load the new state.
    pub(super) fn plugin_state_with(
        &mut self,
        plugin: Owner,
        edit: impl Fn(&str) -> String,
    ) -> Result<Vec<u8>, String> {
        let edit = |state: &[u8]| edit(&String::from_utf8_lossy(state)).into_bytes();
        let running = self.plugins.status(plugin).is_some();
        if running && let Some(live) = self.plugins.live_state(plugin) {
            let base = self.base_plugin_state(plugin);
            self.plugins
                .load_preset_state(plugin, &edit(&live))
                .map_err(|e| e.to_string())?;
            return Ok(edit(&base.unwrap_or(live)));
        }
        let state = self
            .plugin_ref(plugin)
            .and_then(|p| p.state.clone())
            .unwrap_or_else(|| sounder_synths::params::STATE_HEADER.as_bytes().to_vec());
        let state = edit(&state);
        if running {
            self.plugins
                .load_preset_state(plugin, &state)
                .map_err(|e| e.to_string())?;
        }
        Ok(state)
    }

    /// Load the Mod kit patch and the wavetables of the model into each
    /// running plugin whose kit or tables are not the same (after an undo
    /// or a redo).
    pub(super) fn sync_plugin_kits(&mut self) {
        let mut owners = Vec::new();
        for track in self.project.tracks() {
            let Some(instrument) = &track.instrument else {
                continue;
            };
            owners.push(ModOwner::Track(track.id));
            if let Some(rack) = &instrument.rack {
                owners.extend((0..rack.chains.len()).map(|chain| ModOwner::Chain(track.id, chain)));
            }
        }
        for owner in owners {
            let Ok(place) = self.mods(owner) else {
                continue;
            };
            let Some(plugin) = place.plugin else {
                continue;
            };
            let mods = place.mods.into_owned();
            let waves = self.waves(owner).map(Cow::into_owned).unwrap_or_default();
            let Some(live) = self.plugins.live_state(plugin) else {
                continue;
            };
            let live = String::from_utf8_lossy(&live);
            if decode_kit(&live) == mods && decode_waves(&live) == waves {
                continue;
            }
            let edit = |state: &str| replace_waves(&replace_kit(state, &mods), &waves);
            if let Err(error) = self.plugin_state_with(plugin, edit) {
                self.notice(
                    super::NoticeKind::Error,
                    format!("The plugin cannot load the routes and the tables: {error}."),
                );
            }
        }
    }

    /// Add a route to the instrument of `owner`. Give the index of the route.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument has no Mod kit, the synth does not
    /// modulate the target or the route list is full.
    pub fn add_mod_route(&mut self, owner: ModOwner, route: Route) -> Result<usize, String> {
        let place = self.mods(owner)?;
        place.kit.check_target(place.infos, route.target)?;
        if !place.kit.has(route.source) {
            return Err(format!("This synth has no source {}.", route.source.name()));
        }
        let mut mods = place.mods.into_owned();
        place.kit.add_modulators(&mut mods, route.source);
        place.kit.add_modulators(&mut mods, route.aux);
        let index = mods
            .add_route(route)
            .ok_or("The route list is full. Remove a route first.")?;
        self.set_mods(owner, mods)?;
        Ok(index)
    }

    /// Change route `index` of the instrument of `owner` with `change`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument has no Mod kit or no route `index`.
    pub fn change_mod_route(
        &mut self,
        owner: ModOwner,
        index: usize,
        change: impl FnOnce(&mut Route),
    ) -> Result<(), String> {
        let place = self.mods(owner)?;
        let kit = place.kit;
        let mut mods = place.mods.into_owned();
        let route = mods
            .routes
            .get_mut(index)
            .ok_or_else(|| format!("Route {} does not exist.", index + 1))?;
        change(route);
        let route = *route;
        kit.add_modulators(&mut mods, route.source);
        kit.add_modulators(&mut mods, route.aux);
        self.set_mods(owner, mods)
    }

    /// Change the settings of a modulator of the kit with `key=value` pairs.
    /// `number` is the number of the modulator in the synth, from 1: for
    /// Synth v2 LFO 3 to 8, Env 4 to 6 and lane 1 to 4. A new number adds
    /// the modulators up to it.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument has no Mod kit, the number is not a
    /// kit modulator or a setting is not correct.
    pub fn set_mod_modulator(
        &mut self,
        owner: ModOwner,
        modulator: Modulator,
        number: usize,
        settings: &[(String, String)],
    ) -> Result<(), String> {
        let place = self.mods(owner)?;
        let kit = place.kit;
        let mut mods = place.mods.into_owned();
        let wrong = |name: &str, first: usize, last: usize| {
            format!("Use {name} {first} to {last}: the others are not in the Mod kit.")
        };
        match modulator {
            Modulator::Lfo => {
                let index = number
                    .checked_sub(kit.first_lfo + 1)
                    .filter(|i| *i < MAX_LFOS - kit.first_lfo)
                    .ok_or_else(|| wrong("LFO", kit.first_lfo + 1, MAX_LFOS))?;
                kit.add_modulators(&mut mods, Source::Lfo((number - 1) as u8));
                set_lfo(&mut mods.lfos[index], settings)?;
            }
            Modulator::Env => {
                let index = number
                    .checked_sub(kit.first_envelope + 1)
                    .filter(|i| *i < MAX_ENVELOPES - kit.first_envelope)
                    .ok_or_else(|| wrong("Env", kit.first_envelope + 1, MAX_ENVELOPES))?;
                kit.add_modulators(&mut mods, Source::Env((number - 1) as u8));
                set_envelope(&mut mods.envelopes[index], settings)?;
            }
            Modulator::Lane => {
                let index = number
                    .checked_sub(1)
                    .filter(|i| *i < MAX_LANES)
                    .ok_or_else(|| wrong("lane", 1, MAX_LANES))?;
                kit.add_modulators(&mut mods, Source::Lane(index as u8));
                set_lane(&mut mods.lanes[index], settings)?;
            }
        }
        self.set_mods(owner, mods)
    }

    /// Remove route `index` of the instrument of `owner`, and the routes that modulate it.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument has no Mod kit or no route `index`.
    pub fn remove_mod_route(&mut self, owner: ModOwner, index: usize) -> Result<(), String> {
        let mut mods = self.mods(owner)?.mods.into_owned();
        if index >= mods.routes.len() {
            return Err(format!("Route {} does not exist.", index + 1));
        }
        mods.remove_route(index);
        self.set_mods(owner, mods)
    }
}

#[cfg(test)]
mod tests {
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
        let empty =
            std::env::temp_dir().join(format!("sounder-test-plugin-kit-{}", std::process::id()));
        let mut c = offline_controller();
        c.plugins
            .set_catalog(catalog::scan(&[empty], &Scanner::InProcess, None, false));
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
}
