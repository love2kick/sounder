//! The parameters and the values of a synth that most likely close the gap to the reference.

use serde_json::{Value, json};
use sounder_dsp::param::ParamInfo;
use sounder_dsp::synth2::Fx;
use sounder_engine::TrackId;
use sounder_model::InstrumentModel;
use sounder_modkit::EnvDef;

use crate::controller::Controller;
use crate::mcp::paths::AgentPath;
use crate::mcp::synth::MoveBase;

/// The most parameter suggestions.
const MAX_SUGGESTIONS: usize = 6;

/// What the subject needs to come near the reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Need {
    Brighter,
    Darker,
    SharperAttack,
    SofterAttack,
    MoreNoise,
    LessNoise,
    Wider,
    Narrower,
}

impl Need {
    /// The parameter words of this need, and if the value goes up.
    fn params(self) -> (&'static [&'static str], bool) {
        match self {
            Self::Brighter => (&["cutoff", "drive"], true),
            Self::Darker => (&["cutoff"], false),
            Self::SharperAttack => (&["attack"], false),
            Self::SofterAttack => (&["attack"], true),
            Self::MoreNoise => (&["noise"], true),
            Self::LessNoise => (&["noise"], false),
            Self::Wider => (&["unison voices", "detune", "spread", "width"], true),
            Self::Narrower => (&["unison voices", "detune", "spread", "width"], false),
        }
    }

    /// The reason for people.
    fn reason(self) -> &'static str {
        match self {
            Self::Brighter => "darker than the reference",
            Self::Darker => "brighter than the reference",
            Self::SharperAttack => "a softer attack than the reference",
            Self::SofterAttack => "a sharper attack than the reference",
            Self::MoreNoise => "cleaner than the reference",
            Self::LessNoise => "noisier than the reference",
            Self::Wider => "narrower than the reference",
            Self::Narrower => "wider than the reference",
        }
    }
}

/// A parameter that a suggestion can name.
pub(super) struct Knob {
    /// The owner for the answer: `{"track": n}`, `{"device": n}` or `{"preset": name}`.
    pub(super) owner: Value,
    pub(super) info: &'static ParamInfo,
    pub(super) value: f32,
    /// Tells if the knob is of the instrument (the attack and the noise
    /// are only there: a compressor attack is another thing).
    pub(super) instrument: bool,
}

/// Give the knobs of an instrument model for `owner`.
pub(super) fn instrument_knobs(model: &InstrumentModel, owner: &Value) -> Vec<Knob> {
    let infos = sounder_engine::instrument_model_params(model);
    infos
        .iter()
        .enumerate()
        .map(|(i, info)| Knob {
            owner: owner.clone(),
            info,
            value: model.params.get(i).copied().unwrap_or(info.default),
            instrument: true,
        })
        .collect()
}

/// Give the knobs of the instrument and the devices of a track.
pub(super) fn track_knobs(c: &Controller, track: TrackId) -> Vec<Knob> {
    let Some(t) = c.project().track(track) else {
        return Vec::new();
    };
    let mut knobs = t.instrument.as_ref().map_or_else(Vec::new, |model| {
        instrument_knobs(model, &json!({ "track": track.0 }))
    });
    for device in &t.devices {
        let infos = sounder_engine::model_params(device);
        knobs.extend(infos.iter().enumerate().map(|(i, info)| Knob {
            owner: json!({ "device": device.id.0, "device_name": device.name() }),
            info,
            value: device.params.get(i).copied().unwrap_or(info.default),
            instrument: false,
        }));
    }
    knobs
}

/// Tell if a knob is a parameter for the word of a need: its name has the
/// word, it is not a parameter of a modulator, and the attack and the noise
/// are parameters of the instrument (a compressor attack is another thing).
fn knob_fits(knob: &Knob, word: &str) -> bool {
    let name = knob.info.name.to_lowercase();
    let modulator = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let other = match word {
        // The attack of a filter, a pitch or a mod envelope is not the attack of the sound.
        "attack" => modulator(&["filter", "mod", "lfo", "pitch"]),
        _ => modulator(&["filter env", "mod env", "lfo"]),
    };
    let instrument_only = matches!(word, "attack" | "noise" | "unison voices");
    let stepped_ok = knob.info.steps.is_empty() || word == "unison voices";
    name.contains(word) && !other && stepped_ok && (knob.instrument || !instrument_only)
}

/// Give the parameters that most likely close the gaps: for each need (the
/// largest gap first) at most two parameters whose name has a word of the
/// need and that are not at their limit in the needed direction.
pub(super) fn suggestions(needs: &[(Need, f64)], knobs: &[Knob]) -> Vec<Value> {
    let mut list = Vec::new();
    for (need, _) in needs {
        let (words, up) = need.params();
        let fitting = words
            .iter()
            .flat_map(|word| knobs.iter().filter(move |k| knob_fits(k, word)))
            .filter(|k| {
                if up {
                    k.value < k.info.max - 1e-6
                } else {
                    k.value > k.info.min + 1e-6
                }
            })
            .take(2);
        for knob in fitting {
            let mut item = json!({
                "param": knob.info.name,
                "now": knob.info.format(knob.value),
                "direction": if up { "raise" } else { "lower" },
                "reason": need.reason(),
            });
            if let (Value::Object(map), Value::Object(owner)) = (&mut item, &knob.owner) {
                map.extend(owner.clone());
            }
            list.push(item);
        }
    }
    list.truncate(MAX_SUGGESTIONS);
    list
}

