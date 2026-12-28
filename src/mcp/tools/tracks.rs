//! The tools of the tracks.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_core::level::db_to_gain;
use sounder_engine::{ChannelParam, ChannelTarget, TrackId};

use crate::browser::BrowserItem;
use crate::console;
use crate::controller::{Controller, InstrumentChoice, NewTrack, RenderMode};
use crate::mcp::agent::Files;
use crate::mcp::args::NoArgs;
use crate::mcp::ears::request::check_render_length;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};
use crate::project_io::{ExportContent, ExportRange};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "track_add",
            about: "Add an audio or MIDI track at the end, or next to the track `after` in its group. \
             Gives the track number and its group.",
            answer: "`track` (the number), `group` (the number of its group track, or null)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackAddArgs| track_add(c, args)),
        },
        Tool {
            name: "track_remove",
            about: "Remove a track with its clips and devices.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackArgs| {
                c.remove_track(TrackId(args.track))?;
                Ok(json!("The track is removed."))
            }),
        },
        Tool {
            name: "track_freeze",
            about: "Freeze a MIDI track to audio: the instrument and its effects render, the track becomes \
             an audio track, and each MIDI clip becomes an audio clip at the same start (the clip \
             and the tail of its sound, no silence). Session MIDI clips become audio slots. The \
             render runs in the background: `project_info` gives `rendering` while it runs and \
             `frozen` for the track after it. `track_unfreeze` gives the instrument back.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackArgs| render_track(c, &args, RenderMode::Freeze)),
        },
        Tool {
            name: "freeze_all",
            about: "Freeze each MIDI track to audio like `track_freeze`, with renders at the same time, \
             as one undo step. Read `rendering` in `project_info`.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, _: NoArgs| freeze_all(c)),
        },
        Tool {
            name: "track_unfreeze",
            about: "Give a frozen track its instrument, effects and MIDI clips back. The edits of the \
             audio clips after the freeze go away.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackArgs| {
                c.unfreeze(TrackId(args.track))?;
                Ok(json!("The track has its instrument again."))
            }),
        },
        Tool {
            name: "track_flatten",
            about: "Convert a track to audio for good, like `track_freeze` but with no way back to MIDI. \
             Runs in the background like `track_freeze`.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackArgs| render_track(c, &args, RenderMode::Flatten)),
        },
        Tool {
            name: "track_bounce",
            about: "Render a track after its effects to a new audio track after it and mute the track. \
             Runs in the background like `track_freeze`.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackArgs| render_track(c, &args, RenderMode::Bounce)),
        },
        Tool {
            name: "track_preset_save",
            about: "Save a track as a preset for other projects: the instrument, the devices, the color, \
             the volume, the pan, the sends and the routing, without clips and automation.",
            answer: "`key` (the browser key)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackPresetSaveArgs| {
                let path = c.save_track_preset(TrackId(args.track), &args.name)?;
                Ok(json!({ "key": BrowserItem::Track(path).key() }))
            }),
        },
        Tool {
            name: "track_preset_load",
            about: "Add the track of a track preset, factory or user. Sends and routing go to the tracks \
             with the same names. `messages` tells what this project does not have.",
            answer: "`track` (the number), `group` (the number of its group track, or null)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|agent, c, args: TrackPresetLoadArgs| {
                track_preset_load(&mut agent.files, c, &args)
            }),
        },
        Tool {
            name: "bounce_range",
            about: "Render a range of tracks after their effects, before the fader, to an audio track \
             below each track with the same fader, pan and sends, as one undo step. `in_place` \
             removes the clips of the range from the source, so the song sounds the same. Runs in \
             the background like `track_freeze`.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: BounceRangeArgs| bounce_range(c, &args)),
        },
        Tool {
            name: "track_set",
            about: "Change the name, mute, solo, arm, volume or pan of a track, or the mute and solo of a drum pad (`pad`).",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TrackSetArgs| track_set(c, args)),
        },
    ]
}

/// Freeze, flatten or bounce a track in the background.
fn render_track(c: &mut Controller, args: &TrackArgs, mode: RenderMode) -> Result<Value, String> {
    c.render_track(TrackId(args.track), mode)?;
    Ok(json!(
        "The render runs in the background. Read `rendering` in project_info: \
         the track is ready when it is false."
    ))
}

