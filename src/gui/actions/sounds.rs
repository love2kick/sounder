//! The items of the browser in the song.

use crate::browser::BrowserItem;
use crate::controller::{Controller, Place, TryRequest};

/// An item of the browser: put it into the song, or hear it before.
#[derive(Debug, Clone, PartialEq)]
pub enum SoundAction {
    /// Put a browser item at a place: add, replace or load it.
    Use(BrowserItem, Place),
    /// Play a sample or the first sample of a kit once.
    Preview(BrowserItem),
    /// Stop the preview.
    StopPreview,
    /// Hear a sound in the song before the choice (see [`crate::controller::Try`]).
    Try(TryRequest),
    /// Keep the sound of the try as one undo step.
    KeepTry,
    /// End the try: the song is as before it.
    DropTry,
}

impl SoundAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Use(item, place) => controller.use_item(&item, place)?,
            Self::Preview(item) => controller.preview(&item)?,
            Self::StopPreview => controller.stop_preview(),
            Self::Try(request) => controller.try_sound(request)?,
            Self::KeepTry => {
                controller.keep_try();
            }
            Self::DropTry => {
                controller.drop_try();
            }
        }
        Ok(())
    }

    /// Tell if a new plugin can come with this action.
    pub(super) fn adds_plugin(&self) -> bool {
        matches!(self, Self::Use(..))
    }
}
