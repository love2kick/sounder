//! The Session view: launch and stop clips and scenes, the launch grid.

use sounder_engine::{Quantization, TrackId};

use super::args::{SceneChoice, parse_quantization, parse_scene, parse_scene_choice, parse_track};
use super::{Access, Line, Subject};
use crate::controller::Controller;
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Session (SCENE is a scene number from 1):
  session             Show the clip slots: tracks are columns, scenes are rows.
  launch <TRACK> <SCENE>   Press a clip slot. The launch mode of the slot gives the effect.
                      Only session clips play then, the arrangement is silent.
  release <TRACK> <SCENE>  Release a clip slot (stops gate and repeat slots).
  scene [SCENE]       Launch all clips of a scene, or of the selected scene. The other
                      tracks are silent.
  selscene <SCENE>|up|down  Select a scene: the target of `scene` without a number.
  stopclip <TRACK>|all     Stop the session clip of a track or of all tracks: they are silent.
  arrangement         Stop all session clips and go back to the arrangement, at the song position.
  quant <Q>           Set the launch grid: none, 1/16, 1/8, 1/4, 1, 2 or 4 bars.
";

/// A command of the Session view.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionCommand {
    /// Show the clip slots.
    Session,
    /// Press a clip slot (track, scene index).
    LaunchSlot(TrackId, usize),
    /// Release a clip slot (track, scene index).
    ReleaseSlot(TrackId, usize),
    /// Launch a scene (scene index), or the selected scene (`None`).
    LaunchScene(Option<usize>),
    /// Select a scene (index), or move the selection (up -1, down 1).
    SelectScene(SceneChoice),
    /// Stop the session clip of a track, or of all tracks for `None`.
    StopClip(Option<TrackId>),
    /// Stop all session clips and play the arrangement again.
    BackToArrangement,
    /// Set the launch grid.
    Quantization(Quantization),
}

impl Subject for SessionCommand {
    const WORDS: &'static [&'static str] = &[
        "session",
        "launch",
        "release",
        "scene",
        "selscene",
        "stopclip",
        "arrangement",
        "quant",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("session", []) => Self::Session,
            ("launch", [track, scene]) => {
                Self::LaunchSlot(parse_track(track)?, parse_scene(scene)?)
            }
            ("release", [track, scene]) => {
                Self::ReleaseSlot(parse_track(track)?, parse_scene(scene)?)
            }
            ("scene", []) => Self::LaunchScene(None),
            ("scene", [scene]) => Self::LaunchScene(Some(parse_scene(scene)?)),
            ("selscene", [scene]) => Self::SelectScene(parse_scene_choice(scene)?),
            ("stopclip", ["all"]) => Self::StopClip(None),
            ("stopclip", [track]) => Self::StopClip(Some(parse_track(track)?)),
            ("arrangement", []) => Self::BackToArrangement,
            ("quant", [value]) => Self::Quantization(parse_quantization(value)?),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Session => {
                controller.tick();
                views::print_session(controller);
                Ok(())
            }
            Self::LaunchSlot(track, scene) => {
                if !controller.launch_slot(track, scene) {
                    say!("The clip plays already. `stopclip {track}` stops it.");
                }
                Ok(())
            }
            Self::ReleaseSlot(track, scene) => {
                controller.release_slot(track, scene);
                Ok(())
            }
            Self::LaunchScene(Some(scene)) => controller.launch_scene(scene),
            Self::LaunchScene(None) => controller.launch_selected_scene(),
            Self::SelectScene(choice) => select_scene(controller, choice),
            Self::StopClip(track) => {
                controller.stop_clips(track);
                Ok(())
            }
            Self::BackToArrangement => {
                controller.back_to_arrangement();
                Ok(())
            }
            Self::Quantization(quantization) => {
                controller.set_launch_quantization(quantization);
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::LaunchSlot(..)
            | Self::LaunchScene(_)
            | Self::StopClip(_)
            | Self::BackToArrangement => Access::Transport,
            Self::Session
            | Self::ReleaseSlot(..)
            | Self::SelectScene(_)
            | Self::Quantization(_) => Access::Free,
        }
    }
}

/// Select a scene, or move the selection.
fn select_scene(controller: &mut Controller, choice: SceneChoice) -> Result<(), String> {
    match choice {
        SceneChoice::Index(scene) => controller.select_scene(scene),
        SceneChoice::Selected => {}
        SceneChoice::Up => controller.move_scene_selection(-1),
        SceneChoice::Down => controller.move_scene_selection(1),
    }
    say!("Scene {} is selected.", controller.selected_scene() + 1);
    Ok(())
}
