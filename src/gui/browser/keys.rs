//! The keys of the list, and what a use of an item does.

use eframe::egui::{self, Frame, Key, Modifiers, Ui};
use sounder_engine::{ChannelTarget, TrackId};

use super::preview::{hear, stop_sound};
use super::{BrowserUi, Shown, candidates};
use crate::browser::{BrowserItem, Entry, Kind};
use crate::controller::{Controller, Place, TryRequest, TrySound};
use crate::gui::actions::{Action, AskNameAction, BrowserAction, SoundAction};

/// Use the keys of the list: Up and Down move the selection, Ctrl+Up and Ctrl+Down go
/// to the next row that the person did not hear, Enter adds the item, Space plays a
/// preview, Esc gives the keys back to the views. During the try of a sound, Enter on
/// its row keeps it. Right, Left and Shift+Right are for the candidates. Esc ends one
/// thing at a time: the try, the compare, the hot-swap of a sample, then the keys.
pub(super) fn list_keys(
    ui: &Ui,
    state: &mut BrowserUi,
    shown: &Shown<'_>,
    target: &PresetTarget,
    actions: &mut Vec<Action>,
) {
    let controller = shown.controller;
    let Steps {
        steps,
        held,
        unheard,
    } = Steps::take(ui);
    let [enter, space, escape] = ui.input_mut(|i| {
        [Key::Enter, Key::Space, Key::Escape].map(|key| i.consume_key(Modifiers::NONE, key))
    });
    if escape {
        go_back(controller, state, target, actions);
        return;
    }
    let moved = match unheard {
        Some(down) => state.walk_unheard(ui, controller, shown.settings.heard_marks, down),
        None => steps != 0 && state.walk(ui, steps),
    };
    if enter || space {
        // The key decides about the row: it does not play by itself after that.
        state.rest.cancel();
        state.note = None;
    }
    if held && moved && state.plays() && controller.preview_file().is_some() {
        // A held key scrolls without sound, also without the sound of its first row.
        actions.push(SoundAction::StopPreview.into());
    }
    let keys = candidates::take_keys(ui);
    state.toggle_compare |= keys.compare;
    if keys.remove {
        state.remove_selected(ui, controller, actions);
    }
    let Some(entry) = state.selected_entry().cloned() else {
        return;
    };
    if keys.add {
        let key = entry.item.key();
        if !controller.candidates().has(&key) {
            actions.push(BrowserAction::AddCandidate(key).into());
        }
    }
    if enter && target.hears(&entry) && state.hot_swap.is_none() {
        actions.push(SoundAction::KeepTry.into());
    } else if enter {
        let place = shown.place(&entry.item, state.hot_swap.as_ref());
        state.use_entry(target, &entry, place, actions);
    }
    if space {
        hear(target, &entry, actions);
    }
}

/// The presses of the arrow keys in one frame.
struct Steps {
    /// The rows down, or up with a negative number. A slow frame can have many presses of
    /// a held key: each one is a step.
    steps: isize,
    /// Tells if the person holds a key.
    held: bool,
    /// Ctrl+Down (`true`) or Ctrl+Up: go to a row that the person did not hear.
    unheard: Option<bool>,
}

impl Steps {
    /// Take the keys from the input.
    fn take(ui: &Ui) -> Self {
        ui.input_mut(|i| {
            let held = i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: Key::ArrowDown | Key::ArrowUp,
                        pressed: true,
                        repeat: true,
                        ..
                    }
                )
            });
            let mut count = |modifiers, key| i.count_and_consume_key(modifiers, key) as isize;
            let steps =
                count(Modifiers::NONE, Key::ArrowDown) - count(Modifiers::NONE, Key::ArrowUp);
            let down = count(Modifiers::COMMAND, Key::ArrowDown) > 0;
            let up = count(Modifiers::COMMAND, Key::ArrowUp) > 0;
            Self {
                steps,
                held,
                unheard: (down != up).then_some(down),
            }
        })
    }
}

