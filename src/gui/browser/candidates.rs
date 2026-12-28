//! The candidates in the browser: the section at the top of the list, the mark "◆",
//! and the compare, which shows only the candidates and walks around them.

use eframe::egui::{
    self, Align, Button, Event, Key, Layout, Modifiers, Rect, RichText, Ui, UiBuilder,
};
use sounder_ui::cell;

use super::super::actions::{Action, BrowserAction, SoundAction};
use super::keys::PresetTarget;
use super::preview::stop_sound;
use super::{BrowserUi, Section, walk};
use crate::controller::{Controller, Place};
use crate::gui::info::Hint;

/// The text at the bottom while a compare has one row.
pub const ONE_LEFT: &str = "One candidate is left. Enter uses it.";

/// A compare that runs: the row that was selected before it, and its place.
pub struct Compare {
    selected: Option<String>,
    selected_at: usize,
}

/// The full list in its last frame. A change of the candidates moves the rows below their
/// section: the list then finds the selected row and the scroll place again.
#[derive(Default)]
pub struct Placed {
    candidates: Vec<String>,
    samples_only: bool,
    /// The number of all rows.
    rows: usize,
    /// The number of rows and the height of the section "Candidates".
    pub section: (usize, f32),
}

/// The rows of a compare in one frame. Both are empty without a compare.
#[derive(Default)]
pub struct Compared {
    /// The places of the rows in the section "Candidates".
    pub rows: Vec<usize>,
    /// The number of candidates that the place of the hot-swap does not take.
    pub hidden: usize,
}

/// The keys of the list for the candidates.
pub struct Keys {
    /// Right: add the row.
    pub add: bool,
    /// Left: remove the row.
    pub remove: bool,
    /// Shift+Right: start or end the compare.
    pub compare: bool,
}

/// Take the keys for the candidates. A held key counts one time: it must not remove all
/// rows of a compare. Alt+Right and Shift+Left stay for the views.
pub fn take_keys(ui: &Ui) -> Keys {
    let take = |wanted: Modifiers, wanted_key: Key| {
        ui.input_mut(|i| {
            let presses = i.events.iter().filter_map(|event| match event {
                Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } => (*key == wanted_key && *modifiers == wanted).then_some(*repeat),
                _ => None,
            });
            let presses: Vec<bool> = presses.collect();
            if !presses.is_empty() {
                i.consume_key(wanted, wanted_key);
            }
            presses.contains(&false)
        })
    };
    Keys {
        compare: take(Modifiers::SHIFT, Key::ArrowRight),
        add: take(Modifiers::NONE, Key::ArrowRight),
        remove: take(Modifiers::NONE, Key::ArrowLeft),
    }
}

/// Give the rows of a compare: the candidates that the place of a hot-swap takes. During
/// the hot-swap of a sample, `section` has only samples.
pub fn fitting(controller: &Controller, swap: Option<Place>, section: &Section) -> Vec<usize> {
    let samples = swap.is_some_and(|place| controller.sample_place(place).is_some());
    let fits = |index: &usize| match swap {
        Some(place) if !samples => {
            let item = &section.entries[*index].item;
            controller.plan_item_drop(item, place).is_ok()
        }
        _ => true,
    };
    (0..section.entries.len()).filter(fits).collect()
}

/// Show "Compare" and "Clear" at the right end of `ui`. Tell if the person clicked
/// "Compare".
fn buttons(ui: &mut Ui, compares: bool, actions: &mut Vec<Action>) -> bool {
    let clear = ui
        .small_button("Clear")
        .hint("Remove all candidates. The message has an \"Undo\".");
    if clear.clicked() {
        actions.push(BrowserAction::ClearCandidates.into());
    }
    let hint = if compares {
        "Show the full list again (Shift+Right)"
    } else {
        "Show only the candidates and hear them one after the other (Shift+Right). \
         Left removes the weaker one, Enter uses the row"
    };
    let compare = ui.add(Button::new("Compare").small().selected(compares));
    compare.hint(hint).clicked()
}

/// Show the buttons of the section "Candidates" at the right end of its header `header`.
/// Tell if the person clicked "Compare".
pub fn header_buttons(ui: &mut Ui, header: Rect, actions: &mut Vec<Action>) -> bool {
    let rect = Rect::from_x_y_ranges(ui.max_rect().x_range(), header.y_range());
    // A child without room in the parent: the header has the room.
    let builder = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::right_to_left(Align::Center));
    buttons(&mut ui.new_child(builder), false, actions)
}

/// Show the line over the rows of a compare: "2 of 5", the number of candidates that the
/// place of the hot-swap does not take, and the buttons.
pub fn compare_line(
    ui: &mut Ui,
    at: usize,
    count: usize,
    hidden: usize,
    actions: &mut Vec<Action>,
) -> bool {
    ui.horizontal(|ui| {
        cell::strong_value_text(ui, &format!("{} of {count}", at + 1), 8)
            .hint("The place of the selected row in the candidates");
        let layout = Layout::right_to_left(Align::Center);
        ui.with_layout(layout, |ui| {
            let clicked = buttons(ui, true, actions);
            if hidden > 0 {
                let text = RichText::new(format!("+{hidden}")).weak();
                ui.add(egui::Label::new(text).truncate())
                    .hint(format!("{hidden} more candidates do not fit this place"));
            }
            clicked
        })
        .inner
    })
    .inner
}