/// Freeze all MIDI tracks in the background.
fn freeze_all(c: &mut Controller) -> Result<Value, String> {
    let count = c.freeze_all_midi()?;
    Ok(json!(format!(
        "The freeze of {count} MIDI tracks runs in the background. Read `rendering` \
         in project_info: the tracks are ready when it is false."
    )))
}

/// Add the track of a track preset.
fn track_preset_load(
    files: &mut Files,
    c: &mut Controller,
    args: &TrackPresetLoadArgs,
) -> Result<Value, String> {
    // An agent can save a preset and load it at once.
    let path = match files.new_catalog(c).find(&args.key).map(|e| &e.item) {
        Some(BrowserItem::Track(path)) => path.clone(),
        _ => {
            return Err(format!(
                "`{}` is not a track preset. Use browser_search with the category \
                 tracks.",
                args.key
            ));
        }
    };
    let id = c.add_track_preset(&path, args.after.map(TrackId))?;
    Ok(new_track_answer(c, id))
}

/// Render a range of tracks to audio tracks in the background.
fn bounce_range(c: &mut Controller, args: &BounceRangeArgs) -> Result<Value, String> {
    let tracks: Vec<TrackId> = args.tracks.iter().map(|t| TrackId(*t)).collect();
    let range = ExportRange::parse(&args.range)
        .filter(|r| *r != ExportRange::Arrangement)
        .ok_or("The range is bars, for example `5-8`, or `loop`.")?;
    let (in_place, tail) = (args.in_place.unwrap_or(false), args.tail.unwrap_or(true));
    check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let count = c.bounce_export_range(&tracks, range, in_place, tail)?;
    Ok(json!(format!(
        "The bounce runs in the background (tracks: {count}). Read `rendering` in \
         project_info: the audio is ready when it is false."
    )))
}

/// The kind of a new track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    /// An audio track.
    Audio,
    /// A MIDI track with an instrument.
    Midi,
}

/// The input of `track_add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackAddArgs {
    /// The kind of the track.
    pub kind: TrackKind,
    /// The instrument of a MIDI track: `synth` (the default), `classic`, `sampler`, `drums`,
    /// `rack`, `external` (a hardware synth on a MIDI port and an audio input), or a browser
    /// key such as `plugin:org.sounder.mono`.
    pub instrument: Option<String>,
    /// The name of the track.
    pub name: Option<String>,
    /// The track number that the new track goes next to, in the same group. On a group
    /// track it becomes the last track of the group. Without it, the track goes to the end.
    pub after: Option<u32>,
    /// With `after`: `false` puts the track after the group, in no group. The default is `true`.
    pub in_group: Option<bool>,
}

/// A track.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackArgs {
    /// The track number.
    pub track: u32,
}

/// The input of `track_preset_save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackPresetSaveArgs {
    /// The track number.
    pub track: u32,
    /// The name of the preset. A user preset with the same name is replaced.
    pub name: String,
}

/// The input of `track_preset_load`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackPresetLoadArgs {
    /// The key of the track preset from `browser_search` (category `tracks`).
    pub key: String,
    /// The track number that the new track goes next to, in the same group. On a group
    /// track it becomes the last track of the group. Without it, the track goes to the end.
    pub after: Option<u32>,
}

/// The input of `bounce_range`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BounceRangeArgs {
    /// The track numbers.
    pub tracks: Vec<u32>,
    /// The range: bars, for example `5-8`, or `loop`.
    pub range: String,
    /// `true` puts the audio in the place of the clips of the range. `false`
    /// (the default) does not change the source, and the new track is muted.
    pub in_place: Option<bool>,
    /// Keep the note ends, the reverb and the delay after the range, at most
    /// 10 seconds (default `true`).
    pub tail: Option<bool>,
}

/// The input of `track_set`. Only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackSetArgs {
    /// The track number.
    pub track: u32,
    /// The new name.
    pub name: Option<String>,
    /// Mute the track (or the drum pad).
    pub mute: Option<bool>,
    /// Solo the track (or the drum pad: then only the pads with a solo play).
    pub solo: Option<bool>,
    /// `mute` and `solo` are for this pad of the drum machine of the track (1 to 16),
    /// not for the track. Exports and renders follow them. No other field with it.
    pub pad: Option<usize>,
    /// Arm the track for recording.
    pub arm: Option<bool>,
    /// The volume in dB (-70 to 6).
    pub volume_db: Option<f32>,
    /// The pan from -1 (left) to 1 (right).
    pub pan: Option<f32>,
}

