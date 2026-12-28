//! The tools of the MCP server: one table with the name, the texts, the input type and the
//! code of each tool.
//!
//! Each child module has the tools of one subject: its `tools()` gives their entries, next to
//! their input types. The input types make the JSON schemas that agents see. Their doc comments
//! are the descriptions of the fields. Times in tools are in beats (quarter
//! notes) from the clip start or the song start. Track, device and clip
//! numbers are the numbers that `project_info` gives. Scene numbers start at 1.

pub(super) mod automation;
pub(super) mod browser;
pub(super) mod checks;
pub(super) mod clip_edits;
pub(super) mod clips;
pub(super) mod console;
pub(super) mod devices;
pub(super) mod note_tools;
pub(super) mod params;
pub(super) mod plugins;
pub(super) mod presets;
pub(super) mod project;
pub(super) mod project_info;
pub(super) mod references;
pub(super) mod render;
pub(super) mod scenes;
pub(super) mod sections;
pub(super) mod sources;
pub(super) mod synths;
mod table;
pub(super) mod tasks;
pub(super) mod text_notes;
pub(super) mod tracks;
pub(super) mod window;
pub use window::{ScreenshotArgs, UiClickArgs, UiDragArgs, UiFindArgs, UiKeyArgs, UiPlace};

use std::sync::LazyLock;

#[cfg(test)]
pub(super) use table::Transport;
pub(super) use table::{Effect, Run, Tool};

/// The most notes in one call of `notes_write`.
pub const MAX_NOTES: usize = 1_000;

/// The longest render in seconds.
pub const MAX_RENDER_SECONDS: f64 = 600.0;

/// The most session clips in one render.
pub const MAX_RENDER_CLIPS: usize = 64;

/// The tools of each subject, in the order that agents see.
const SUBJECTS: [fn() -> Vec<Tool>; 23] = [
    project::tools,
    tracks::tools,
    clips::tools,
    scenes::launch_tools,
    browser::tools,
    text_notes::tools,
    devices::tools,
    params::tools,
    synths::tools,
    automation::tools,
    note_tools::tools,
    scenes::tools,
    sources::tools,
    clip_edits::tools,
    sections::tools,
    plugins::tools,
    render::tools,
    checks::tools,
    references::tools,
    presets::tools,
    window::tools,
    tasks::tools,
    console::tools,
];

/// All tools, in the order that agents see.
static TOOLS: LazyLock<Vec<Tool>> =
    LazyLock::new(|| SUBJECTS.iter().flat_map(|tools| tools()).collect());

/// The tools that work but are not in the list for agents.
static UNLISTED: LazyLock<Vec<Tool>> = LazyLock::new(tasks::unlisted);

/// Give the tool with the name `name`, or `None`.
pub(super) fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().chain(UNLISTED.iter()).find(|t| t.name == name)
}

/// Tell what a call of the tool `name` can change. A name without a tool counts as an edit.
pub(super) fn effect_of(name: &str) -> Effect {
    find(name).map_or(Effect::Edits, |tool| tool.effect)
}

/// Give all tools: the list for agents and the names that also work.
#[cfg(test)]
pub(super) fn all() -> impl Iterator<Item = &'static Tool> {
    TOOLS.iter().chain(UNLISTED.iter())
}

/// Give the definitions of all tools, in a fixed order.
pub fn definitions() -> Vec<rmcp::model::Tool> {
    TOOLS
        .iter()
        .map(|tool| {
            rmcp::model::Tool::new(
                tool.name,
                format!("{} Answer `result`: {}.", tool.about, tool.answer),
                (tool.body.schema)(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
