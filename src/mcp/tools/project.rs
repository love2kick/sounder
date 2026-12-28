//! The tools of the project, the undo history and the transport.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_model::MAX_BARS;

use crate::console;
use crate::controller::Controller;
use crate::mcp::agent::Agent;
use crate::mcp::paths::{agent_dir, unix_seconds};

/// A file path.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathArgs {
    /// The path. A relative path is in the project folder (or the agent folder of a new project).
    pub path: String,
}

/// The input of `project_save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveArgs {
    /// The new path of the project file (`.sounder`). Leave it out to save to the current file.
    pub path: Option<String>,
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

impl Agent {
    pub(in crate::mcp) fn save(&self, c: &mut Controller, args: SaveArgs) -> Result<Value, String> {
        let path = match args.path {
            Some(path) => Some(self.path(c, &path)?),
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
