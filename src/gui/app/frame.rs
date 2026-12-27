//! What the steps of a frame share.

use std::time::Instant;

use eframe::egui;

use crate::controller::Controller;
use crate::gui::actions::Action;
use crate::gui::file::FileRequest;

/// The state of one frame. Each step reads it and adds to it.
pub(super) struct FrameState {
    pub(super) ctx: egui::Context,
    /// The controller. The app gets it back at the end of the frame.
    pub(super) controller: Controller,
    /// What the user did in this frame. The last step runs it.
    pub(super) actions: Vec<Action>,
    /// The project file command of this frame. It runs after the windows.
    pub(super) file_request: Option<FileRequest>,
    /// The start of the work on the frame.
    pub(super) start: Instant,
    /// Tells if a count-in moves the lines of the window.
    pub(super) counts_in: bool,
}

impl FrameState {
    /// Start a frame now.
    pub(super) fn new(ctx: egui::Context, controller: Controller) -> Self {
        Self {
            ctx,
            controller,
            actions: Vec::new(),
            file_request: None,
            start: Instant::now(),
            counts_in: false,
        }
    }
}
