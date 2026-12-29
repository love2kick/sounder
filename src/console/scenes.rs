//! The scenes: their order, their settings and their copy into the arrangement.

use sounder_core::time::TimeSignature;

use super::args::{
    parse_bar, parse_number, parse_repeats, parse_scene, parse_signature, parse_tempo,
};
use super::follow::{FollowSpec, parse_follow};
use super::{Access, Line, Subject};
use crate::controller::{ArrangeError, ArrangePlace, Controller, GridPart};
use crate::project_io::archive::version_key;
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "  addscene [NAME]     Add a scene at the bottom.
  insertscene <SCENE> Insert an empty scene at a position.
  dupscene <SCENE>    Put a copy of a scene and its clips below it.
  movescene <SCENE> <TO>   Move a scene and its clips to a position.
  removescene <SCENE> Remove a scene and its clips.
  renamescene <SCENE> <NAME>  Give a scene a new name.
  capture             Make a new scene below the selected scene from the clips that play.
  scenes              Show the scene settings and the clip launch settings.
  scenelength <SCENE> <BARS>|auto   The length of a scene: new clips and recordings get it
                      (1 to 128 bars). `auto` is the length of its longest clip.
  scenerepeats <SCENE> <TIMES>   How many times the scene plays in order and in the song.
  playlines [<SCENE>]|off  Play the scenes in order, from a scene or on from the scene that
                      plays: each one plays its length and its repeats. The last one stops
                      the playback. `off`: the scene that plays goes on in a loop.
  tosong all|<SCENE> [end|replace [nocopy]|<BAR>]  Copy all scenes or one scene into the arrangement,
                      with their repeats, a locator and their tempo: at the end (the default),
                      at a bar, or in place of the full arrangement. `replace` first keeps a copy
                      of the project, `replace nocopy` does not.
  sectiontoscene <SECTION>   Make a scene from a section of the song (from a locator to the next).
  scenetempo <SCENE> <BPM>|off   The tempo that a launch of the scene sets.
";

/// The help lines of the tempo, the signature and the follow action.
pub(super) const HELP_SETTINGS: &str =
    "  scenesig <SCENE> <N/D>|off     The time signature that a launch of the scene sets.
  scenefollow <SCENE> <A> [B] [CHANCE%] [TIME]|off  Set the follow action of a scene.
                      A and B: none, stop, again, previous, next, first, last, any, other.
                      CHANCE%: the chance of A, for example 75% (default 100%). TIME: bars
                      (default 1, for example 0.25 or 2) or `linked` (the longest clip).
";

/// A command of the scenes.
#[derive(Debug, Clone, PartialEq)]
pub enum SceneCommand {
    /// Add a scene with a name. An empty name gives a default name.
    AddScene(String),
    /// Insert an empty scene at a position (scene index).
    InsertScene(usize),
    /// Copy a scene with its clips (scene index).
    DuplicateScene(usize),
    /// Move a scene (from, to).
    MoveScene(usize, usize),
    /// Remove a scene (scene index).
    RemoveScene(usize),
    /// Give a scene a new name.
    RenameScene(usize, String),
    /// Make a scene from the clips that play.
    CaptureScene,
    /// Show the scene settings and the clip launch settings.
    Scenes,
    /// Set the length of a scene in bars, or `None` for its longest clip.
    SceneBars(usize, Option<u32>),
    /// Set how many times a scene plays in order and in the song.
    SceneRepeats(usize, u32),
    /// Play the scenes in order from a scene, or on from the scene that plays.
    PlayLines(Option<usize>),
    /// End the order of the scenes: the scene that plays goes on in a loop.
    LeaveLineOrder,
    /// Copy scenes into the arrangement.
    ToSong(GridPart, ArrangePlace),
    /// Make a scene from a section of the song (section index).
    SectionToLine(usize),
    /// Set the tempo of a scene, or none.
    SceneTempo(usize, Option<f64>),
    /// Set the time signature of a scene, or none.
    SceneSignature(usize, Option<TimeSignature>),
    /// Set the follow action of a scene, or none.
    SceneFollow(usize, Option<FollowSpec>),
}

