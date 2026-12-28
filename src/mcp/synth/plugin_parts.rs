//! The parts of `synth_patch_read` and `synth_patch_write` of phase 110:
//! `sequencer` (Mono: the note sequencer, a note lane of the Mod kit) and
//! `zones` (Workstation: the sample zones).

use serde::Deserialize;
use serde_json::{Value, json};
use sounder_core::zones::{ZoneDef, ZoneMap};
use sounder_modkit::performer::{DEFAULT_VELOCITY, MAX_NOTE, MAX_STEPS};
use sounder_modkit::{LaneDef, LaneMode, LaneSettings, ModPatch, Step};
use sounder_mono::index as mono;

use super::plan::Errors;

/// Give the `sequencer` part of a Mono: the switches and the steps of the
/// first note lane (`lane` is its number, `null` without a note lane).
pub fn sequencer_json(values: &[f32], mods: &ModPatch) -> Value {
    let value = |index: usize| values.get(index).copied().unwrap_or_default();
    let mut part = json!({
        "on": value(mono::SEQUENCER) >= 0.5,
        "hold": value(mono::SEQ_HOLD) >= 0.5,
        "lane": null,
    });
    let Some((n, lane)) = mods
        .lanes
        .iter()
        .enumerate()
        .find(|(_, l)| l.settings.mode == LaneMode::Notes)
    else {
        return part;
    };
    let length = usize::from(lane.settings.length);
    let steps: Vec<Value> = (0..length)
        .map(|i| {
            let step = lane.steps.get(i).copied().unwrap_or_default();
            json!({
                "note": step.note,
                "gate": step.gate,
                "velocity": step.velocity,
                "slide": step.glide,
                "accent": step.accent,
            })
        })
        .collect();
    part["lane"] = json!(format!("Lane {}", n + 1));
    part["length"] = json!(length);
    part["sync"] = json!(lane.settings.sync);
    part["retrigger"] = json!(lane.settings.retrigger);
    part["steps"] = json!(steps);
    part
}

/// One step of `sequencer.steps` in a write.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepArg {
    /// Semitones from the key that plays the lane.
    #[serde(default)]
    note: i8,
    /// The note length as a part of the step, 0 for a rest.
    #[serde(default = "half")]
    gate: f32,
    #[serde(default = "default_velocity")]
    velocity: f32,
    #[serde(default)]
    slide: bool,
    #[serde(default)]
    accent: bool,
}

fn half() -> f32 {
    0.5
}

fn default_velocity() -> f32 {
    DEFAULT_VELOCITY
}

/// The `sequencer` part of a write.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SequencerArg {
    on: Option<bool>,
    hold: Option<bool>,
    steps: Option<Vec<StepArg>>,
    length: Option<u8>,
    sync: Option<f32>,
    retrigger: Option<bool>,
    /// The read gives the lane name: a write ignores it.
    #[serde(rename = "lane")]
    _lane: Option<Value>,
}

/// Read `sequencer` of a Mono: the switches go to `params`, the steps to
/// the first note lane of `mods` (a new lane if there is none). Give the
/// new Mod kit patch, or `None` if the lanes stay.
pub fn plan_sequencer(
    mods: &ModPatch,
    value: &Value,
    params: &mut Vec<(usize, f32)>,
    errors: &mut Errors,
) -> Option<ModPatch> {
    let arg: SequencerArg = match serde_json::from_value(value.clone()) {
        Ok(arg) => arg,
        Err(e) => {
            errors.add("sequencer", format!("{e}. Give `on`, `hold`, `steps` ({{note, gate, velocity, slide, accent}}), `length`, `sync` or `retrigger`."));
            return None;
        }
    };
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    if let Some(on) = arg.on {
        params.push((mono::SEQUENCER, flag(on)));
    }
    if let Some(hold) = arg.hold {
        params.push((mono::SEQ_HOLD, flag(hold)));
    }
    if arg.steps.is_none() && arg.length.is_none() && arg.sync.is_none() && arg.retrigger.is_none()
    {
        return None;
    }
    let mut new = mods.clone();
    let index = match new
        .lanes
        .iter()
        .position(|l| l.settings.mode == LaneMode::Notes)
    {
        Some(index) => index,
        None if new.lanes.len() < sounder_modkit::source::MAX_LANES => {
            new.lanes.push(LaneDef {
                settings: LaneSettings {
                    mode: LaneMode::Notes,
                    retrigger: false,
                    ..LaneSettings::default()
                },
                steps: Vec::new(),
            });
            new.lanes.len() - 1
        }
        None => {
            errors.add(
                "sequencer",
                "the Mod kit has 4 lanes and none is a note lane. Remove a lane in `mods.lanes`.",
            );
            return None;
        }
    };
    let lane = &mut new.lanes[index];
    if let Some(steps) = arg.steps {
        if steps.is_empty() || steps.len() > MAX_STEPS {
            errors.add("sequencer.steps", format!("give 1 to {MAX_STEPS} steps."));
            return None;
        }
        for (i, step) in steps.iter().enumerate() {
            if step.note.abs() > MAX_NOTE {
                errors.add(
                    &format!("sequencer.steps[{i}].note"),
                    format!("give -{MAX_NOTE} to {MAX_NOTE} semitones."),
                );
            }
        }
        lane.settings.length = steps.len() as u8;
        lane.steps = steps
            .iter()
            .map(|s| Step {
                velocity: s.velocity,
                ..Step::note(s.note, s.gate, s.slide, s.accent)
            })
            .collect();
    }
    if let Some(length) = arg.length {
        lane.settings.length = length;
        if lane.steps.len() < usize::from(length) {
            lane.steps.resize(usize::from(length), Step::default());
        }
    }
    if let Some(sync) = arg.sync {
        lane.settings.sync = sync;
    }
    if let Some(retrigger) = arg.retrigger {
        lane.settings.retrigger = retrigger;
    }
    Some(new.normalized())
}

