//! The tools of the project, the undo history and the transport.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_model::MAX_BARS;

use super::project_info::project_info;
use crate::console;
use crate::controller::Controller;
use crate::mcp::agent::Files;
use crate::mcp::args::NoArgs;
use crate::mcp::paths::{AgentPath, agent_dir, unix_seconds};
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "project_info",
            about: "Give the project as JSON: the `source` that plays (`arrangement` or `session`), tempo, time signature, loop, scale, tracks with their devices, slots and timeline clips, scenes, return tracks, the open control surfaces, the file and the undo history. Call it first.",
            answer: "`source`, `tempo`, `time_signature`, `loop`, `scale`, `tracks` (list with `kind` midi, audio or group, `devices`, `slots`, `clips`), `sections` (list of `section`, `name`, `start_beat`, `end_beat`), `scenes`, `returns`, `rendering`, `undo`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Reads,
            body: Body::now_with_any_input::<NoArgs>(|_, c| Ok(project_info(c))),
        },
        Tool {
            name: "project_new",
            about: "Start a new empty project. The old project closes without a save.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, _: NoArgs| {
                c.new_project();
                Ok(json!("A new empty project is open."))
            }),
        },
        Tool {
            name: "project_open",
            about: "Open a project file (`.sounder`).",
            answer: "the fields of `project_info`",
            transport: Transport::Never,
            paths: &["path"],
            effect: Effect::Edits,
            body: Body::now(|agent, c, args: PathArgs| {
                let path = agent.files.path(c, &args.path)?;
                c.open_project(&path)?;
                Ok(project_info(c))
            }),
        },
        Tool {
            name: "project_save",
            about: "Save the project. A new project without a path goes into the agent folder of Sounder.",
            answer: "`saved` (the path)",
            transport: Transport::Never,
            paths: &["path"],
            effect: Effect::Edits,
            body: Body::now(|agent, c, args: SaveArgs| save(&agent.files, c, args)),
        },
        Tool {
            name: "undo",
            about: "Undo the last change. A tool call is one undo step.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, _: NoArgs| {
                c.undo().map(|label| json!(format!("Undo: {label}")))
            }),
        },
        Tool {
            name: "redo",
            about: "Do the last undone change again.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, _: NoArgs| {
                c.redo().map(|label| json!(format!("Redo: {label}")))
            }),
        },
        Tool {
            name: "transport",
            about: "Play or stop, and set the tempo, the time signature, the position, the loop and the metronome.",
            answer: SUMMARY_ONLY,
            transport: Transport::With(&["action", "bar"]),
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: TransportArgs| transport(c, args)),
        },
    ]
}

/// A file path.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathArgs {
    /// The path. A relative path is in the project folder (or the agent folder of a new project).
    pub path: AgentPath,
}

/// The input of `project_save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveArgs {
    /// The new path of the project file (`.sounder`). Leave it out to save to the current file.
    pub path: Option<AgentPath>,
}

/// Play or stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayAction {
    /// Play the arrangement from the song position. The clips of the Session grid stop.
    Play,
    /// Stop.
    Stop,
}

/// The input of `transport`. Each field is optional: only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransportArgs {
    /// Play or stop.
    pub action: Option<PlayAction>,
    /// The tempo in BPM (20 to 999).
    pub tempo: Option<f64>,
    /// The time signature, for example `4/4` or `6/8`.
    pub signature: Option<String>,
    /// Go to the start of this bar (1 is the first bar).
    pub bar: Option<u64>,
    /// The first bar of the loop.
    pub loop_start_bar: Option<u64>,
    /// The length of the loop in bars.
    pub loop_bars: Option<u64>,
    /// Turn the loop on or off.
    pub loop_enabled: Option<bool>,
    /// Turn the metronome on or off.
    pub metronome: Option<bool>,
}

/// Save the project. A new project without a path goes into the agent folder.
fn save(files: &Files, c: &mut Controller, args: SaveArgs) -> Result<Value, String> {
    let path = match args.path {
        Some(path) => Some(files.path(c, &path)?),
        None if c.project_path().is_none() => {
            let dir = agent_dir();
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
            Some(dir.join(format!("Agent project {}.sounder", unix_seconds())))
        }
        None => None,
    };
    let path = c.save_project(path)?;
    Ok(json!({ "saved": path }))
}

pub(in crate::mcp) fn transport(c: &mut Controller, args: TransportArgs) -> Result<Value, String> {
    // Check the bars before any change: a refused call changes nothing.
    let bars = [args.bar, args.loop_start_bar, args.loop_bars];
    if bars.into_iter().flatten().any(|bar| bar > MAX_BARS) {
        return Err(format!("Bars must be {MAX_BARS} or less."));
    }
    if let Some(tempo) = args.tempo {
        if !(sounder_core::time::MIN_TEMPO..=sounder_core::time::MAX_TEMPO).contains(&tempo) {
            return Err(format!(
                "The tempo must be {} to {} BPM.",
                sounder_core::time::MIN_TEMPO,
                sounder_core::time::MAX_TEMPO
            ));
        }
        c.set_tempo(tempo);
    }
    if let Some(signature) = &args.signature {
        c.set_signature(console::parse_signature(signature)?);
    }
    match (args.loop_start_bar, args.loop_bars) {
        (Some(start), Some(bars)) => c.set_loop_bars(start, bars)?,
        (None, None) => {}
        _ => return Err("Give loop_start_bar and loop_bars together.".into()),
    }
    if let Some(enabled) = args.loop_enabled {
        c.set_loop_enabled(enabled);
    }
    if let Some(on) = args.metronome {
        c.set_metronome(on);
    }
    if let Some(bar) = args.bar {
        c.locate_bar(bar.max(1));
    }
    match args.action {
        Some(PlayAction::Play) => c.play(),
        Some(PlayAction::Stop) => c.stop(),
        None => {}
    }
    Ok(json!("Done."))
}