impl BrowserUi {
    /// Tell if a selected row plays: "Preview" is on, or a compare runs.
    pub(super) fn plays(&self) -> bool {
        self.preview || self.compare.is_some()
    }

    /// The selected row for the settings: a compare does not change it.
    pub(super) fn saved_row(&self) -> &Option<String> {
        let before = self.compare.as_ref().map(|compare| &compare.selected);
        before.unwrap_or(&self.selected)
    }

    /// Start a compare of the candidates `rows` at the selected row or at the first one,
    /// or end it. `hidden` candidates do not fit the place of the hot-swap.
    pub(super) fn switch_compare(&mut self, ui: &Ui, rows: &[String], hidden: usize) {
        if self.compare.is_some() {
            self.end_compare();
            return;
        }
        if rows.is_empty() {
            self.note = Some(if hidden > 0 {
                "No candidate fits this place.".to_owned()
            } else {
                "No candidates yet. Right adds the selected row.".to_owned()
            });
            return;
        }
        let selected = self.selected.take();
        let at = rows.iter().position(|key| Some(key) == selected.as_ref());
        let at = at.unwrap_or(0);
        self.compare = Some(Compare {
            selected,
            selected_at: self.selected_at,
        });
        self.selected = Some(rows[at].clone());
        self.selected_at = at;
        self.scroll_to_selected = true;
        self.note = None;
        self.keys = true;
        self.wait_for_rest(ui);
    }

    /// Give the rows of a compare from the section "Candidates". Before that, start or end
    /// the compare if the person asked for it.
    pub(super) fn compared_rows(
        &mut self,
        ui: &Ui,
        controller: &Controller,
        section: &Section,
        target: &PresetTarget,
        actions: &mut Vec<Action>,
    ) -> Compared {
        let toggle = self.items.generation() > 0 && std::mem::take(&mut self.toggle_compare);
        if !toggle && self.compare.is_none() {
            return Compared::default();
        }
        let swap = self.hot_swap.as_ref().map(|(place, _)| *place);
        let rows = fitting(controller, swap, section);
        let keys: Vec<String> = rows.iter().map(|&i| section.keys[i].clone()).collect();
        let all = controller.candidates().keys().iter();
        let hidden = all.filter(|key| self.find(key).is_some()).count() - rows.len();
        if toggle {
            self.switch_compare(ui, &keys, hidden);
            if self.compare.is_none() {
                stop_sound(controller, target, actions);
            }
        }
        self.check_compare(&keys);
        Compared { rows, hidden }
    }

    /// End a compare: the full list shows the row from before it.
    pub fn end_compare(&mut self) {
        if let Some(before) = self.compare.take() {
            self.selected = before.selected;
            self.selected_at = before.selected_at;
            self.rest.cancel();
            self.note = None;
        }
    }

    /// Keep a compare in a good state: it ends without a row, and one of its rows is
    /// always selected. An agent or the menu can remove the selected row.
    pub(super) fn check_compare(&mut self, rows: &[String]) {
        if self.compare.is_none() {
            return;
        }
        if rows.is_empty() {
            self.end_compare();
        } else if let Some(at) = walk::position(rows, self.selected.as_deref(), self.selected_at) {
            self.selected_at = at;
        } else {
            self.selected_at = self.selected_at.min(rows.len() - 1);
            self.selected = Some(rows[self.selected_at].clone());
        }
    }

    /// Remove the selected candidate. In a compare and in the section "Candidates", the
    /// next one gets the selection and plays.
    pub(super) fn remove_selected(
        &mut self,
        ui: &Ui,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        if !controller.candidates().has(&key) {
            return;
        }
        let rows = match &self.compare {
            Some(_) => self.visible.len(),
            None => self.placed.section.0,
        };
        let at = walk::position(&self.visible, Some(&key), self.selected_at);
        if let Some(at) = at.filter(|at| *at < rows)
            && rows > 1
        {
            self.select((at + 1) % rows);
            self.wait_for_rest(ui);
        } else if self.compare.is_some() && controller.trying().is_some() {
            // The last one is out: the compare ends, and its sound goes too.
            actions.push(SoundAction::DropTry.into());
        }
        actions.push(BrowserAction::RemoveCandidate(key).into());
    }

