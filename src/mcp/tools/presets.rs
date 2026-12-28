//! The tools of the presets.

use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_dsp::param::ParamInfo;

use crate::mcp::checks;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "preset_info",
            about: "Give the facts of a preset without a render: the device, the tags, a description of the sound or the effect, and for built-in devices the parameters that differ from the defaults.",
            answer: "`name`, `device`, `factory`, `description`, `tags`, `changed` (list), `changed_count`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Reads,
            body: Body::now(|agent, c, args: PresetArgs| {
                preset_info(&agent.files.preset_path(c, &args.preset)?)
            }),
        },
        Tool {
            name: "preset_preview",
            about: "Render one note (or a chord) of an instrument preset in a project of its own and describe the sound in numbers and words: loudness, brightness (spectral centroid), tonal or noisy (flatness), attack, sustain, length of the tail, the pitch that sounds, pitch movement and stereo width. Use it to compare presets before `device_add`. The project does not change.",
            answer: "`preset`, `device`, `description`, `tags`, `file`, `played`, `silent`, `sound`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|agent, c, args: PreviewArgs, _| {
                let path = agent.files.preset_path(c, &args.preset)?;
                checks::preset_preview(c, path, &args)
            }),
        },
    ]
}

/// The input of `preset_info`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PresetArgs {
    /// The browser key of the preset (`preset:...` from `browser_search`).
    pub preset: String,
}

/// The input of `preset_preview`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewArgs {
    /// The browser key of an instrument preset (`preset:...` from `browser_search`).
    pub preset: String,
    /// The MIDI note (default: 36 for drums and basses, 60 for the rest).
    pub note: Option<u8>,
    /// Play a major triad on the note instead of one note.
    #[serde(default)]
    pub chord: bool,
    /// The length of the note in beats at 120 BPM (0.25 to 8, default 1).
    pub length_beats: Option<f64>,
}

/// Give the facts of a preset file for `preset_info`.
pub(in crate::mcp) fn preset_info(path: &Path) -> Result<Value, String> {
    let preset = crate::presets::read(path)?;
    let label = crate::presets::builtin_label(&preset.plugin_id);
    let params: Option<&[ParamInfo]> = label.and_then(|l| {
        sounder_model::InstrumentKind::parse(l)
            .map(sounder_engine::instrument_params)
            .or_else(|| sounder_model::DeviceKind::parse(l).map(sounder_engine::device_params))
    });
    let mut answer = json!({
        "name": preset.name,
        "device": label.map_or_else(|| preset.plugin_id.clone(), str::to_owned),
        "tags": crate::presets::all_tags(path, preset.tags.clone()),
        "description": crate::presets::description(path),
        "factory": crate::presets::factory_root().is_some_and(|root| path.starts_with(root)),
    });
    match (params, &preset.state) {
        (Some(params), Some(state)) => {
            let values = crate::presets::decode_values(params, state)?;
            let changed: Vec<Value> = params
                .iter()
                .zip(&values)
                .filter(|(info, v)| info.format(**v) != info.format(info.default))
                .map(|(info, v)| json!({ "param": info.name, "value": info.format(*v), "default": info.format(info.default) }))
                .collect();
            answer["changed_count"] = json!(changed.len());
            answer["changed"] = json!(changed);
        }
        _ => {
            answer["parameters"] = json!(
                "The preset holds the state of a plugin: read its parameters with params_read after device_add, or hear it with preset_preview."
            );
        }
    }
    if let Some(rack) = &preset.rack {
        answer["chains"] = json!(
            rack.chains
                .iter()
                .map(|chain| chain.name.clone())
                .collect::<Vec<_>>()
        );
    }
    Ok(answer)
}