/// Give the answer for a new track: its number and its group.
pub(in crate::mcp) fn new_track_answer(c: &Controller, id: TrackId) -> Value {
    json!({ "track": id.0, "group": c.project().group_of(id).map(|g| g.0) })
}

pub(in crate::mcp) fn track_add(c: &mut Controller, args: TrackAddArgs) -> Result<Value, String> {
    let new = match args.kind {
        TrackKind::Audio if args.instrument.is_some() => {
            return Err("An audio track has no instrument.".into());
        }
        TrackKind::Audio => NewTrack::Audio,
        TrackKind::Midi => NewTrack::Midi(Some(instrument_choice(args.instrument.as_deref())?)),
    };
    let after = args.after.map(TrackId);
    let place = match (after, args.in_group) {
        (Some(after), Some(false)) => c.place_outside_groups(after)?,
        _ => c.place_next_to(after)?,
    };
    let id = c.add_track_at(new, &place)?;
    if let Some(name) = &args.name {
        c.rename_track(id, name)?;
    }
    Ok(new_track_answer(c, id))
}

/// Read an instrument: a console name (`synth`, `drums`) or a browser key.
fn instrument_choice(text: Option<&str>) -> Result<InstrumentChoice, String> {
    let text = text.unwrap_or("synth");
    if let Some(id) = text.strip_prefix("plugin:") {
        return Ok(InstrumentChoice::Plugin(id.to_owned()));
    }
    let name = text.strip_prefix("instrument:").unwrap_or(text);
    let kind = console::parse_instrument(name)?.ok_or("Give an instrument for a MIDI track.")?;
    Ok(InstrumentChoice::Builtin(kind))
}

pub(in crate::mcp) fn track_set(c: &mut Controller, args: TrackSetArgs) -> Result<Value, String> {
    let track = TrackId(args.track);
    c.project()
        .track(track)
        .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
    if let Some(pad) = args.pad {
        return pad_set(c, track, pad, &args);
    }
    let target = ChannelTarget::Track(track);
    if let Some(name) = &args.name {
        c.rename_track(track, name)?;
    }
    if let Some(mute) = args.mute {
        c.set_channel(target, ChannelParam::Mute(mute))?;
    }
    if let Some(solo) = args.solo {
        c.set_channel(target, ChannelParam::Solo(solo))?;
    }
    if let Some(arm) = args.arm {
        c.set_armed(track, arm)?;
    }
    if let Some(volume) = args.volume_db {
        if !(-70.0..=6.0).contains(&volume) {
            return Err("The volume must be -70 to 6 dB.".into());
        }
        c.set_channel(target, ChannelParam::Volume(db_to_gain(volume)))?;
    }
    if let Some(pan) = args.pan {
        if !(-1.0..=1.0).contains(&pan) {
            return Err("The pan must be -1 to 1.".into());
        }
        c.set_channel(target, ChannelParam::Pan(pan))?;
    }
    Ok(json!("Done."))
}

/// Set the mute and the solo of a drum pad (from 1) of a track.
fn pad_set(
    c: &mut Controller,
    track: TrackId,
    pad: usize,
    args: &TrackSetArgs,
) -> Result<Value, String> {
    if args.name.is_some() || args.arm.is_some() || args.volume_db.is_some() || args.pan.is_some() {
        return Err("With `pad`, give only `mute` and `solo`. \
                    `param_set` sets the level and the pan of a pad."
            .into());
    }
    if args.mute.is_none() && args.solo.is_none() {
        return Err("Give `mute` or `solo` for the pad.".into());
    }
    let index = pad.checked_sub(1).ok_or("Pads are 1 to 16.")?;
    if let Some(mute) = args.mute {
        c.set_pad_mute(track, index, mute)?;
    }
    if let Some(solo) = args.solo {
        c.set_pad_solo(track, index, solo)?;
    }
    Ok(json!("Done."))
}