    /// Find the selected row again after a change of the candidates or of the samples-only
    /// list. Give the change of the height of the section "Candidates" when the rows below
    /// it must keep their place in a list that is scrolled to `offset`.
    pub(super) fn settle(
        &mut self,
        candidates: &[String],
        samples_only: bool,
        section: (usize, f32),
        offset: f32,
    ) -> Option<f32> {
        let filtered = self.placed.samples_only != samples_only;
        let changed = filtered || self.placed.candidates != candidates;
        let old = std::mem::replace(
            &mut self.placed,
            Placed {
                candidates: Vec::new(),
                samples_only,
                rows: self.visible.len(),
                section,
            },
        );
        if !changed {
            self.placed.candidates = old.candidates;
            return None;
        }
        self.placed.candidates = candidates.to_vec();
        // The section is the first one: a row below it keeps its distance to the end.
        let near = if self.selected_at >= old.section.0 {
            (self.selected_at + self.visible.len()).saturating_sub(old.rows)
        } else {
            self.selected_at
        };
        if let Some(at) = walk::position(&self.visible, self.selected.as_deref(), near) {
            self.selected_at = at;
            self.scroll_to_selected |= filtered;
        }
        let height = section.1 - old.section.1;
        (!filtered && offset > 0.0 && offset >= old.section.1 && height != 0.0).then_some(height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The hot-swap of a device takes no instrument. Without a hot-swap each item fits.
    #[test]
    fn a_compare_has_only_the_items_that_fit_the_place() {
        use crate::browser::{BrowserItem, ScanInput, scan};
        use sounder_engine::ChannelTarget;
        let mut c = crate::controller::offline_controller();
        let catalog = scan(&ScanInput::new(&c, Vec::new()));
        let pick = |key: &str| catalog.find(key).unwrap().clone();
        let entries = vec![
            pick("effect:eq"),
            pick("instrument:drums"),
            pick("effect:reverb"),
        ];
        let section = Section {
            title: String::new(),
            salt: String::new(),
            keys: entries.iter().map(|e| e.item.key()).collect(),
            entries,
            groups: Vec::new(),
            open: true,
            candidates: true,
        };
        let BrowserItem::Effect(eq) = &section.entries[0].item else {
            panic!("an effect");
        };
        let eq = BrowserItem::Effect(eq.clone());
        let end = Place::Chain(ChannelTarget::Master, None);
        let owner = c.use_item_owner(&eq, end).unwrap().unwrap();
        let place = Place::Replace(owner);
        assert_eq!(fitting(&c, Some(place), &section), [0, 2]);
        assert_eq!(fitting(&c, None, &section), [0, 1, 2]);
    }

    /// The selected row stays the one in its folder when its copy shows in the section.
    #[test]
    fn a_new_candidate_does_not_move_the_selection_or_a_scrolled_list() {
        let mut state = BrowserUi {
            visible: rows(&["a", "b", "c"]),
            ..BrowserUi::default()
        };
        assert_eq!(state.settle(&[], false, (0, 0.0), 0.0), None);
        state.selected = Some("b".into());
        state.selected_at = 1;
        state.visible = rows(&["b", "a", "b", "c"]);
        let shift = state.settle(&rows(&["b"]), false, (1, 40.0), 100.0);
        assert_eq!((shift, state.selected_at), (Some(40.0), 2));
        // The same list again: nothing to do.
        let again = state.settle(&rows(&["b"]), false, (1, 40.0), 140.0);
        assert_eq!((again, state.selected_at), (None, 2));
        // At the top the section shows: no scroll.
        state.visible = rows(&["b", "c", "a", "b", "c"]);
        let shift = state.settle(&rows(&["b", "c"]), false, (2, 60.0), 0.0);
        assert_eq!((shift, state.selected_at), (None, 3));
        // The hot-swap of a sample hides the rows before the folder.
        state.visible = rows(&["b", "c"]);
        state.scroll_to_selected = false;
        assert_eq!(state.settle(&[], true, (0, 0.0), 90.0), None);
        assert_eq!(state.selected_at, 0);
        assert!(state.scroll_to_selected);
    }

    #[test]
    fn a_compare_gives_the_old_row_back_and_always_has_a_row() {
        let mut state = BrowserUi {
            selected: Some("x".into()),
            selected_at: 7,
            ..BrowserUi::default()
        };
        let list = rows(&["a", "b", "c"]);
        let ctx = egui::Context::default();
        let start = |state: &mut BrowserUi, rows: &[String], hidden: usize| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                if state.compare.is_none() {
                    state.switch_compare(ui, rows, hidden);
                }
            });
            output.textures_delta.clear();
        };
        start(&mut state, &[], 0);
        assert!(state.compare.is_none());
        assert!(state.note.as_deref().unwrap().starts_with("No candidates"));
        start(&mut state, &[], 2);
        assert!(
            state
                .note
                .as_deref()
                .unwrap()
                .starts_with("No candidate fits")
        );
        start(&mut state, &list, 0);
        assert!(state.plays() && state.keys && !state.preview);
        assert_eq!(state.selected.as_deref(), Some("a"));
        assert_eq!(state.saved_row().as_deref(), Some("x"));
        // An agent removes the selected row.
        state.check_compare(&rows(&["b", "c"]));
        assert_eq!(state.selected.as_deref(), Some("b"));
        state.check_compare(&[]);
        assert!(state.compare.is_none() && !state.plays());
        assert_eq!(
            (state.selected.as_deref(), state.selected_at),
            (Some("x"), 7)
        );
    }
}
