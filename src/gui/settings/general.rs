//! The tab "General" of the Settings window: the start project, the transport
//! and the editors.

use eframe::egui::{ComboBox, Grid, Ui};

use super::SettingsUi;
use crate::gui::info::Hint;
use crate::settings::{SIDE_BY_SIDE_WIDTH, Settings, StartWith};

impl SettingsUi {
    /// Show the start project, the transport and the settings of the editors.
    pub(super) fn general_section(&mut self, ui: &mut Ui) {
        Grid::new("settings-general").num_columns(2).show(ui, |ui| {
            ui.label("At start");
            ComboBox::from_id_salt("settings-start")
                .selected_text(self.draft.start_with.label())
                .show_ui(ui, |ui| {
                    for choice in StartWith::ALL {
                        ui.selectable_value(&mut self.draft.start_with, choice, choice.label());
                    }
                })
                .response
                .hint(
                    "The project that opens when Sounder starts without a file. Without the \
                     last project, the default template opens, else the demo.",
                );
            ui.end_row();

            ui.label("Warp new loops");
            ui.checkbox(
                &mut self.draft.warp_new_loops,
                "Loops follow the project tempo",
            )
            .hint(
                "An imported loop with a tempo in its name, or with a clear beat, gets warp \
                     with its tempo. Other files keep their speed.",
            );
            ui.end_row();

            ui.label("Bottom area");
            ui.checkbox(
                &mut self.draft.side_by_side,
                "Devices and clip side by side",
            )
            .hint_with(|| {
                format!(
                    "In a window wider than {SIDE_BY_SIDE_WIDTH} points, the clip editor and the \
                     devices show at the same time. The devices are on the right."
                )
            });
            ui.end_row();

            ui.label("Space starts at");
            ui.horizontal(|ui| {
                for (start, name) in crate::settings::SpaceStart::ALL {
                    ui.radio_value(&mut self.draft.space_starts_at, start, name);
                }
            })
            .response
            .hint(
                "Play position: Space pauses the song and continues from the same place, or from \
                 your click after the stop. Start marker: a stop does not move the ▶ of the \
                 timeline ruler, and Space starts there again.",
            );
            ui.end_row();

            ui.label("Clip editor");
            ui.vertical(|ui| {
                ui.checkbox(
                    &mut self.draft.open_recorded_clip,
                    "Open the clip after a slot recording",
                );
                ui.checkbox(&mut self.draft.play_steps, "Play steps on click")
                    .hint(
                        "A click that sets a step in the step view also plays the pad. While the \
                         song plays, the click is silent.",
                    );
            });
            ui.end_row();

            ui.label("Browser");
            ui.checkbox(&mut self.draft.heard_marks, "Mark the heard sounds")
                .hint("A sound that you heard in this run gets a ✓ at the right end of its row");
            ui.end_row();

            ui.label("Notes");
            ui.checkbox(
                &mut self.draft.show_last_work,
                "Show the last work in Notes",
            )
            .hint("The window \"Notes\" (F3) shows the last 5 edits before the last save");
            ui.end_row();

            ui.label("Mouse wheel");
            ui.checkbox(&mut self.draft.wheel_knobs, "The mouse wheel turns knobs")
                .hint(
                    "Put the pointer on a knob, a slider or a handle of a graph, wait for a \
                     moment, then turn the wheel: 1 % of the range for each step, with Shift \
                     0.1 %. A panel \
                     that scrolls under the pointer changes no value. Off: the wheel only scrolls.",
                );
            ui.end_row();

            ui.label("Knobs");
            ui.checkbox(&mut self.draft.knob_marks, "Marks hold a knob")
                .hint(
                    "A drag stops for a short way at the default value and at useful values, for \
                     example 0 dB or 50 %, then it goes on. This is also for sliders, faders and \
                     the handles of graphs. Shift: fine steps without marks. Ctrl: only from \
                     mark to mark.",
                );
            ui.end_row();

            ui.label("New versions");
            let allowed = &mut self.draft.updates.allowed;
            let mut on = *allowed == Some(true);
            if ui
                .checkbox(&mut on, "Check for a new version at the start")
                .hint(
                    "At most one time each day, Sounder asks GitHub for the number of the latest \
                     version. The request has no data about you or this computer. Help (F1) → \
                     \"Check now\" checks at any time.",
                )
                .changed()
            {
                *allowed = Some(on);
            }
            ui.end_row();
        });
    }

    /// Put the default values of the tab from `new` into the draft.
    pub(super) fn reset_general(&mut self, new: Settings) {
        let draft = &mut self.draft;
        draft.start_with = new.start_with;
        draft.space_starts_at = new.space_starts_at;
        draft.warp_new_loops = new.warp_new_loops;
        draft.side_by_side = new.side_by_side;
        draft.open_recorded_clip = new.open_recorded_clip;
        draft.play_steps = new.play_steps;
        draft.heard_marks = new.heard_marks;
        draft.show_last_work = new.show_last_work;
        draft.wheel_knobs = new.wheel_knobs;
        draft.knob_marks = new.knob_marks;
        // Off as at the first start, but an answered question does not come again.
        draft.updates.allowed = draft.updates.allowed.map(|_| false);
    }
}
