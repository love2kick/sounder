//! MIDI learn and the key map.

use sounder_engine::{DeviceId, TrackId};
use sounder_model::LearnTarget;

use super::args::{
    SceneChoice, parse_device, parse_param_index, parse_scene, parse_scene_choice, parse_target,
    parse_track,
};
use super::{Access, Line, Subject};
use crate::controller::{self, Controller};

/// The help lines of the scene buttons.
pub(super) const HELP_SCENE: &str =
    "  learnscene <SCENE>|selected|up|down  Connect the next MIDI button to a scene launch or
                      to the scene selection.
";

/// The help line of the device parameters.
pub(super) const HELP_DEVICE: &str =
    "  learnfx <DEVICE> <N>     Connect the next MIDI controller to parameter N of a device.
";

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  learn <TRACK> <N>   Connect the next MIDI controller to instrument parameter N.
  learn off           Stop the wait of MIDI learn.
  learned             Show the MIDI learn connections.
Key map and control:
  mapkey <KEY> scene <SCENE>|selected|up|down  Connect a computer key to a scene button.
  mapkey <KEY> slot <TRACK> <SCENE>   Connect a key to the launch of a clip slot.
  mapkey <KEY> mute|solo <CHANNEL>    Connect a key to the mute or the solo of a channel.
  mapkey <KEY> fx <DEVICE> <N>        Connect a key to parameter N of a device (lowest
                      and highest value). KEY is a key name, for example `Q` or `F5`.
  unmapkey <KEY>      Remove the mappings of a key.
  keys                Show the key mappings.
  presskey <KEY>      Act as if the key was pressed in the window.
";

/// A command of MIDI learn and the key map.
#[derive(Debug, Clone, PartialEq)]
pub enum LearnCommand {
    /// Connect the next MIDI button to a scene target.
    LearnScene(SceneChoice),
    /// Connect the next MIDI controller to a device parameter.
    LearnFx(DeviceId, usize),
    /// Connect the next MIDI controller to an instrument parameter (track, parameter index).
    Learn(TrackId, usize),
    /// Stop the wait of MIDI learn.
    LearnOff,
    /// Show the MIDI learn connections.
    Learned,
    /// Connect a computer key to a target.
    MapKey(String, LearnTarget),
    /// Remove the mappings of a key.
    UnmapKey(String),
    /// Show the key mappings.
    Keys,
    /// Act as if a key was pressed in the window.
    PressKey(String),
}

impl Subject for LearnCommand {
    const WORDS: &'static [&'static str] = &[
        "learnfx",
        "learnscene",
        "learn",
        "learned",
        "mapkey",
        "unmapkey",
        "keys",
        "presskey",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("learnfx", [device, index]) => {
                Self::LearnFx(parse_device(device)?, parse_param_index(index)?)
            }
            ("learnscene", [scene]) => Self::LearnScene(parse_scene_choice(scene)?),
            ("learn", ["off"]) => Self::LearnOff,
            ("learn", [track, index]) => {
                Self::Learn(parse_track(track)?, parse_param_index(index)?)
            }
            ("learned", []) => Self::Learned,
            ("mapkey", [key, kind, rest @ ..]) => {
                Self::MapKey(parse_key(key)?, parse_key_target(kind, rest)?)
            }
            ("unmapkey", [key]) => Self::UnmapKey(parse_key(key)?),
            ("keys", []) => Self::Keys,
            ("presskey", [key]) => Self::PressKey(parse_key(key)?),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::LearnScene(choice) => learn_scene(controller, choice),
            Self::LearnFx(id, index) => learn_device(controller, id, index),
            Self::Learn(track, index) => learn_param(controller, track, index),
            Self::LearnOff => {
                controller.cancel_learn();
                Ok(())
            }
            Self::Learned => show_learned(controller),
            Self::MapKey(key, target) => {
                controller.start_key_learn(target);
                controller.press_key(&key);
                Ok(())
            }
            Self::UnmapKey(key) => unmap_key(controller, key),
            Self::Keys => show_keys(controller),
            Self::PressKey(key) => {
                if !controller.press_key(&key) {
                    say!("The key {key} has no mapping.");
                }
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::LearnScene(_)
            | Self::LearnFx(..)
            | Self::Learn(..)
            | Self::LearnOff
            | Self::Learned
            | Self::MapKey(..)
            | Self::UnmapKey(_)
            | Self::Keys
            | Self::PressKey(_) => Access::Free,
        }
    }
}

/// Wait for the MIDI button of a scene target.
fn learn_scene(controller: &mut Controller, choice: SceneChoice) -> Result<(), String> {
    let target = match choice {
        SceneChoice::Index(scene) => controller::LearnTarget::LaunchScene(scene),
        SceneChoice::Selected => controller::LearnTarget::LaunchSelectedScene,
        SceneChoice::Up => controller::LearnTarget::SceneUp,
        SceneChoice::Down => controller::LearnTarget::SceneDown,
    };
    controller.start_learn(target);
    say!(
        "Press a MIDI button for the {}.",
        controller.control_name(target)
    );
    Ok(())
}

/// Wait for the MIDI controller of a device parameter.
fn learn_device(controller: &mut Controller, id: DeviceId, index: usize) -> Result<(), String> {
    match controller.device_param_list(id) {
        Some(params) if index < params.len() => {
            controller.start_learn(controller::LearnTarget::Device(id, index));
            say!("Move a MIDI controller. `learn off` stops the wait.");
            Ok(())
        }
        Some(_) => Err(format!("Device {id} has no parameter {}.", index + 1)),
        None => Err(format!("Device {id} is gone. Select another device.")),
    }
}

/// Wait for the MIDI controller of an instrument parameter.
fn learn_param(controller: &mut Controller, track: TrackId, index: usize) -> Result<(), String> {
    let target = controller::LearnTarget::Instrument(track, index);
    controller.start_learn(target);
    say!(
        "Move a MIDI controller for the {}.",
        controller.control_name(target)
    );
    Ok(())
}

/// Show the MIDI learn connections.
fn show_learned(controller: &Controller) -> Result<(), String> {
    if controller.learned().is_empty() {
        say!("No MIDI learn connections.");
    }
    for ((channel, cc), target) in controller.learned() {
        let name = controller.control_name(*target);
        say!("CC {cc} (channel {}) controls the {name}.", channel + 1);
    }
    Ok(())
}

/// Remove the mappings of a key.
fn unmap_key(controller: &mut Controller, key: String) -> Result<(), String> {
    let targets: Vec<_> = controller
        .key_mappings()
        .iter()
        .filter(|(k, _)| *k == key)
        .map(|(_, t)| *t)
        .collect();
    for target in &targets {
        controller.forget_key(*target);
    }
    if targets.is_empty() {
        Err(format!("The key {key} has no mapping."))
    } else {
        Ok(())
    }
}

/// Show the key map.
fn show_keys(controller: &Controller) -> Result<(), String> {
    if controller.key_mappings().is_empty() {
        say!("No key mappings.");
    }
    for (key, target) in controller.key_mappings() {
        say!(
            "Key {key} controls the {}.",
            controller.control_name(*target)
        );
    }
    Ok(())
}

/// Read a key name as `egui` names it, for example `q` (gives `Q`) or `F5`.
fn parse_key(value: &str) -> Result<String, String> {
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
fn parse_key_target(kind: &str, words: &[&str]) -> Result<LearnTarget, String> {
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
