//! The input of a frame: the requests from outside, the keys and the piano, in the order in
//! which the parts of the window get them.

use eframe::egui::{self, Key};
use sounder_ui::{snap, wheel};

use super::SounderApp;
use super::edit_keys::{mapped_keys, tab_keys_id};
use super::frame::FrameState;
use crate::gui::actions::{Action, MidiAction, ModulationAction, SelectAction};
use crate::gui::file::FileRequest;
use crate::gui::keyboard::KeyNote;
use crate::gui::{
    browser, clip_editor, drums, instrument, monitor, notes, patch_editor, shortcuts, track_name,
};

impl SounderApp {
    /// Take the keys that belong to a text field or a small window before all others.
    pub(super) fn take_first_keys(&mut self, ctx: &egui::Context) {
        // The Tab keys come back after egui moved the focus (see `hold_tab_keys`).
        if let Some(mut keys) =
            ctx.data_mut(|data| data.remove_temp::<Vec<egui::Event>>(tab_keys_id()))
        {
            ctx.input_mut(|input| input.events.append(&mut keys));
        }
        wheel::watch(ctx, self.settings.saved().wheel_knobs);
        snap::watch(ctx, self.settings.saved().knob_marks);
        self.notes.take_field_keys(ctx);
        self.automation.take_keys(ctx);
        self.sounds.take_keys(ctx);
        track_name::take_escape(ctx);
    }

    /// Read the input of the frame. A part that comes first takes its keys away from the parts
    /// after it.
    pub(super) fn read_input(&mut self, frame: &mut FrameState) {
        self.take_requests(frame);
        self.read_keys(frame);
        self.play_keyboard(frame);
    }

    /// Take what comes from outside the window: a control surface, a file dialog, the system.
    fn take_requests(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx,
            controller,
            actions,
            file_request,
            ..
        } = frame;
        if let Some(track) = controller.take_surface_select() {
            actions.push(SelectAction::Track(track).into());
        }
        if let Some(result) = self.dialog.poll() {
            self.dialog_done(ctx, controller, result, actions);
        }
        *file_request = self.system_file.take().map(FileRequest::OpenPath);
    }

    /// Give the keys to the parts of the window: notes, mapped keys, shortcuts.
    fn read_keys(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx,
            controller,
            actions,
            file_request,
            ..
        } = frame;
        // An idea comes at any time, also while another text field has the keys.
        if ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_shortcut(&shortcuts::PARK_NOTE))
        {
            self.notes.park(ctx, self.work_place(controller));
        }
        if !ctx.egui_wants_keyboard_input() {
            if self.windows.has_focus(notes::TITLE) {
                // Before the shortcuts: Space sets a note to done and starts no song.
                self.notes.take_window_keys(ctx, controller, actions);
            }
            if self.windows.has_focus(monitor::TITLE) {
                self.monitor.take_window_keys(ctx, controller, actions);
            }
            patch_editor::hold_keys(ctx);
            // Mapped keys and a waiting key mapping get the keys before the
            // shortcuts and the piano.
            for key in mapped_keys(ctx, controller) {
                actions.push(MidiAction::PressKey(key).into());
            }
            // The clip editor with the keys takes Tab and Shift+Tab before the
            // views, and the browser list takes Space for its preview.
            let own: &[_] = if self.editor.takes_keys() {
                &clip_editor::OWN_KEYS
            } else if self.browser.takes_keys() && !self.settings.saved().browser_window {
                &browser::OWN_KEYS
            } else {
                &[]
            };
            for shortcut in ctx.input_mut(|input| shortcuts::pressed(input, own)) {
                self.shortcut(ctx, shortcut, controller, actions, file_request);
            }
            if ctx.input(|input| input.key_pressed(Key::Escape))
                && (controller.learn_waiting().is_some()
                    || controller.key_learn_waiting().is_some())
            {
                actions.push(MidiAction::CancelLearn.into());
            }
        }
        if controller.modulation_mapping().is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            actions.push(ModulationAction::MapMode(None).into());
        }
    }

    /// Play notes with the computer keyboard.
    fn play_keyboard(&mut self, frame: &mut FrameState) {
        let FrameState {
            ctx,
            controller,
            actions,
            ..
        } = frame;
        // The computer keyboard: notes for the keys track and the armed tracks. A text field gets
        // the keys first. Without the keys, the held notes end.
        let in_scale = self.settings.saved().keys_in_scale && !controller.keys_play_pads();
        self.keyboard.scale = controller.keys_scale().ok().filter(|_| in_scale);
        let focused = ctx.input(|input| input.focused);
        let notes = if let Some(keys) = self.sounds.note_keys().filter(|_| focused) {
            // The person plays the sound that the window "Add instrument" tries.
            self.keyboard.handle(keys)
        } else if !focused || !self.keyboard.enabled || ctx.egui_wants_keyboard_input() {
            self.keyboard.release_all()
        } else {
            let events = ctx.input(|input| input.events.clone());
            self.keyboard.handle(&events)
        };
        actions.extend(notes.into_iter().map(|note| match note {
            KeyNote::On(pitch, velocity) => Action::Midi(MidiAction::NoteOn(pitch, velocity)),
            KeyNote::Off(pitch) => Action::Midi(MidiAction::NoteOff(pitch)),
        }));
        // The piano strip of the instrument box shows the octave and the held keys.
        let keys_state = instrument::KeysState {
            octave: self.keyboard.octave(),
            octaves: self.keyboard.octaves(),
            scale: self.keyboard.scale.filter(|_| self.keyboard.enabled),
            velocity: self.keyboard.velocity(),
            held: self.keyboard.held_notes(),
        };
        ctx.data_mut(|d| d.insert_temp(instrument::keys_state_id(), keys_state));
        drums::set_open_clip(ctx, self.editor.clip());
    }

    /// Give the keys to the part of the window under a click.
    pub(super) fn focus_by_click(&mut self, press: Option<egui::Pos2>) {
        // A click gives the keys to the clip editor or to the other views.
        // The editor uses the keys before the views in this frame.
        if let Some(position) = press {
            self.editor
                .set_focus(self.editor_rect.is_some_and(|rect| rect.contains(position)));
            // The browser list keeps the keys only while the clicks are in it.
            // In its own window the browser has its own keys.
            let in_browser = self
                .browser
                .rect()
                .is_some_and(|rect| rect.contains(position));
            if !in_browser && !self.settings.saved().browser_window {
                self.browser.set_keys(false);
            }
        }
    }
}