/// Change a parameter value in the direction of a need. `gap` is the size
/// of the gap (in octaves of the spectral centroid for the brightness): a
/// log parameter moves by the gap in octaves (0.5 to 3), a linear one by
/// 10 % to 40 % of its range, a whole number or a step by at least one.
fn nudge(info: &ParamInfo, value: f32, up: bool, gap: f32) -> f32 {
    let sign = if up { 1.0 } else { -1.0 };
    let new = if info.log && info.min > 0.0 {
        value.max(info.min) * 2f32.powf(sign * gap.clamp(0.5, 3.0))
    } else {
        value + sign * (0.1 + 0.3 * gap.clamp(0.0, 1.0)) * (info.max - info.min)
    };
    let new = if info.steps.is_empty() && info.unit != sounder_dsp::param::Unit::Integer {
        new
    } else if up {
        new.round().max(value + 1.0)
    } else {
        new.round().min(value - 1.0)
    };
    info.clamp(new)
}

/// The settings of the kit envelope that a "brighter" move puts on the
/// cutoff: a fast attack and a short decay to a low sustain.
const BRIGHT_ENVELOPE: EnvDef = EnvDef {
    delay: 0.0,
    attack: 0.003,
    hold: 0.0,
    decay: 0.35,
    sustain: 0.25,
    release: 0.3,
    attack_curve: 0.0,
    decay_curve: 0.0,
    release_curve: 0.0,
};

/// The most moves of one answer: `render_variants` takes 6 variants.
const MAX_MOVES: usize = 6;

/// Give the concrete moves for the synth of a track that most likely close
/// the gaps: for each need (the largest gap first) a new value of up to two
/// fitting parameters, and the effect chain or a kit envelope route of the
/// new synth features.
fn moves(base: &MoveBase, needs: &[(Need, f64)]) -> Vec<Value> {
    let knobs: Vec<(usize, Knob)> = base
        .infos
        .iter()
        .enumerate()
        .map(|(i, info)| {
            let knob = Knob {
                owner: Value::Null,
                info,
                value: base.value(i),
                instrument: true,
            };
            (i, knob)
        })
        .collect();
    let mut list = Vec::new();
    for &(need, gap) in needs {
        let (words, up) = need.params();
        let fitting = words
            .iter()
            .flat_map(|word| knobs.iter().filter(move |(_, k)| knob_fits(k, word)))
            .filter_map(|(i, k)| {
                let value = nudge(k.info, k.value, up, gap as f32);
                ((value - k.value).abs() > 1e-6).then_some((*i, value))
            })
            .take(2);
        for (index, value) in fitting {
            list.push(base.param_move(index, value, need.reason()));
        }
        let cutoff = knobs
            .iter()
            .find(|(_, k)| knob_fits(k, "cutoff"))
            .map(|(i, _)| *i);
        let extra = match need {
            Need::Brighter => vec![
                base.fx_move(Fx::Distortion, true, need.reason()),
                cutoff.and_then(|i| base.envelope_move(i, 0.35, BRIGHT_ENVELOPE, need.reason())),
            ],
            Need::Darker => vec![base.fx_move(Fx::Distortion, false, need.reason())],
            Need::Wider => vec![base.fx_move(Fx::Hyper, true, need.reason())],
            Need::Narrower => vec![base.fx_move(Fx::Hyper, false, need.reason())],
            _ => Vec::new(),
        };
        list.extend(extra.into_iter().flatten());
    }
    list.truncate(MAX_MOVES);
    list
}

/// Add the moves for the synth of a track and a ready `render_variants`
/// call with the moves as variants to the answer `value`.
pub(super) fn add_moves(
    value: &mut Value,
    base: &MoveBase,
    needs: &[(Need, f64)],
    reference: &AgentPath,
    range: Option<&str>,
) {
    let moves = moves(base, needs);
    if moves.is_empty() {
        return;
    }
    let mut patches: Vec<Value> = moves.iter().map(|m| m["patch"].clone()).collect();
    if patches.len() == 1 {
        // `render_variants` needs two variants: the second one changes nothing.
        patches.push(json!({ "label": "no change" }));
    }
    value["try"] = json!({
        "tool": "render_variants",
        "args": {
            "change": "patch",
            "track": base.track,
            "range": range.unwrap_or("all"),
            "values": patches,
            "reference": reference,
        },
    });
    value["moves"] = json!(moves);
}
