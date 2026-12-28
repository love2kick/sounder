//! The tools of what a track plays: a sample, an input, the chain of a rack.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::TrackId;
use sounder_model::Monitor;

use super::clip_edits::{WarpModeArg, warp_mode};
use crate::console;
use crate::controller::Controller;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "sampler_warp",
            about: "Make a sampler sample follow the project tempo with its pitch (warp), or play at its own speed.",
            answer: "`track`, `sample`, `warp` (`bpm`, `mode`)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: SamplerWarpArgs| sampler_warp(c, args)),
        },
        Tool {
            name: "track_input",
            about: "Set when a track plays its input (monitor), let an armed audio track record the master output (resampling), or let a MIDI track play the notes of another MIDI track.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackInputArgs| track_input(c, args)),
        },
        Tool {
            name: "chain_instrument",
            about: "Set the instrument of a chain of an instrument rack: a built-in synth, the sampler, a plugin, or none.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ChainInstrumentArgs| chain_instrument(c, args)),
        },
    ]
}

/// The input of `sampler_warp`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SamplerWarpArgs {
    /// The MIDI track with the sampler.
    pub track: u32,
    /// The sample (1 is the first sample, the default).
    pub sample: Option<usize>,
    /// `true`: the sample follows the project tempo with its own tempo (from
    /// the file name, the beat or the length). `false`: it plays at its own speed.
    pub on: Option<bool>,
    /// The original tempo of the sample in BPM (turns warp on).
    pub bpm: Option<f64>,
    /// The warp mode.
    pub mode: Option<WarpModeArg>,
}

/// When a track plays its input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MonitorMode {
    /// Always, also when the track is not armed.
    In,
    /// Only when the track is armed, or when the keys play it (the selected
    /// MIDI track of the window).
    Auto,
    /// Never. An armed track records the input but does not play it.
    Off,
}

/// The input of `track_input`. Only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackInputArgs {
    /// The track.
    pub track: u32,
    /// When the track plays its input.
    pub monitor: Option<MonitorMode>,
    /// `true`: an audio track records the master output (resampling). `false` stops it.
    pub resample_master: Option<bool>,
    /// A MIDI track plays the notes of this MIDI track, after its MIDI effects (two
    /// instruments from one keyboard). 0 plays the MIDI ports again.
    pub midi_from_track: Option<u32>,
}

/// The input of `chain_instrument`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChainInstrumentArgs {
    /// The MIDI track with the instrument rack.
    pub track: u32,
    /// The chain (1 is the first chain).
    pub chain: usize,
    /// `synth`, `classic`, `sampler`, `none`, or a plugin ID from `browser_search`
    /// (for example `org.sounder.mono`).
    pub instrument: String,
}

pub(in crate::mcp) fn sampler_warp(
    c: &mut Controller,
    args: SamplerWarpArgs,
) -> Result<Value, String> {
    let track = TrackId(args.track);
    let index = args
        .sample
        .unwrap_or(1)
        .checked_sub(1)
        .ok_or("`sample` starts at 1.")?;
    let current = c
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .and_then(|i| i.sample(index))
        .and_then(|s| s.warp);
    let mode = args.mode.map(warp_mode);
    match (args.on, args.bpm) {
        (Some(false), _) => c.set_sample_warp(track, index, None)?,
        (_, Some(bpm)) => {
            let mode = mode.or(current.map(|w| w.mode)).unwrap_or_default();
            c.set_sample_warp(
                track,
                index,
                Some(sounder_model::SampleWarp { tempo: bpm, mode }),
            )?;
        }
        (Some(true), None) if current.is_none() => {
            c.turn_sample_warp_on(track, index)?;
        }
        _ => {}
    }
    if let (Some(mode), Some(warp)) = (
        mode,
        c.project()
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .and_then(|i| i.sample(index))
            .and_then(|s| s.warp),
    ) && warp.mode != mode
    {
        c.set_sample_warp(
            track,
            index,
            Some(sounder_model::SampleWarp { mode, ..warp }),
        )?;
    }
    let warp = c
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .and_then(|i| i.sample(index))
        .and_then(|s| s.warp);
    Ok(json!({
        "track": track.0,
        "sample": index + 1,
        "warp": warp.map(|w| json!({ "bpm": w.tempo, "mode": w.mode.name() })),
    }))
}

pub(in crate::mcp) fn track_input(
    c: &mut Controller,
    args: TrackInputArgs,
) -> Result<Value, String> {
    let track = TrackId(args.track);
    if args.monitor.is_none() && args.resample_master.is_none() && args.midi_from_track.is_none() {
        return Err("Give `monitor`, `resample_master` or `midi_from_track`.".into());
    }
    if let Some(mode) = args.monitor {
        c.set_monitor(
            track,
            match mode {
                MonitorMode::In => Monitor::In,
                MonitorMode::Auto => Monitor::Auto,
                MonitorMode::Off => Monitor::Off,
            },
        )?;
    }
    if let Some(on) = args.resample_master {
        c.set_resample(track, on)?;
    }
    if let Some(source) = args.midi_from_track {
        let mut route = c
            .project()
            .track(track)
            .ok_or_else(|| format!("Track {track} does not exist."))?
            .midi_input
            .clone();
        route.track = (source != 0).then_some(TrackId(source));
        c.set_midi_input(track, route)?;
    }
    Ok(json!("Done."))
}

pub(in crate::mcp) fn chain_instrument(
    c: &mut Controller,
    args: ChainInstrumentArgs,
) -> Result<Value, String> {
    let track = TrackId(args.track);
    let chain = args.chain.checked_sub(1).ok_or("Chains start at 1.")?;
    match console::parse_instrument(&args.instrument) {
        Ok(kind) => c.set_chain_instrument(track, chain, kind)?,
        Err(_) if args.instrument.contains('.') => {
            c.set_chain_plugin(track, chain, &args.instrument)?;
        }
        Err(message) => return Err(message),
    }
    Ok(json!("Done."))
}
