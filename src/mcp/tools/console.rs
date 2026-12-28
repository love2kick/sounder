//! The tool `console`.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::mcp::tools::table::{Body, Effect, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "console",
        about: "Run one console command of Sounder (see the resource sounder://console-help). It has all functions, for example `transform`, `generate`, `scale`, `quantize`, `send`, `scene`, `follow`. Commands that read files can use only the allowed folders. `export` answers when the file is done, with progress messages. An MP3 export gives the loudness and the true peak of the decoded MP3, and a warning with a `margin=` value when the encoder put the true peak over -1 dBTP and over the mix. `export lufs=-9 tp=-1` brings the file to a loudness with one gain under a true peak limit and tells how much is missing. Gives the printed answer and the messages.",
        answer: "the text of the console in `summary`",
        transport: Transport::Line,
        paths: &["line"],
        effect: Effect::Edits,
        body: Body::console(),
    }]
}

/// The input of `console`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsoleArgs {
    /// One console command line, for example `transform 2:1 strum 30` or `generate c4 euclid 16 5 0 36`.
    pub line: String,
}
