//! The tools that add, remove and bypass devices.

use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_dsp::param::ParamInfo;
use sounder_engine::{ChannelTarget, DeviceId, ReturnId, TrackId};
use sounder_plugin::Owner;

use crate::browser;
use crate::controller::{Controller, Place};
use crate::mcp::agent::Files;
use crate::mcp::args::{ParamOwner, params_of};
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "device_add",
            about: "Add a browser item: an instrument, an effect, a preset, a kit or a sample, to a track, a return track, the master, a slot or a drum pad. Gives the new devices. A preset that goes into a device that exists (the instrument of `track`, or `replace_device`) gives `preset`: the device, the preset name and the changed parameters with the old and the new value (at most 20). A preset for another instrument goes to a new track: `preset` names the new track and the changes from the start values, and `note` tells it.",
            answer: "`new_devices` (list of `device`, `name`), `new_tracks`, `preset`, `note`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|agent, c, args: DeviceAddArgs| device_add(&mut agent.files, c, &args)),
        },
        Tool {
            name: "device_remove",
            about: "Remove a device.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: DeviceArgs| {
                c.remove_device(DeviceId(args.device))?;
                Ok(json!("The device is removed."))
            }),
        },
        Tool {
            name: "device_bypass",
            about: "Turn the bypass of a device on or off.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: DeviceArgs| {
                c.set_device_bypass(DeviceId(args.device), args.bypass.unwrap_or(true))?;
                Ok(json!("Done."))
            }),
        },
    ]
}

/// The input of `device_add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeviceAddArgs {
    /// The browser key of the item (from `browser_search`), for example `effect:reverb`,
    /// `effect:convolution`, `instrument:drums`, `instrument:external` or `preset:...`.
    pub key: String,
    /// The track. An instrument replaces the instrument of a MIDI track.
    pub track: Option<u32>,
    /// A return track (`r1`) or `master` instead of a track.
    pub channel: Option<String>,
    /// The position in the device chain (1 is the first). Leave it out for the end.
    pub position: Option<usize>,
    /// Put a sample into the session slot of this scene of `track`.
    pub scene: Option<usize>,
    /// Put a sample or an effect on this drum pad of `track` (1 is the first pad).
    pub pad: Option<usize>,
    /// Replace this device (hot-swap), or load a preset into it.
    pub replace_device: Option<u32>,
}

/// A device.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeviceArgs {
    /// The device number.
    pub device: u32,
    /// For `device_bypass`: turn the bypass on (the device does nothing) or off.
    pub bypass: Option<bool>,
}

/// Add a browser item.
fn device_add(
    files: &mut Files,
    c: &mut Controller,
    args: &DeviceAddArgs,
) -> Result<Value, String> {
    let item = files
        .catalog(c)
        .find(&args.key)
        .map(|e| e.item.clone())
        .ok_or_else(|| {
            format!(
                "No browser entry has the key `{}`. Use browser_search.",
                args.key
            )
        })?;
    let place = device_place(args)?;
    let before = all_devices(c);
    let tracks_before: Vec<TrackId> = c.project().tracks().iter().map(|t| t.id).collect();
    // A preset changes the values of a device that exists: keep them to
    // tell the agent what changed.
    let preset_owner = match (&item, args.replace_device, args.track) {
        (browser::BrowserItem::Preset { .. }, Some(device), _) => {
            Some(ParamOwner::Device(DeviceId(device)))
        }
        (browser::BrowserItem::Preset { .. }, None, Some(track))
            if args.scene.is_none() && args.pad.is_none() =>
        {
            Some(ParamOwner::Instrument(TrackId(track)))
        }
        _ => None,
    };
    let values_before = preset_owner.and_then(|owner| params_of(c, owner).ok());
    c.use_item(&item, place)?;
    let devices: Vec<Value> = all_devices(c)
        .into_iter()
        .filter(|d| !before.contains(d))
        .map(|(id, channel, name)| json!({ "device": id.0, "channel": channel, "name": name }))
        .collect();
    let new_tracks: Vec<u32> = c
        .project()
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|id| !tracks_before.contains(id))
        .map(|id| id.0)
        .collect();
    let mut answer = json!({ "new_devices": devices, "new_tracks": new_tracks });
    let browser::BrowserItem::Preset { path, .. } = &item else {
        return Ok(answer);
    };
    match (preset_owner, new_tracks.first()) {
        // The preset is for another instrument: Sounder put it on a new
        // track. Compare the new instrument with its start values.
        (Some(ParamOwner::Instrument(_)), Some(&track)) => {
            let owner = ParamOwner::Instrument(TrackId(track));
            if let Ok((infos, new)) = params_of(c, owner) {
                let old: Vec<f32> = infos.iter().map(|i| i.default).collect();
                answer["preset"] = preset_answer(c, owner, path, infos, &old, &new);
                answer["note"] = json!(format!(
                    "Track {} has another instrument. The preset is on the new track {track}.",
                    args.track.unwrap_or_default()
                ));
            }
        }
        (Some(owner), _) if devices.is_empty() => {
            if let (Some((infos, old)), Ok((_, new))) = (values_before, params_of(c, owner)) {
                answer["preset"] = preset_answer(c, owner, path, infos, &old, &new);
            }
        }
        _ => {}
    }
    Ok(answer)
}