impl Subject for SceneCommand {
    const WORDS: &'static [&'static str] = &[
        "insertscene",
        "dupscene",
        "movescene",
        "removescene",
        "renamescene",
        "capture",
        "scenes",
        "scenelength",
        "scenerepeats",
        "playlines",
        "tosong",
        "sectiontoscene",
        "scenetempo",
        "scenesig",
        "scenefollow",
        "addscene",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("insertscene", [scene]) => Self::InsertScene(parse_scene(scene)?),
            ("dupscene", [scene]) => Self::DuplicateScene(parse_scene(scene)?),
            ("movescene", [from, to]) => Self::MoveScene(parse_scene(from)?, parse_scene(to)?),
            ("removescene", [scene]) => Self::RemoveScene(parse_scene(scene)?),
            ("renamescene", [scene, name @ ..]) if !name.is_empty() => {
                Self::RenameScene(parse_scene(scene)?, name.join(" "))
            }
            ("capture", []) => Self::CaptureScene,
            ("scenes", []) => Self::Scenes,
            ("scenelength", [scene, "auto"]) => Self::SceneBars(parse_scene(scene)?, None),
            ("scenelength", [scene, bars]) => {
                Self::SceneBars(parse_scene(scene)?, Some(parse_number(bars)?))
            }
            ("scenerepeats", [scene, times]) => {
                Self::SceneRepeats(parse_scene(scene)?, parse_repeats(times)?)
            }
            ("playlines", []) => Self::PlayLines(None),
            ("playlines", ["off"]) => Self::LeaveLineOrder,
            ("playlines", [scene]) => Self::PlayLines(Some(parse_scene(scene)?)),
            ("tosong", [part, place @ ..]) if place.len() < 3 => {
                let part = match *part {
                    "all" => GridPart::AllLines,
                    scene => GridPart::Lines(vec![parse_scene(scene)?]),
                };
                let place = match place {
                    [] | ["end"] => ArrangePlace::End,
                    ["replace"] => ArrangePlace::Replace,
                    ["replace", "nocopy"] => ArrangePlace::ReplaceNoCopy,
                    [bar] => ArrangePlace::Bar(parse_bar(bar)?),
                    _ => {
                        return Err("Usage: tosong all|<SCENE> [end|replace [nocopy]|<BAR>]".into());
                    }
                };
                Self::ToSong(part, place)
            }
            ("sectiontoscene", [section]) => Self::SectionToLine(parse_scene(section)?),
            ("scenetempo", [scene, "off"]) => Self::SceneTempo(parse_scene(scene)?, None),
            ("scenetempo", [scene, bpm]) => {
                Self::SceneTempo(parse_scene(scene)?, Some(parse_tempo(bpm)?))
            }
            ("scenesig", [scene, "off"]) => Self::SceneSignature(parse_scene(scene)?, None),
            ("scenesig", [scene, signature]) => {
                Self::SceneSignature(parse_scene(scene)?, Some(parse_signature(signature)?))
            }
            ("scenefollow", [scene, rest @ ..]) if !rest.is_empty() => {
                Self::SceneFollow(parse_scene(scene)?, parse_follow(rest)?)
            }
            ("addscene", name) => Self::AddScene(name.join(" ")),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::InsertScene(scene) => controller
                .insert_scene(scene)
                .map(|index| say!("Scene {} inserted.", index + 1)),
            Self::DuplicateScene(scene) => controller
                .duplicate_scene(scene)
                .map(|copy| say!("Scene {}: a copy of scene {}.", copy + 1, scene + 1)),
            Self::MoveScene(from, to) => controller.move_scene(from, to),
            Self::RemoveScene(scene) => controller.remove_scene(scene),
            Self::RenameScene(scene, name) => controller.rename_scene(scene, &name),
            Self::CaptureScene => controller
                .capture_scene()
                .map(|scene| say!("Scene {} has the clips that play.", scene + 1)),
            Self::Scenes => {
                views::print_scenes(controller);
                Ok(())
            }
            Self::SceneBars(scene, bars) => controller.set_scene_bars(scene, bars),
            Self::SceneRepeats(scene, times) => controller.set_scene_repeats(scene, times),
            Self::PlayLines(scene) => controller.play_lines(scene),
            Self::LeaveLineOrder => {
                controller.leave_line_order();
                Ok(())
            }
            Self::ToSong(part, place) => copy_to_song(controller, part, place),
            Self::SectionToLine(section) => controller
                .section_to_line(section)
                .map(|line| say!("{}", line.text)),
            Self::SceneTempo(scene, tempo) => controller.set_scene_tempo(scene, tempo),
            Self::SceneSignature(scene, signature) => {
                controller.set_scene_signature(scene, signature)
            }
            Self::SceneFollow(scene, spec) => {
                let signature = controller.settings().time_signature;
                controller.set_scene_follow(scene, spec.map(|spec| spec.action(signature)))
            }
            Self::AddScene(name) => {
                let scene = controller.add_scene(&name);
                say!("Scene {} added.", scene + 1);
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::PlayLines(_) => Access::Transport,
            Self::AddScene(_)
            | Self::InsertScene(_)
            | Self::DuplicateScene(_)
            | Self::MoveScene(..)
            | Self::RemoveScene(_)
            | Self::RenameScene(..)
            | Self::CaptureScene
            | Self::Scenes
            | Self::SceneBars(..)
            | Self::SceneRepeats(..)
            | Self::LeaveLineOrder
            | Self::ToSong(..)
            | Self::SectionToLine(_)
            | Self::SceneTempo(..)
            | Self::SceneSignature(..)
            | Self::SceneFollow(..) => Access::Free,
        }
    }
}

/// Copy scenes into the arrangement and tell where the copy of the project is.
fn copy_to_song(
    controller: &mut Controller,
    part: GridPart,
    place: ArrangePlace,
) -> Result<(), String> {
    controller
        .copy_to_arrangement(&part, place)
        .map(|made| {
            say!("{}", made.text);
            if let Some(copy) = made.copy {
                say!(
                    "`undo` takes it back. The project from before is the version {}: type \
                     `versions`.",
                    version_key(&copy)
                );
            }
        })
        .map_err(|error| match &error {
            ArrangeError::NoCopy(_) => format!(
                "{} Repair the folder, or type `replace nocopy` in place of `replace`.",
                String::from(error)
            ),
            ArrangeError::Other(_) => error.into(),
        })
}
