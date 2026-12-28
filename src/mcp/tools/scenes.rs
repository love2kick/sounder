//! The tools of the Session view: launch, stop and the settings of a scene.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::TrackId;

use crate::console;
use crate::controller::Controller;

/// The input of `launch`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LaunchArgs {
    /// The scene (1 is the first scene). Only `in_order` works without it.
    pub scene: Option<usize>,
    /// Launch only the slot of this track. Leave it out to launch the whole scene.
    pub track: Option<u32>,
    /// `true`: play the scenes in order, from `scene` on, or on from the scene that plays. Each
    /// scene plays its length and its repeats, and the last one stops the playback. `false`: end
    /// the order: the scene that plays goes on in a loop.
    pub in_order: Option<bool>,
}

/// The input of `stop_clips`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StopArgs {
    /// Stop only this track. Leave it out to stop all session clips.
    pub track: Option<u32>,
}

/// The input of `scene_set`. Only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneSetArgs {
    /// The scene (1 is the first scene).
    pub scene: usize,
    /// A new name.
    pub name: Option<String>,
    /// The tempo in BPM that a launch of the scene sets, or 0 for none.
    pub tempo: Option<f64>,
    /// The time signature that a launch of the scene sets, like `3/4`, or `off`.
    pub signature: Option<String>,
    /// The length of the scene in bars (1 to 128): new clips and recordings get it. 0: the
    /// length of its longest clip (the default). It cuts no clip.
    pub bars: Option<u32>,
    /// How many times the scene plays in order and in the song (1 to 32).
    pub repeats: Option<u32>,
}

pub(in crate::mcp) fn scene_set(c: &mut Controller, args: SceneSetArgs) -> Result<Value, String> {
    let count = c.project().scenes().len();
    let scene = args
        .scene
        .checked_sub(1)
        .filter(|scene| *scene < count)
        .ok_or_else(|| {
            format!(
                "Scene {} does not exist. The project has {count} scenes.",
                args.scene
            )
        })?;
    if args.name.is_none()
        && args.tempo.is_none()
        && args.signature.is_none()
        && args.bars.is_none()
        && args.repeats.is_none()
    {
        return Err("Give `name`, `tempo`, `signature`, `bars` or `repeats`.".into());
    }
    if let Some(repeats) = args.repeats {
        c.set_scene_repeats(scene, repeats)?;
    }
    if let Some(bars) = args.bars {
        c.set_scene_bars(scene, (bars != 0).then_some(bars))?;
    }
    if let Some(name) = args.name {
        c.rename_scene(scene, &name)?;
    }
    if let Some(tempo) = args.tempo {
        c.set_scene_tempo(scene, (tempo != 0.0).then_some(tempo))?;
    }
    if let Some(text) = args.signature {
        let signature = match text.trim() {
            "off" | "" => None,
            text => Some(console::parse_signature(text)?),
        };
        c.set_scene_signature(scene, signature)?;
    }
    Ok(scene_json(c, scene))
}

/// Give the settings of a scene as JSON.
pub(super) fn scene_json(c: &Controller, scene: usize) -> Value {
    let Some(model) = c.project().scenes().get(scene) else {
        return Value::Null;
    };
    json!({
        "scene": scene + 1,
        "name": model.name,
        "tempo": model.tempo,
        "signature": model
            .time_signature()
            .map(|s| format!("{}/{}", s.numerator(), s.denominator())),
        "bars": c.line_bars(scene),
        "bars_auto": model.bars.is_none(),
        "repeats": model.repeat_count(),
    })
}

pub(in crate::mcp) fn launch(c: &mut Controller, args: LaunchArgs) -> Result<Value, String> {
    let scenes = c.project().scenes().len();
    let scene = args.scene;
    if scene.is_some_and(|scene| scene == 0 || scene > scenes) {
        return Err(format!("The scene must be 1 to {scenes}."));
    }
    match (args.in_order, args.track) {
        (Some(_), Some(_)) => return Err("`in_order` plays full scenes: leave out `track`.".into()),
        (Some(true), None) => {
            c.play_lines(scene.map(|scene| scene - 1))?;
            return Ok(json!(
                "The scenes play in order. The arrangement is silent. The last scene stops the playback."
            ));
        }
        (Some(false), None) => {
            c.leave_line_order();
            return Ok(json!(
                "The order ends. The scene that plays goes on in a loop."
            ));
        }
        (None, _) => {}
    }
    let scene = scene.ok_or("Give `scene`, or `in_order`.")?;
    match args.track {
        Some(track) => {
            c.project()
                .track(TrackId(track))
                .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
            let filled = c.project().slot(TrackId(track), scene - 1).is_some();
            if !c.launch_slot(TrackId(track), scene - 1) {
                return Ok(json!("The clip plays already. It goes on."));
            }
            c.release_slot(TrackId(track), scene - 1);
            if !filled {
                return Ok(json!("The slot is empty: the track stops."));
            }
        }
        None if !c.settings().playing && !c.line_starts(scene - 1) => {
            return Err(format!(
                "Scene {} has no clips: nothing starts. Add a clip to it first.",
                scene
            ));
        }
        None => c.launch_scene(scene - 1)?,
    }
    Ok(json!(
        "Launched. Only the clips of the Session grid play, the arrangement is silent."
    ))
}
