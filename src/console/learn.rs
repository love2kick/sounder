//! MIDI learn and the key map.

use sounder_model::LearnTarget;

use super::args::{
    SceneChoice, parse_device, parse_param_index, parse_scene, parse_scene_choice, parse_target,
    parse_track,
};

/// Read a key name as `egui` names it, for example `q` (gives `Q`) or `F5`.
pub(super) fn parse_key(value: &str) -> Result<String, String> {
    let name = if value.chars().count() == 1 {
        value.to_uppercase()
    } else {
        value.to_owned()
    };
    eframe::egui::Key::from_name(&name)
        .map(|key| key.name().to_owned())
        .ok_or_else(|| format!("`{value}` is not a key name. Use for example `Q`, `5` or `F5`."))
}

/// Read the target of `mapkey`: `scene <SCENE>`, `slot <TRACK> <SCENE>`,
/// `mute <CHANNEL>`, `solo <CHANNEL>` or `fx <DEVICE> <N>`.
pub(super) fn parse_key_target(kind: &str, words: &[&str]) -> Result<LearnTarget, String> {
    Ok(match (kind, words) {
        ("scene", [scene]) => match parse_scene_choice(scene)? {
            SceneChoice::Index(scene) => LearnTarget::LaunchScene(scene),
            SceneChoice::Selected => LearnTarget::LaunchSelectedScene,
            SceneChoice::Up => LearnTarget::SceneUp,
            SceneChoice::Down => LearnTarget::SceneDown,
        },
        ("slot", [track, scene]) => {
            LearnTarget::LaunchSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("mute", [channel]) => LearnTarget::Mute(parse_target(channel)?),
        ("solo", [channel]) => LearnTarget::Solo(parse_target(channel)?),
        ("fx", [device, index]) => {
            LearnTarget::Device(parse_device(device)?, parse_param_index(index)?)
        }
        _ => {
            return Err(
                "The target must be `scene <SCENE>`, `slot <TRACK> <SCENE>`, `mute <CHANNEL>`, \
                 `solo <CHANNEL>` or `fx <DEVICE> <N>`."
                    .into(),
            );
        }
    })
}