/// Give the place of `device_add`.
pub(in crate::mcp) fn device_place(args: &DeviceAddArgs) -> Result<Place, String> {
    if let Some(device) = args.replace_device {
        return Ok(Place::Replace(Owner::Device(DeviceId(device))));
    }
    let position = args.position.map(|p| p.saturating_sub(1));
    match (args.track, args.channel.as_deref(), args.scene, args.pad) {
        (Some(track), None, Some(scene), None) if scene >= 1 => {
            Ok(Place::Slot(TrackId(track), scene - 1))
        }
        (Some(track), None, None, Some(pad)) if pad >= 1 => Ok(Place::Pad(TrackId(track), pad - 1)),
        (Some(track), None, None, None) => {
            Ok(Place::Chain(ChannelTarget::Track(TrackId(track)), position))
        }
        (None, Some("master"), None, None) => Ok(Place::Chain(ChannelTarget::Master, position)),
        (None, Some(text), None, None) => {
            let id = text
                .strip_prefix('r')
                .and_then(|n| n.parse().ok())
                .ok_or_else(|| {
                    format!(
                        "`{text}` is not a channel. Use `master` or a return track such as `r1`."
                    )
                })?;
            Ok(Place::Chain(ChannelTarget::Return(ReturnId(id)), position))
        }
        (None, None, None, None) => Ok(Place::NewTrack),
        _ => Err(
            "Give `track` (with `scene`, `pad` or `position`), or `channel`, or `replace_device`."
                .into(),
        ),
    }
}

/// Give all devices of the tracks, the return tracks and the master: ID, channel and name.
fn all_devices(c: &Controller) -> Vec<(DeviceId, String, String)> {
    let project = c.project();
    let mut list: Vec<(DeviceId, String, String)> = Vec::new();
    let mut add = |channel: String, devices: &[sounder_model::DeviceModel]| {
        list.extend(
            devices
                .iter()
                .map(|d| (d.id, channel.clone(), d.name().into_owned())),
        );
    };
    for track in project.tracks() {
        add(track.id.to_string(), &track.devices);
    }
    for ret in project.returns() {
        add(ret.id.to_string(), &ret.devices);
    }
    add(
        "master".into(),
        project.devices(ChannelTarget::Master).unwrap_or_default(),
    );
    list
}

/// The most changed parameters that the answer of a preset lists.
const MAX_PRESET_CHANGES: usize = 20;

/// Give the answer part of a preset that went into the device `owner`: the
/// preset name, the device and the parameters that changed (old and new
/// text, at most [`MAX_PRESET_CHANGES`]).
fn preset_answer(
    c: &Controller,
    owner: ParamOwner,
    path: &Path,
    infos: &[ParamInfo],
    old: &[f32],
    new: &[f32],
) -> Value {
    let changed: Vec<Value> = infos
        .iter()
        .zip(old.iter().zip(new))
        .filter(|(info, (a, b))| info.format(**a) != info.format(**b))
        .map(|(info, (a, b))| json!({ "param": info.name, "old": info.format(*a), "new": info.format(*b) }))
        .collect();
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut answer = json!({
        "name": name,
        "changed_count": changed.len(),
        "changed": changed.into_iter().take(MAX_PRESET_CHANGES).collect::<Vec<_>>(),
    });
    match owner {
        ParamOwner::Instrument(track) => {
            answer["track"] = json!(track.0);
            answer["device"] = json!(
                c.project()
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .map_or_else(String::new, |i| match &i.plugin {
                        Some(plugin) => plugin.name.clone(),
                        None => browser::instrument_name(i.kind).to_owned(),
                    })
            );
        }
        ParamOwner::Device(id) => {
            answer["device_id"] = json!(id.0);
            let device = c.project().device(id).map(|d| d.name().into_owned());
            answer["device"] = json!(device.or_else(|| c.chain_instrument_label(id)));
        }
    }
    answer
}
