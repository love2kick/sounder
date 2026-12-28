//! The start of the window: the `SOUNDER_*` variables for screenshots and reviews.

use eframe::egui;
use sounder_engine::{ChannelTarget, DeviceId, TrackId};

use super::SounderApp;
use super::frame::FrameState;
use crate::controller::{ClipRef, Controller, Place};
use crate::gui::actions::{Action, SceneAction, TransportAction};
use crate::gui::settings::{self, SettingsUi};
use crate::gui::sound_chooser::SoundGoal;
use crate::gui::{
    again, arrangement, clip_editor, patch_editor, screenshot, source_rail, synth_header,
    synth_panel, synth_ui, tabs,
};
use crate::settings::{DetailTab, ViewTab};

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
fn large_from_env() -> Option<DeviceId> {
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

/// Open the Settings window at the start, and choose its tab.
pub(super) fn open_settings_from_env(settings: &mut SettingsUi) {
    settings.open |= window_from_env("settings");
    for tab in settings::Tab::ALL {
        if window_from_env(&format!("settings:{}", tab.label().to_lowercase())) {
            settings.open = true;
            settings.tab = tab;
        }
    }
}

/// What the window does at the start for the live checks. Each choice goes away when it ran.
pub(super) struct StartChoices {
    /// The clip, the page and the playback (`SOUNDER_CLIP`, `SOUNDER_PLAY`).
    view: Option<screenshot::Startup>,
    /// The choice of `SOUNDER_ADD_INSTRUMENT` until the views have a frame.
    pub(super) sound: Option<String>,
    /// `SOUNDER_AUTOMATION` until the headers of the Arrangement show (see
    /// [`SounderApp::start_automation`]).
    pub(super) automation: Option<String>,
    /// The device whose large view `SOUNDER_WINDOWS=large:<device>` opens at the start.
    pub(super) large: Option<DeviceId>,
}

impl StartChoices {
    /// Read the variables.
    pub(super) fn from_env() -> Self {
        Self {
            view: screenshot::Startup::from_env(),
            sound: std::env::var("SOUNDER_ADD_INSTRUMENT").ok(),
            automation: std::env::var("SOUNDER_AUTOMATION").ok(),
            large: large_from_env(),
        }
    }
}

impl SounderApp {
    /// Do what the variables of the live checks ask for, in the first frame.
    pub(super) fn run_start_choices(&mut self, frame: &mut FrameState) {
        let Some(startup) = self.startup.view.take() else {
            return;
        };
        self.start_with_edit(frame, &startup);
        self.start_with_sound(&mut frame.controller, &startup);
        let clip = startup.find_clip(&frame.controller);
        if let Some(clip) = clip {
            self.start_with_clip(frame, &startup, clip);
        }
        if let Some((track, view, tab)) = startup.patch {
            self.start_with_patch(frame, track, view, tab);
        }
        if startup.play {
            frame.actions.push(match clip {
                Some(ClipRef::Slot(_, scene)) => Action::Scene(SceneAction::Launch(scene)),
                _ => Action::Transport(TransportAction::Play),
            });
        }
    }

    /// Start with the hot-swap of a pad or with an "Again".
    fn start_with_edit(&mut self, frame: &mut FrameState, startup: &screenshot::Startup) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        if let Some((track, pad)) = startup.swap_pad {
            let place = Place::Pad(track, pad);
            let name = controller.chain_name(sounder_model::ChainRef::Pad(track, pad));
            self.devices.show_channel(ChannelTarget::Track(track));
            self.show_detail(DetailTab::Devices);
            self.hot_swap(controller, place, name);
        }
        if startup.again
            && let Some(clip) = startup.find_clip(controller)
        {
            self.show_clip(controller, clip);
            self.again
                .keep(again::Repeat::notes(clip_editor::NoteCommand::OCTAVE_UP));
            self.run_again(ctx, controller, false);
        }
    }

    /// Start with a dimmed monitor, a reference file or a search of the browser.
    fn start_with_sound(&mut self, controller: &mut Controller, startup: &screenshot::Startup) {
        if let Some((minutes, file)) = &startup.monitor {
            controller.listen_for(*minutes);
            controller.set_dim(true);
            if let Some(file) = file {
                controller.choose_reference(file.clone());
            }
        }
        if let Some(text) = &startup.browse {
            let search = text.strip_suffix(":try");
            if search.is_some() {
                self.browser.try_first();
            }
            if let Some(search) = text.strip_suffix(":compare") {
                self.browser.set_search(search);
                self.browser.toggle_compare();
            } else {
                self.browser.set_search(search.unwrap_or(text));
                self.browser.select_first();
            }
        }
    }

    /// Start with an open clip and the panel of its instrument.
    fn start_with_clip(
        &mut self,
        frame: &mut FrameState,
        startup: &screenshot::Startup,
        clip: ClipRef,
    ) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        self.editor.open(clip);
        self.show_detail(DetailTab::Clip);
        if let ClipRef::Timeline(id) = clip {
            self.arrangement.select_clip(id);
        }
        if let (Some(page), ClipRef::Slot(track, _)) = (startup.synth_page, clip) {
            synth_panel::set_page(ctx, track, page);
            synth_ui::set_plugin_page(ctx, track, page);
            self.devices.show_channel(ChannelTarget::Track(track));
            self.show_detail(DetailTab::Devices);
        }
        if let (Some(rail), ClipRef::Slot(track, _)) = (&startup.kit_rail, clip) {
            let owner = crate::controller::mods::ModOwner::Track(track);
            match sounder_modkit::Source::parse(rail) {
                Some(source) => source_rail::arm(ctx, owner, source),
                None => source_rail::set_folded(ctx, owner, rail == "folded"),
            }
        }
        if let (Some(search), ClipRef::Slot(track, _)) = (&startup.presets, clip) {
            let owner = sounder_plugin::Owner::Instrument(track);
            synth_header::open_browser(ctx, owner, search);
            self.devices.show_channel(ChannelTarget::Track(track));
            self.show_detail(DetailTab::Devices);
        }
        if let (Some(osc), ClipRef::Slot(track, _)) = (startup.wave_editor, clip) {
            self.wave_editor.open(track, osc);
        }
        if startup.clip_tab {
            self.activate_tab(controller, tabs::clip_tab(clip));
        }
    }

    /// Start with the patch of a track in `view`, in its tab or in the device panel.
    fn start_with_patch(
        &mut self,
        frame: &mut FrameState,
        track: TrackId,
        view: patch_editor::View,
        tab: bool,
    ) {
        let FrameState {
            ctx, controller, ..
        } = frame;
        let channel = ChannelTarget::Track(track);
        patch_editor::set_view(ctx, crate::controller::PatchOwner::Track(track), view);
        for device in controller.project().devices(channel).unwrap_or_default() {
            let owner = crate::controller::PatchOwner::Device(device.id);
            patch_editor::set_view(ctx, owner, view);
        }
        if let Some(rack) = controller
            .project()
            .rack(sounder_model::RackOwner::Instrument(track))
        {
            for id in (0..rack.chains.len()).filter_map(|i| rack.chain_patch_id(i)) {
                let owner = crate::controller::PatchOwner::Device(id);
                patch_editor::set_view(ctx, owner, view);
            }
        }
        let tab = if tab {
            ViewTab::Patch(crate::settings::PatchTab::Track(track))
        } else {
            ViewTab::Devices(channel)
        };
        self.activate_tab(controller, tab);
    }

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
            self.arrangement.view.track_scroll = above as f32 * arrangement::ROW_HEIGHT;
            self.startup.automation = Some(choice.to_owned());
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
