//! The windows "Add instrument" and "Add automation", and the try of a sound.

use eframe::egui;
use sounder_engine::ChannelTarget;
use sounder_model::{AutomationOwner, AutomationTarget};

use super::SounderApp;
use super::selection::track_ids;
use super::tabs_view::View;
use crate::browser::BrowserItem;
use crate::controller::{Controller, Notice, NoticeKind, Place, TrySound, TryView};
use crate::gui::actions::Action;
use crate::gui::sound_chooser::SoundGoal;

impl SounderApp {
    /// Keep the sound that the person tries, and go on with its track like after
    /// [`Action::UseItem`].
    pub(super) fn keep_try(&mut self, controller: &mut Controller) {
        let Some(kept) = controller.keep_try() else {
            return;
        };
        if let TrySound::Item(item) = &kept.request.sound {
            self.item_added(item);
        }
        if kept.adds {
            let mut before = track_ids(controller);
            before.retain(|id| *id != kept.track);
            let start = match kept.request.place {
                Place::After(track) => Some(track),
                _ => None,
            };
            self.note_added(controller, &before, start);
        }
        if self.settings.saved().open_plugin_windows && !self.agent_input {
            let mut plugins = controller.plugin_list();
            plugins.retain(|(o, _)| *o != sounder_plugin::Owner::Instrument(kept.track));
            controller.open_new_plugin_window(&plugins);
        }
        if matches!(kept.request.sound, TrySound::Item(BrowserItem::Sample(_))) {
            self.browser.end_hot_swap();
        }
        if kept.request.view == TryView::Browser {
            self.browser.end_compare();
        }
        self.show_done(controller, kept.done);
    }

    /// Select the device or the pad at `place` for the next item of the browser. For a
    /// sample, the list gets the keys: Up and Down try the samples at the place.
    pub(super) fn hot_swap(&mut self, controller: &mut Controller, place: Place, name: String) {
        let other = |t: &crate::controller::Try| t.sample().is_some() && t.request().place != place;
        if controller.trying().is_some_and(other) {
            controller.stop_try();
        }
        self.update_settings(|s| s.show_browser = true);
        self.browser
            .set_hot_swap(place, name, controller.project_loads());
        if let Some((track, index)) = controller.sample_place(place) {
            self.browser
                .walk_samples(controller.sample_file(track, index));
        }
    }

    /// End a try whose view is gone: the window closed, or the browser is hidden.
    pub(super) fn end_lost_try(&self, controller: &Controller, actions: &mut Vec<Action>) {
        let lost = match controller.trying().map(|t| t.request().view) {
            Some(TryView::Window) => !self.sounds.is_open(),
            Some(TryView::Browser) => !self.settings.saved().show_browser,
            None => false,
        };
        if lost {
            actions.push(Action::DropTry);
        }
    }

    /// Open the window "Add instrument" or "Replace instrument" beside the header
    /// of its track in the Arrangement view, else at the click.
    pub(in crate::gui) fn choose_sound(&mut self, ctx: &egui::Context, goal: SoundGoal) {
        let track = match goal {
            SoundGoal::Add(track) => track,
            SoundGoal::Replace(track) => Some(track),
        };
        let header = track
            .filter(|_| self.shown_view() == Some(View::Arrangement))
            .and_then(|id| self.arrangement.header_rect(ChannelTarget::Track(id)));
        let click = || {
            ctx.input(|i| {
                let at = i.pointer.interact_pos().filter(|_| i.pointer.any_click());
                at.map(|at| egui::Rect::from_min_size(at, egui::Vec2::ZERO))
            })
        };
        self.sounds.open(goal, header.or_else(click));
    }

    /// Open the window "Add automation" for `channel`, beside its track header in
    /// the Arrangement view.
    pub(in crate::gui) fn choose_automation(
        &mut self,
        controller: &Controller,
        channel: ChannelTarget,
    ) {
        let anchor = (self.shown_view() == Some(View::Arrangement))
            .then(|| self.arrangement.header_rect(channel))
            .flatten();
        self.automation.open(controller, channel, anchor);
    }

    /// Go to the lane of `target` in the Arrangement view, and add it if it is
    /// missing. The groups around a hidden track and the lanes of the channel unfold.
    pub(in crate::gui) fn show_automation(
        &mut self,
        controller: &mut Controller,
        channel: ChannelTarget,
        target: AutomationTarget,
    ) {
        let owner = AutomationOwner::of_channel(channel);
        if let Err(text) = controller.add_automation_lane(owner, target) {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
            return;
        }
        let project = controller.project();
        let mut folded = Vec::new();
        let mut group = owner.track().and_then(|track| project.group_of(track));
        while let Some(id) = group.filter(|id| !folded.contains(id)) {
            folded.push(id);
            group = project.group_of(id);
        }
        for id in folded {
            // `group_of` gives only group tracks: the call has no error.
            let _ = controller.set_folded(id, false);
        }
        // The channel has the new lane: the call has no error.
        let _ = controller.set_lanes_folded(channel, false);
        self.activate_tab(controller, View::Arrangement.tab());
        self.arrangement.reveal_lane(owner, target);
    }
}