/// Give the `zones` part of a Workstation: the zones without the samples.
pub fn zones_json(map: &ZoneMap) -> Value {
    let zones: Vec<Value> = map
        .zones
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let mut item = json!({
                "zone": i + 1,
                "name": z.name,
                "file": z.file,
                "root": z.root,
                "keys": [z.keys.0, z.keys.1],
                "velocities": [z.velocities.0, z.velocities.1],
                "tune": z.tune,
                "gain": z.gain,
                "loop": z.looped.map(|(s, e)| [s, e]),
                "group": z.group,
            });
            if let Some(data) = &z.data {
                item["embedded_seconds"] = json!(data.frames.len() as f32 / data.rate.max(1.0));
            }
            item
        })
        .collect();
    json!(zones)
}

/// One zone of `zones` in a write.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ZoneArg {
    /// Keep the sample (the file or the embedded audio) of zone N of the read.
    zone: Option<usize>,
    /// A WAV file in an allowed folder (the agent checks the path first).
    file: Option<String>,
    name: Option<String>,
    root: Option<u8>,
    keys: Option<(u8, u8)>,
    velocities: Option<(u8, u8)>,
    tune: Option<f32>,
    gain: Option<f32>,
    #[serde(rename = "loop")]
    looped: Option<Option<(u32, u32)>>,
    group: Option<u8>,
    /// The read tells the length of an embedded sample: a write ignores it.
    #[serde(rename = "embedded_seconds")]
    _embedded: Option<f32>,
}

/// Read `zones` of a Workstation: the new list of zones. Each zone takes a
/// `file` or keeps the sample of zone `zone` of `old`.
pub fn plan_zones(old: &ZoneMap, value: &Value, errors: &mut Errors) -> Option<ZoneMap> {
    let Some(list) = value.as_array() else {
        errors.add("zones", "give a list of zones.");
        return None;
    };
    let count = errors.0.len();
    let mut zones = Vec::new();
    for (i, item) in list.iter().enumerate() {
        let path = format!("zones[{i}]");
        let arg: ZoneArg = match serde_json::from_value(item.clone()) {
            Ok(arg) => arg,
            Err(e) => {
                errors.add(&path, e);
                continue;
            }
        };
        let base = match (&arg.file, arg.zone) {
            (Some(file), _) => ZoneDef {
                name: std::path::Path::new(file)
                    .file_stem()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
                file: Some(file.clone()),
                ..ZoneDef::default()
            },
            (None, Some(n)) => match old.zones.get(n.wrapping_sub(1)) {
                Some(zone) => zone.clone(),
                None => {
                    errors.add(
                        &path,
                        format!(
                            "no zone {n}: the Workstation has {} zones.",
                            old.zones.len()
                        ),
                    );
                    continue;
                }
            },
            (None, None) => {
                errors.add(
                    &path,
                    "give `file` (a WAV file) or `zone` (keep the sample of zone N).",
                );
                continue;
            }
        };
        zones.push(ZoneDef {
            name: arg.name.unwrap_or(base.name),
            root: arg.root.unwrap_or(base.root),
            keys: arg.keys.unwrap_or(base.keys),
            velocities: arg.velocities.unwrap_or(base.velocities),
            tune: arg.tune.unwrap_or(base.tune),
            gain: arg.gain.unwrap_or(base.gain),
            looped: arg.looped.unwrap_or(base.looped),
            group: arg.group.unwrap_or(base.group),
            ..base
        });
    }
    (errors.0.len() == count).then(|| ZoneMap { zones }.normalized())
}
