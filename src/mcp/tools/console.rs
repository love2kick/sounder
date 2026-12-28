//! The tool `console`.

use schemars::JsonSchema;
use serde::Deserialize;

/// The input of `console`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsoleArgs {
    /// One console command line, for example `transform 2:1 strum 30` or `generate c4 euclid 16 5 0 36`.
    pub line: String,
}
