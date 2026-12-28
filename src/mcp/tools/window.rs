//! The tools that only the window can answer.

use schemars::JsonSchema;
use serde::Deserialize;

/// The input of `screenshot`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScreenshotArgs {
    /// Show this view first: `session`, `arrangement` or `mixer`.
    pub view: Option<String>,
}

/// A place in the window: a widget by its label, or a point.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiPlace {
    /// A text of the widget label (case is ignored). `ui_find` gives the labels.
    pub label: Option<String>,
    /// Which widget when more labels have the text, from 0 (default: an exact label first, else the first).
    pub index: Option<usize>,
    /// The x position in points from the left of the window (with `y`, instead of `label`).
    pub x: Option<f32>,
    /// The y position in points from the top of the window.
    pub y: Option<f32>,
}

/// The input of `ui_find`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiFindArgs {
    /// A text of the labels to find (case is ignored). Empty: all widgets with a label.
    #[serde(default)]
    pub label: String,
}

/// The input of `ui_click`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiClickArgs {
    /// The widget or the point to click.
    pub target: UiPlace,
    /// `left` (default), `right` or `middle`.
    pub button: Option<String>,
    /// Click two times (a double-click).
    #[serde(default)]
    pub double: bool,
    /// The keys to hold: `ctrl`, `shift`, `alt`.
    #[serde(default)]
    pub modifiers: Vec<String>,
}

/// The input of `ui_drag`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiDragArgs {
    /// Where the drag starts.
    pub from: UiPlace,
    /// Where the drag ends.
    pub to: UiPlace,
    /// The keys to hold: `ctrl`, `shift`, `alt`.
    #[serde(default)]
    pub modifiers: Vec<String>,
}

/// The input of `ui_key`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiKeyArgs {
    /// A key with its modifiers, for example `Space`, `Ctrl+D`, `Ctrl+Shift+P`, `F1`, `ArrowDown`.
    pub key: Option<String>,
    /// A text to type into the widget with the keyboard focus (after the key).
    pub text: Option<String>,
}
