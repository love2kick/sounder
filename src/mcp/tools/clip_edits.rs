//! The tools of the groove, the warp and the length of a clip.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_model::{ClipId, GrooveAmounts, TimelineContent};

use crate::controller::{ClipRef, Controller};
use crate::mcp::args::{beats, clip_ref, in_range};
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "clip_groove",
            about: "Play a MIDI clip with a groove of the groove pool, or remove its groove. The notes do not change.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ClipGrooveArgs| clip_groove(c, args)),
        },
        Tool {
            name: "clip_warp",
            about: "Let an audio clip (a timeline clip or a session slot) follow the project tempo: turn warp on or off, set the original tempo of the audio or the length in bars, and the warp mode. `quantize` puts the hits of a timeline clip on a grid with warp markers. `project_info` gives the warp of each audio clip.",
            answer: "`warp_bpm`, `quantized_hits`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ClipWarpArgs| clip_warp(c, args)),
        },
        Tool {
            name: "clip_stretch",
            about: "Stretch a timeline clip with its content: the notes, the clip envelopes and the loop of a MIDI clip, or the warp of an audio clip. An audio clip without warp gets warp. The start stays.",
            answer: "`clip`, `start_beat`, `end_beat`, `warp_bpm`, `warp_turned_on`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ClipStretchArgs| clip_stretch(c, args)),
        },
    ]
}

/// The input of `clip_groove`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipGrooveArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// The groove of the groove pool (1 is the first). Leave it out to remove the groove.
    pub groove: Option<usize>,
    /// How much of the groove timing applies, in percent (default 100).
    pub timing_percent: Option<f32>,
    /// How much of the groove velocity applies, in percent (default 100).
    pub velocity_percent: Option<f32>,
}

/// The warp mode of an audio clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WarpModeArg {
    /// Cut at the transients. Good for drums.
    Beats,
    /// Keep the pitch. Good for a melody.
    Tones,
    /// Grains. Good for pads.
    Texture,
    /// Like a tape: the pitch follows the tempo.
    RePitch,
    /// A phase vocoder. Good for full mixes.
    Complex,
}

/// The input of `clip_warp`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipWarpArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// `true` turns warp on with the tempo of the audio, `false` turns it off.
    pub warp: Option<bool>,
    /// The original tempo of the audio in BPM (20 to 999). Turns warp on.
    pub bpm: Option<f64>,
    /// The warp mode.
    pub mode: Option<WarpModeArg>,
    /// Turn warp on so that the content of the clip is this many bars long
    /// (the bar rule). Use it when the audio has no clear beat.
    pub bars: Option<f64>,
    /// Put the hits of a timeline clip on this grid with warp markers. Turns warp on.
    pub quantize: Option<AudioGridArg>,
    /// How far each hit moves to its grid step with `quantize`, from 0 to 100 %. The default is 100.
    pub strength: Option<f64>,
}

/// The grid of `clip_warp.quantize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
pub enum AudioGridArg {
    /// Quarter notes.
    #[serde(rename = "1/4")]
    Quarter,
    /// Eighth notes.
    #[serde(rename = "1/8")]
    Eighth,
    /// Sixteenth notes.
    #[serde(rename = "1/16")]
    Sixteenth,
    /// Thirty-second notes.
    #[serde(rename = "1/32")]
    ThirtySecond,
}

/// The input of `clip_stretch`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipStretchArgs {
    /// The number of a timeline clip.
    pub clip: u32,
    /// The new length as a factor of the old one: 0.5 is half as long (double speed).
    pub factor: f64,
}

/// Give the warp mode of a tool argument.
pub(super) fn warp_mode(mode: WarpModeArg) -> sounder_model::WarpMode {
    match mode {
        WarpModeArg::Beats => sounder_model::WarpMode::Beats,
        WarpModeArg::Tones => sounder_model::WarpMode::Tones,
        WarpModeArg::Texture => sounder_model::WarpMode::Texture,
        WarpModeArg::RePitch => sounder_model::WarpMode::RePitch,
        WarpModeArg::Complex => sounder_model::WarpMode::Complex,
    }
}

pub(in crate::mcp) fn clip_groove(
    c: &mut Controller,
    args: ClipGrooveArgs,
) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    let index = args
        .groove
        .map(|n| n.checked_sub(1).ok_or("Grooves start at 1."))
        .transpose()?;
    let amounts = GrooveAmounts {
        quantize: 0.0,
        timing: in_range(
            "timing_percent",
            args.timing_percent.unwrap_or(100.0),
            0.0..=100.0,
        )? / 100.0,
        velocity: in_range(
            "velocity_percent",
            args.velocity_percent.unwrap_or(100.0),
            0.0..=100.0,
        )? / 100.0,
    };
    c.set_live_groove(clip, index, amounts)?;
    Ok(json!("Done."))
}

