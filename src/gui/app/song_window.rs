//! "Make song": the lines of the grid go into the arrangement.

use eframe::egui::{self, Key};

use super::SounderApp;
use super::tabs_view::View;
use crate::controller::{ArrangeError, ArrangePlace, Controller, GridPart};
use crate::gui::actions::{Action, SceneAction};
use crate::gui::info::Hint;

/// The question of "Make song".
pub(in crate::gui) struct MakeSong {
    /// The chosen place.
    pub(in crate::gui) place: ArrangePlace,
    /// Why the copy before a "Replace" cannot be written: the window then asks again.
    pub(super) no_copy: Option<String>,
}

impl SounderApp {
    /// Copy a part of the grid into the arrangement, show the Arrangement view
    /// with the new clips selected, and tell what was made.
    pub(super) fn copy_grid_part(
        &mut self,
        controller: &mut Controller,
        part: &GridPart,
        place: ArrangePlace,
    ) {
        let had_song = controller.arrangement_content().is_some();
        match controller.copy_to_arrangement(part, place) {
            Ok(arranged) => {
                // A new result ends the message of the last Replace.
                self.toasts.end();
                self.activate_tab(controller, View::Arrangement.tab());
                self.arrangement.clear_selection();
                self.arrangement.select_pasted(&arranged.clips);
                if arranged.lines > 0 {
                    self.arrangement
                        .show_range_soon(arranged.start, arranged.end);
                }
                let mut text = arranged.text;
                if arranged.copy.is_some() {
                    text += " The arrangement from before is in File → Versions….";
                }
                self.show_done(controller, text);
                // The message of a Replace stays longer than all others.
                let replaces = matches!(place, ArrangePlace::Replace | ArrangePlace::ReplaceNoCopy);
                if replaces && had_song {
                    self.toasts.hold();
                }
            }
            Err(ArrangeError::NoCopy(text)) => {
                self.make_song = Some(MakeSong {
                    place,
                    no_copy: Some(text),
                });
            }
            Err(ArrangeError::Other(text)) => self.add_error(text),
        }
    }

    /// Show the question of "Make song" for a song with an arrangement: at the
    /// end, or in place of the arrangement. Enter or OK does it. A "Replace" without its
    /// copy needs a second click: Enter does not do it.
    pub(super) fn make_song_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let Some(question) = &mut self.make_song else {
            return;
        };
        let Some(content) = controller.arrangement_content() else {
            self.make_song = None;
            return;
        };
        let bar = controller.tick_bar(controller.song_end());
        let (mut ok, mut done) = (false, false);
        egui::Modal::new(egui::Id::unique("make song")).show(ctx, |ui| {
            ui.set_max_width(640.0);
            let (enter, escape) =
                ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if let Some(error) = &question.no_copy {
                ui.heading("Replace without a copy?");
                ui.label(format!(
                    "Nothing changed. Sounder cannot keep a copy of the project. {error}."
                ));
                ui.label(format!(
                    "Replace removes {content}. Then only Undo brings it back, until you \
                     close the project."
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Replace without a copy").clicked() {
                        question.place = ArrangePlace::ReplaceNoCopy;
                        ok = true;
                    }
                    done = ui.button("Cancel").clicked() || escape;
                });
                return;
            }
            let place = &mut question.place;
            ui.heading("Make the song from the lines");
            ui.label("The lines go into the arrangement one after the other, each with its repeats and a locator.");
            ui.add_space(6.0);
            ui.radio_value(place, ArrangePlace::End, format!("At the end, from bar {bar}"))
                .hint("The arrangement stays. The lines come after it.");
            ui.radio_value(place, ArrangePlace::Replace, "Replace the arrangement")
                .hint("The lines start at bar 1. The clips in the Session stay.");
            // The text always has its place: a choice moves no control.
            let text = format!(
                "Replace removes {content}. Undo or File → Versions… brings it back."
            );
            if *place == ArrangePlace::Replace {
                ui.label(text);
            } else {
                ui.weak(text);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ok = ui.button("Make song").clicked() || enter;
                done = ui.button("Cancel").clicked() || escape;
            });
        });
        if ok {
            actions.push(SceneAction::ToArrangement(GridPart::AllLines, question.place).into());
        }
        if ok || done {
            self.make_song = None;
        }
    }
}
