//! The tools of the tracks.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_core::level::db_to_gain;
use sounder_engine::{ChannelParam, ChannelTarget, TrackId};

use crate::console;
use crate::controller::{Controller, InstrumentChoice, NewTrack};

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