pub(in crate::mcp) fn clip_stretch(
    c: &mut Controller,
    args: ClipStretchArgs,
) -> Result<Value, String> {
    let id = ClipId(args.clip);
    let warp = |c: &Controller| match c.project().clip(id).map(|(_, clip)| &clip.content) {
        Some(TimelineContent::Audio(audio)) => audio.warp,
        _ => None,
    };
    let before = warp(c);
    c.stretch_clip(id, args.factor)?;
    let (_, clip) = c.project().clip(id).ok_or("The clip is gone.")?;
    Ok(json!({
        "clip": args.clip,
        "start_beat": beats(clip.start()),
        "end_beat": beats(clip.end_on(&c.tempo_timeline_48k())),
        "warp_bpm": warp(c),
        "warp_turned_on": before.is_none() && warp(c).is_some(),
    }))
}

pub(in crate::mcp) fn clip_warp(c: &mut Controller, args: ClipWarpArgs) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    if args.warp.is_none()
        && args.bpm.is_none()
        && args.mode.is_none()
        && args.bars.is_none()
        && args.quantize.is_none()
    {
        return Err("Give `warp`, `bpm`, `bars`, `mode` or `quantize`.".into());
    }
    if args.warp == Some(false) && (args.bpm.is_some() || args.bars.is_some()) {
        return Err("Give `bpm` or `bars` only with warp on.".into());
    }
    if args.bpm.is_some() && args.bars.is_some() {
        return Err("Give `bpm` or `bars`, not both.".into());
    }
    if args.strength.is_some() && args.quantize.is_none() {
        return Err("Give `strength` only with `quantize`.".into());
    }
    if let Some(mode) = args.mode {
        let mode = warp_mode(mode);
        match clip {
            ClipRef::Timeline(id) => c.set_warp_mode(id, mode)?,
            ClipRef::Slot(track, scene) => c.set_slot_warp_mode(track, scene, mode)?,
        }
    }
    if let Some(bars) = args.bars {
        let bpm = c.set_warp_bars(clip, bars)?;
        return quantize(c, clip, &args)
            .map(|hits| json!({ "warp_bpm": bpm, "quantized_hits": hits }));
    }
    if args.quantize.is_some() && args.warp.is_none() && args.bpm.is_none() {
        let hits = quantize(c, clip, &args)?;
        return Ok(json!({ "quantized_hits": hits }));
    }
    let warp = match (args.warp, args.bpm) {
        (_, Some(bpm)) => Some(Some(bpm)),
        (Some(false), None) => Some(None),
        (Some(true), None) => {
            let bpm = match clip {
                ClipRef::Timeline(id) => c.turn_warp_on(id)?,
                ClipRef::Slot(track, scene) => c.turn_slot_warp_on(track, scene)?,
            };
            return Ok(json!({ "warp_bpm": bpm }));
        }
        (None, None) => None,
    };
    if let Some(bpm) = warp {
        match clip {
            ClipRef::Timeline(id) => c.set_warp(id, bpm)?,
            ClipRef::Slot(track, scene) => c.set_slot_warp(track, scene, bpm)?,
        }
    }
    if args.quantize.is_some() {
        let hits = quantize(c, clip, &args)?;
        return Ok(json!({ "quantized_hits": hits }));
    }
    Ok(json!("Done."))
}

/// Run the `quantize` part of `clip_warp`: give the number of hits on the
/// grid, or `None` without `quantize`.
fn quantize(
    c: &mut Controller,
    clip: ClipRef,
    args: &ClipWarpArgs,
) -> Result<Option<usize>, String> {
    let Some(grid) = args.quantize else {
        return Ok(None);
    };
    let ClipRef::Timeline(id) = clip else {
        return Err("`quantize` is for timeline clips. Slot clips have no warp markers.".into());
    };
    let strength = args.strength.unwrap_or(100.0);
    if !(0.0..=100.0).contains(&strength) {
        return Err("`strength` must be 0 to 100.".into());
    }
    let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    let step = match grid {
        AudioGridArg::Quarter => quarter,
        AudioGridArg::Eighth => quarter / 2.0,
        AudioGridArg::Sixteenth => quarter / 4.0,
        AudioGridArg::ThirtySecond => quarter / 8.0,
    };
    c.quantize_audio(id, step, (strength / 100.0) as f32)
        .map(Some)
}