/// End one thing after Esc: the try, the compare, the hot-swap of a sample, or the keys.
fn go_back(
    controller: &Controller,
    state: &mut BrowserUi,
    target: &PresetTarget,
    actions: &mut Vec<Action>,
) {
    state.rest.cancel();
    state.note = None;
    if target.tried.is_some() || controller.try_loads() {
        actions.push(SoundAction::DropTry.into());
    } else if state.compare.is_some() {
        state.end_compare();
        stop_sound(controller, target, actions);
    } else if target.sample_swap.is_some() {
        state.hot_swap = None;
    } else {
        state.keys = false;
    }
}

/// Show a drop place for a dragged device while a device drag runs: a drop
/// asks for a name and saves the device as a user preset.
pub(super) fn save_preset_target(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let Some(drag) = egui::DragAndDrop::payload::<crate::gui::devices::DeviceDrag>(ui.ctx()) else {
        return;
    };
    let Some(name) = controller
        .project()
        .device(drag.0)
        .map(|d| d.name().into_owned())
    else {
        return;
    };
    let response = Frame::group(ui.style())
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label("⬇ User presets: drop a device here to save it as a preset");
        })
        .response;
    crate::gui::dnd::target::<crate::gui::devices::DeviceDrag>(ui, &response, |_| {
        Ok(crate::controller::DropPlan {
            doing: format!("Save {name} as a user preset"),
            done: format!("{name} saved as a user preset"),
        })
    });
    if let Some(drag) = crate::gui::dnd::take::<crate::gui::devices::DeviceDrag>(&response) {
        actions.push(AskNameAction::Preset(sounder_plugin::Owner::Device(drag.0)).into());
    }
}

/// The places where the rows of the browser sound.
pub(super) struct PresetTarget<'a> {
    /// The place of a hot-swap that takes a sample: a drum pad or the Sampler.
    pub(super) sample_swap: Option<Place>,
    /// The sound that the person tries now from the browser.
    pub(super) tried: Option<&'a TryRequest>,
    /// The selected track, for the preview of presets.
    pub(super) track: Option<TrackId>,
    /// The preset ID of its instrument.
    pub(super) device: Option<String>,
}

impl PresetTarget<'_> {
    /// Tell if the person tries the sound of a row now.
    pub(super) fn hears(&self, entry: &Entry) -> bool {
        let sound = self.tried.map(|t| &t.sound);
        matches!(sound, Some(TrySound::Item(item)) if *item == entry.item)
    }
}

impl BrowserUi {
    /// Put an item at `place` for good, and end the hot-swap. A sample that the person
    /// tries there stays.
    pub(super) fn use_entry(
        &mut self,
        target: &PresetTarget,
        entry: &Entry,
        place: Place,
        actions: &mut Vec<Action>,
    ) {
        if target.sample_swap.is_some() && entry.kind() == Kind::MidiFile {
            self.tell(format!("{} is a MIDI file. It has no sound.", entry.name));
            return;
        }
        let sample = matches!(entry.item, BrowserItem::Sample(_));
        if sample && target.sample_swap.is_some() && target.hears(entry) {
            actions.push(SoundAction::KeepTry.into());
        } else {
            actions.push(SoundAction::Use(entry.item.clone(), place).into());
        }
        self.hot_swap = None;
        self.end_compare();
    }
}

/// Give the place of a double-click: the hot-swap target, else the channel of
/// the device panel for effects and presets, else a new track for an
/// instrument, else the selected track, else a new track.
///
/// An instrument goes to a new track: a new track selects itself, so a second
/// instrument on the selected track replaced the first one (the beat walk of
/// phase 84 lost its drums for a bass). A drag or the hot-swap replaces it.
pub(super) fn default_place(
    item: &BrowserItem,
    hot_swap: Option<Place>,
    track: Option<TrackId>,
    channel: Option<ChannelTarget>,
) -> Place {
    if let Some(place) = hot_swap {
        return place;
    }
    match (item, channel, track) {
        (BrowserItem::Effect(_) | BrowserItem::Preset { .. }, Some(channel), _) => {
            Place::Chain(channel, None)
        }
        (BrowserItem::Instrument(_) | BrowserItem::Track(_), _, _) => Place::NewTrack,
        (_, _, Some(track)) => Place::Track(track),
        _ => Place::NewTrack,
    }
}
