//! The tools of the sections of the song.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::TrackId;

use super::scenes::scene_json;
use crate::controller::{ArrangePlace, Controller, GridPart};
use crate::mcp::args::beats;

/// The input of `section_move` and `section_duplicate`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionPlaceArgs {
    /// The number of the section in `project_info` (1 is the first section).
    pub section: usize,
    /// Put it before the section with this number. Without it, `section_move`
    /// uses the end of the song, and `section_duplicate` the place after the section.
    pub before: Option<usize>,
}

/// The input of `section_delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionArgs {
    /// The number of the section in `project_info` (1 is the first section).
    pub section: usize,
}

/// The input of `scenes_to_arrangement`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScenesToArrangementArgs {
    /// The scenes (1 is the first scene) in the order of the song. Leave it out for all scenes.
    pub scenes: Option<Vec<usize>>,
    /// Copy only the clips of these tracks, one pass each, without a locator and without the tempo
    /// of the scenes. Leave it out for full scenes.
    pub tracks: Option<Vec<u32>>,
    /// Put them at the start of this bar (1 is the first bar). Without it: at the end of the song.
    pub bar: Option<u64>,
    /// `true`: remove the full arrangement first (clips, take lanes, automation, locators, tempo
    /// map) and start at bar 1. `undo` brings it back, and `copy` of the answer is a project file
    /// with the state before.
    pub replace: Option<bool>,
}

/// Give the sections of the song (see [`Controller::sections`]).
pub(super) fn sections_json(c: &Controller) -> Value {
    c.sections()
        .iter()
        .enumerate()
        .map(|(index, section)| {
            json!({
                "section": index + 1,
                "name": section.name,
                "start_beat": beats(section.start),
                "end_beat": beats(section.end),
            })
        })
        .collect()
}

/// Give the index of a section or of a place from its number.
fn section_index(number: usize) -> Result<usize, String> {
    number
        .checked_sub(1)
        .ok_or_else(|| "Sections start at 1. `project_info` lists them.".to_owned())
}

pub(in crate::mcp) fn section_move(
    c: &mut Controller,
    args: SectionPlaceArgs,
) -> Result<Value, String> {
    let before = match args.before {
        Some(number) => section_index(number)?,
        None => c.sections().len(),
    };
    c.move_section(section_index(args.section)?, before)?;
    Ok(json!({ "sections": sections_json(c) }))
}

pub(in crate::mcp) fn section_duplicate(
    c: &mut Controller,
    args: SectionPlaceArgs,
) -> Result<Value, String> {
    let index = section_index(args.section)?;
    let before = args.before.map_or(Ok(index + 1), section_index)?;
    c.duplicate_section(index, before)?;
    Ok(json!({ "sections": sections_json(c) }))
}

pub(in crate::mcp) fn section_delete(
    c: &mut Controller,
    args: SectionArgs,
) -> Result<Value, String> {
    c.delete_section(section_index(args.section)?)?;
    Ok(json!({ "sections": sections_json(c) }))
}

pub(in crate::mcp) fn scenes_to_arrangement(
    c: &mut Controller,
    args: ScenesToArrangementArgs,
) -> Result<Value, String> {
    let count = c.project().scenes().len();
    let scenes = match args.scenes {
        None => (0..count).collect(),
        Some(list) => {
            let mut scenes = Vec::new();
            for number in list {
                let scene = number.checked_sub(1).filter(|s| *s < count);
                scenes.push(scene.ok_or_else(|| {
                    format!("Scene {number} does not exist. The project has {count} scenes.")
                })?);
            }
            scenes
        }
    };
    let part = match args.tracks {
        None => GridPart::Lines(scenes),
        Some(tracks) => {
            let mut cells = Vec::new();
            for track in tracks.into_iter().map(TrackId) {
                c.project()
                    .track(track)
                    .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
                let row = scenes.iter().map(|&scene| (track, scene));
                cells.extend(row.filter(|&(t, s)| c.project().slot(t, s).is_some()));
            }
            GridPart::Cells(cells)
        }
    };
    let place = match (args.replace, args.bar) {
        (Some(true), Some(_)) => return Err("Give `bar` or `replace`, not both.".into()),
        (Some(true), None) => ArrangePlace::Replace,
        (_, Some(0)) => return Err("Bars start at 1.".into()),
        (_, Some(bar)) => ArrangePlace::Bar(bar),
        _ => ArrangePlace::End,
    };
    let made = c.copy_to_arrangement(&part, place)?;
    let clips: Vec<Value> = (made.clips.iter())
        .map(|&(track, clip, start, end)| {
            json!({
                "clip": clip.0,
                "track": track.0,
                "start_beat": beats(start),
                "end_beat": beats(end),
            })
        })
        .collect();
    Ok(json!({
        "text": made.text,
        "copy": made.copy.map(|path| path.display().to_string()),
        "start_beat": beats(made.start),
        "end_beat": beats(made.end),
        "clips": clips,
        "sections": sections_json(c),
    }))
}

pub(in crate::mcp) fn section_to_scene(
    c: &mut Controller,
    args: &SectionArgs,
) -> Result<Value, String> {
    let line = c.section_to_line(section_index(args.section)?)?;
    let mut scene = scene_json(c, line.scene);
    scene["text"] = json!(line.text);
    Ok(scene)
}
