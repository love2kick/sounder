//! The start of the window: the `SOUNDER_*` variables for screenshots and reviews.

use eframe::egui;
use sounder_engine::{ChannelTarget, DeviceId};

use super::SounderApp;
use crate::controller::Controller;
use crate::gui::actions::Action;
use crate::gui::arrangement;
use crate::gui::sound_chooser::SoundGoal;

/// Read the start size of the window from `SOUNDER_WINDOW_SIZE`
/// (`<width>x<height>` in points, for example `1920x1080`), for reviews and
/// screenshots. Gives `None` without the variable or for a wrong value.
pub(in crate::gui) fn window_size_from_env() -> Option<[f32; 2]> {
    parse_window_size(&std::env::var("SOUNDER_WINDOW_SIZE").ok()?)
}

/// Read a window size `<width>x<height>`. Each side is 320 to 8000 points.
pub(super) fn parse_window_size(text: &str) -> Option<[f32; 2]> {
    let (width, height) = text.trim().split_once(['x', 'X'])?;
    let side = |s: &str| {
        s.trim()
            .parse::<f32>()
            .ok()
            .filter(|v| (320.0..=8000.0).contains(v))
    };
    Some([side(width)?, side(height)?])
}

/// Give the device of `large:<device>` in `SOUNDER_WINDOWS`, for example `large:3`.
pub(super) fn large_from_env() -> Option<DeviceId> {
    let names = std::env::var("SOUNDER_WINDOWS").ok()?;
    let number = (names.split(',')).find_map(|name| name.trim().strip_prefix("large:"))?;
    number.parse().ok().map(DeviceId)
}

/// Tell if `SOUNDER_WINDOWS` (names with commas, for example
/// `mappings,history` or `settings:plugins`) opens the window `name` at the start, for screenshots
/// of the live checks.
pub(super) fn window_from_env(name: &str) -> bool {
    std::env::var("SOUNDER_WINDOWS").is_ok_and(|names| names.split(',').any(|n| n.trim() == name))
}

impl SounderApp {
    /// Open the window "Add instrument" at the start for a screenshot of the live
    /// checks. `choice` is the place of a track, from 1, with the text for the
    /// search after a colon: `3:pad`. `3:pad:try` plays the first result.
    pub(super) fn start_sounds(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        choice: &str,
    ) {
        let (number, text) = choice.split_once(':').unwrap_or((choice, ""));
        let number = number.trim().parse::<usize>().ok();
        let tracks = controller.project().tracks();
        let Some(track) = number.and_then(|n| tracks.get(n.checked_sub(1)?)) else {
            return;
        };
        self.choose_sound(ctx, SoundGoal::Add(Some(track.id)));
        let (text, tries) = match text.strip_suffix(":try") {
            Some(text) => (text, true),
            None => (text, false),
        };
        self.sounds.search_for(text);
        if tries {
            self.sounds.try_selected();
        }
    }

    /// Open the window "Add automation" at the start for a screenshot of the live
    /// checks. `choice` is the place of a track, from 1, with the text for the search
    /// after a colon: `3:cutoff`. With `:add` at the end, the first result is added.
    pub(super) fn start_automation(
        &mut self,
        controller: &Controller,
        choice: &str,
        actions: &mut Vec<Action>,
    ) {
        let mut parts = choice.split(':');
        let number = parts.next().and_then(|n| n.trim().parse::<usize>().ok());
        let tracks = controller.project().tracks();
        let Some(track) = number.and_then(|n| tracks.get(n.checked_sub(1)?)) else {
            return;
        };
        let channel = ChannelTarget::Track(track.id);
        if self.arrangement.header_rect(channel).is_none() {
            // The view has no frame yet, or the track is below it.
            let above = number.map_or(0, |n| n.saturating_sub(2));
            self.arrangement.track_scroll = above as f32 * arrangement::ROW_HEIGHT;
            self.automation_start = Some(choice.to_owned());
            return;
        }
        self.choose_automation(controller, channel);
        self.automation
            .search_for(controller, parts.next().unwrap_or_default());
        if parts.next() == Some("add") {
            actions.extend(self.automation.take_selected());
        }
    }
}
