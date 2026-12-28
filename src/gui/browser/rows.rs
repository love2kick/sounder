//! The rows of the browser: the sections and the items.

use eframe::egui::{
    self, Align, Button, CollapsingHeader, Color32, Rect, Response, RichText, Sense, Ui, vec2,
};
use sounder_engine::ChannelTarget;

use super::drops::BrowserDrag;
use super::keys::PresetTarget;
use super::lists::Section;
use super::preview::{hear, preset_card, sample_facts};
use super::{BrowserUi, candidates};
use crate::browser::sort::Group;
use crate::browser::{BrowserItem, Entry, Kind};
use crate::candidates::{Candidates, MAX_CANDIDATES};
use crate::controller::Place;
use crate::gui::actions::{Action, BrowserAction, SoundAction, WindowAction};
use crate::gui::info::Hint;
use crate::settings::Settings;

/// The width of the cell of one mark at the right end of a row in points.
const MARK_WIDTH: f32 = 16.0;

/// The mark cells of a row, from the right: "✓" and "◆".
const MARK_CELLS: usize = 2;

/// The cell of the mark "✓", counted from the right end of the row.
const HEARD_CELL: usize = 0;

/// The cell of the mark "◆", counted from the right end of the row.
const CANDIDATE_CELL: usize = 1;

/// The rows of the browser and what they need.
pub(super) struct Rows<'a, F> {
    pub(super) state: &'a mut BrowserUi,
    pub(super) settings: &'a Settings,
    pub(super) candidates: &'a Candidates,
    pub(super) actions: &'a mut Vec<Action>,
    pub(super) place: &'a F,
    pub(super) preset_target: &'a PresetTarget<'a>,
}

impl<F: Fn(&BrowserItem, &Option<(Place, String)>) -> Place> Rows<'_, F> {
    /// Ask for an action.
    fn push(&mut self, action: impl Into<Action>) {
        self.actions.push(action.into());
    }

    /// Show one section with its entries, in subgroups if the entries have groups.
    ///
    /// An empty section is not shown, except "Candidates" when it is full of files that
    /// are gone: its "Clear" makes room. During a search all sections start
    /// open. The search has its own open state, so the folders of the tree
    /// stay as the user left them. With `reveal`, the section and the subgroup of the
    /// selected row open, and the list scrolls to the row.
    pub(super) fn section(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        searching: bool,
        reveal: bool,
    ) {
        let (entries, keys) = (&section.entries, &section.keys);
        let full = section.candidates && self.candidates.keys().len() == MAX_CANDIDATES;
        if entries.is_empty() && !full {
            return;
        }
        let (top, before) = (ui.cursor().top(), self.state.next_visible.len());
        let selected = reveal.then(|| self.state.selected.clone()).flatten();
        let shows = |index: usize| selected.as_ref() == Some(&keys[index]);
        // The headers open with an animation: the row has its place at the end of it.
        let mut opened = true;
        let (title, cut) = header_title(ui, &section.title, entries.len());
        let shown = CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("browser section", &section.salt, searching))
            .default_open(section.open || searching)
            .open(reveal.then_some(true))
            .show(ui, |ui| {
                for Group { title: group, rows } in &section.groups {
                    if group.is_empty() {
                        for index in rows.clone() {
                            self.row(ui, &entries[index], &keys[index], shows(index));
                        }
                    } else {
                        let holds = reveal && rows.clone().any(shows);
                        let count = rows.len();
                        let (title, cut) = header_title(ui, group, count);
                        let shown = CollapsingHeader::new(title)
                            .id_salt(("browser group", &section.salt, group, searching))
                            .default_open(searching)
                            .open(holds.then_some(true))
                            .show(ui, |ui| {
                                for index in rows.clone() {
                                    self.row(ui, &entries[index], &keys[index], shows(index));
                                }
                            });
                        opened &= !holds || shown.fully_open();
                        if cut {
                            shown.header_response.hint(format!("{group} ({count})"));
                        }
                    }
                }
            });
        if cut {
            let full = format!("{} ({})", section.title, entries.len());
            shown.header_response.clone().hint(full);
        }
        if section.candidates {
            let header = shown.header_response.rect;
            if candidates::header_buttons(ui, header, self.actions) {
                self.state.toggle_compare = true;
                ui.ctx().request_repaint();
            }
            let rows = self.state.next_visible.len() - before;
            self.state.section = (rows, ui.cursor().top() - top);
        }
        if reveal {
            self.state.reveal = !(opened && shown.fully_open());
            ui.ctx().request_repaint();
        }
    }

    /// Show one item: click, double-click, drag, its marks and its menu. With `reveal`,
    /// the list scrolls to the row.
    pub(super) fn row(&mut self, ui: &mut Ui, entry: &Entry, key: &str, reveal: bool) {
        let selected = self.state.selected.as_deref() == Some(key);
        let at = self.state.next_visible.len();
        if reveal {
            self.state.selected_at = at;
        }
        let scrolls = selected && self.state.scroll_to_selected && self.state.selected_at == at;
        if let Some(height) = self.state.row_height
            && !(scrolls || reveal)
            && let size = vec2(ui.available_width(), height)
            && !ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, size))
        {
            ui.allocate_exact_size(size, Sense::hover());
            self.state.next_visible.push(key.to_owned());
            return;
        }
        let favorite = self.settings.favorites.iter().any(|f| f == key);
        let mut text = if favorite {
            format!("★ {}", entry.name)
        } else {
            entry.name.clone()
        };
        if !entry.badge.is_empty() {
            text = format!("{text}  [{}]", entry.badge);
        }
        let kind = entry.kind();
        let heard = self.settings.heard_marks && self.state.heard.has(key);
        let candidate = self.candidates.has(key);
        // One widget that takes clicks and drags: in egui 0.38 a widget inside
        // `dnd_drag_source` gets no click (D17 in the plan).
        // A stable ID for each row: the rows outside the view take no IDs,
        // and a drag that scrolls the list must keep the ID of its row (D55).
        let row = ui.push_id(("browser row", &key), |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(kind.label())
                        .small()
                        .monospace()
                        .color(crate::gui::theme::on_color(kind_color(kind)))
                        .background_color(kind_color(kind)),
                );
                // A long name ends with "…": the panel keeps its width. The hover shows the name.
                // The cells of the marks have their room in each row: a mark moves nothing.
                let marks = MARK_CELLS as f32 * MARK_WIDTH + ui.spacing().item_spacing.x;
                let width = (ui.available_width() - marks).max(0.0);
                let name = ui.scope(|ui| {
                    ui.set_max_width(width);
                    ui.add(
                        Button::selectable(selected, text)
                            .truncate()
                            .sense(Sense::click_and_drag()),
                    )
                });
                let mark = ("◆", "A candidate. Shift+Right compares the candidates");
                mark_cell(ui, CANDIDATE_CELL, candidate.then_some(mark));
                mark_cell(ui, HEARD_CELL, heard.then_some(("✓", "Heard in this run")));
                name.inner
            })
        });
        self.state.row_height = Some(row.response.rect.height());
        let response = row.inner.inner;
        // The payload only for a drag: a copy of the item for each row and
        // frame costs an allocation for nothing.
        if response.drag_started() {
            response.dnd_set_drag_payload(BrowserDrag(entry.item.clone()));
        }
        // egui sets the payload only in the frame where the drag starts: a
        // row that was not drawn in that frame (a second pass of the frame)
        // gets it in the next frame (D55).
        if response.dragged() && !egui::DragAndDrop::has_any_payload(ui.ctx()) {
            egui::DragAndDrop::set_payload(ui.ctx(), BrowserDrag(entry.item.clone()));
        }
        self.state.next_visible.push(key.to_owned());
        if scrolls || reveal {
            // Without an animation: a held key must not run out of the view.
            let align = reveal.then_some(Align::Center);
            response.scroll_to_me_animation(align, egui::style::ScrollAnimation::none());
        }
        let response = self.hover(entry, response);
        // The window tools of agents press the center of the bounds: give
        // the part of a row at the list edge that takes the press, and hide
        // a row under the edge (D55).
        let visible = response.rect.intersect(ui.clip_rect());
        if visible != response.rect {
            ui.ctx().accesskit_node_builder(response.id, |node| {
                if visible.is_positive() {
                    node.set_bounds(egui::accesskit::Rect {
                        x0: visible.min.x.into(),
                        y0: visible.min.y.into(),
                        x1: visible.max.x.into(),
                        y1: visible.max.y.into(),
                    });
                } else {
                    node.set_hidden();
                }
            });
        }
        if response.clicked() {
            self.state.selected = Some(key.to_owned());
            self.state.selected_at = at;
            self.state.keys = true;
            self.state.rest.cancel();
            self.state.note = None;
            if self.state.plays() {
                hear(self.preset_target, entry, self.actions);
            }
        }
        if response.double_clicked() {
            let place = (self.place)(&entry.item, &self.state.hot_swap);
            self.state
                .use_entry(self.preset_target, entry, place, self.actions);
        }
        response.context_menu(|ui| {
            let place = (self.place)(&entry.item, &self.state.hot_swap);
            if ui.button(add_text(place)).clicked() {
                self.state
                    .use_entry(self.preset_target, entry, place, self.actions);
                ui.close();
            }
            if ui.button("Add to a new track").clicked() {
                self.actions
                    .push(SoundAction::Use(entry.item.clone(), Place::NewTrack).into());
                ui.close();
            }
            if let BrowserItem::Track(path) = &entry.item {
                if self.settings.default_midi_track.as_ref() == Some(path) {
                    crate::gui::menus::factory_midi_track_item(ui, self.actions);
                } else if ui
                    .button("Use as default MIDI track")
                    .hint("Each new MIDI track (Ctrl+Shift+T) is a copy of this track")
                    .clicked()
                {
                    self.push(WindowAction::DefaultMidiTrack(Some(path.clone())));
                    ui.close();
                }
            }
            if entry.item.can_preview() && ui.button("Preview").clicked() {
                self.push(SoundAction::Preview(entry.item.clone()));
                ui.close();
            }
            let favorite_text = if favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            };
            if ui.button(favorite_text).clicked() {
                self.push(BrowserAction::Favorite(key.to_owned()));
                ui.close();
            }
            if candidate {
                if ui.button("Remove from candidates").clicked() {
                    self.push(BrowserAction::RemoveCandidate(key.to_owned()));
                    ui.close();
                }
            } else if ui
                .button("Add to candidates")
                .hint("Put it aside to compare it later (Right in the list)")
                .clicked()
            {
                self.push(BrowserAction::AddCandidate(key.to_owned()));
                ui.close();
            }
            let marks = self.state.heard.len();
            if self.settings.heard_marks
                && marks > 0
                && ui
                    .button(format!("Clear the heard marks ({marks})"))
                    .hint("Remove the ✓ of all rows")
                    .clicked()
            {
                self.actions.push(BrowserAction::ClearHeardMarks.into());
                ui.close();
            }
        });
    }
}

impl<F> Rows<'_, F> {
    /// Show the hover card of a row: the facts and the waveform of an audio
    /// file, the device and the tags of a preset, or the hover text.
    fn hover(&mut self, entry: &Entry, response: Response) -> Response {
        // The text only for the row under the pointer.
        if !response.contains_pointer() {
            return response;
        }
        let text = hover_text(entry);
        match &entry.item {
            BrowserItem::Sample(path) if entry.kind() == Kind::Sample => {
                if response.hovered() {
                    crate::gui::info::set(&response.ctx, &text);
                }
                let samples = &mut self.state.samples;
                response.on_hover_ui(|ui| {
                    ui.label(RichText::new(&entry.name).strong());
                    sample_facts(ui, samples, path, 220.0, true);
                    ui.weak("Double-click: add. Drag: a track, a slot or a pad.");
                })
            }
            BrowserItem::Preset { .. } => {
                if response.hovered() {
                    crate::gui::info::set(&response.ctx, &text);
                }
                response.on_hover_ui(|ui| preset_card(ui, entry))
            }
            BrowserItem::Track(path) => match crate::presets::description(path) {
                Some(description) => response.hint(format!("{text}\n{description}")),
                None => response.hint(text),
            },
            _ => response.hint(text),
        }
    }
}

/// Show the cell `cell` of the marks at the right end of a row (0 is the last one),
/// with a mark and its hint, or empty. The cell has the same place in both cases.
fn mark_cell(ui: &mut Ui, cell: usize, mark: Option<(&str, &str)>) {
    let right = ui.max_rect().right() - cell as f32 * MARK_WIDTH;
    let rect = Rect::from_x_y_ranges(right - MARK_WIDTH..=right, ui.min_rect().y_range());
    let response = ui.allocate_rect(rect, Sense::hover());
    let Some((mark, hint)) = mark else {
        return;
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = crate::gui::theme::Palette::of(ui.visuals()).ok;
    let place = egui::Align2::CENTER_CENTER;
    ui.painter().text(rect.center(), place, mark, font, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, mark));
    response.hint(hint);
}

/// Give the title of a header with its `count`, and tell if it is cut. A name that
/// is too long ends with "…": a wide header would push the marks of the rows out of view.
fn header_title(ui: &Ui, name: &str, count: usize) -> (String, bool) {
    let spacing = ui.spacing();
    let room = ui.available_width() - spacing.indent - 2.0 * spacing.button_padding.x;
    let fits = |text: &str| {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let galley = (ui.painter()).layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
        galley.size().x <= room
    };
    let full = format!("{name} ({count})");
    if fits(&full) {
        return (full, false);
    }
    let ends: Vec<usize> = name.char_indices().map(|(at, _)| at).collect();
    let cut = |end: usize| format!("{}… ({count})", name[..end].trim_end());
    let short = ends.partition_point(|&end| fits(&cut(end)));
    (cut(short.checked_sub(1).map_or(0, |n| ends[n])), true)
}

/// The color of the badge of a kind.
fn kind_color(kind: Kind) -> Color32 {
    match kind {
        Kind::Instrument => Color32::from_rgb(52, 101, 164),
        Kind::MidiEffect => Color32::from_rgb(117, 80, 123),
        Kind::AudioEffect => Color32::from_rgb(78, 154, 6),
        Kind::Preset => Color32::from_rgb(206, 92, 0),
        Kind::Track => Color32::from_rgb(92, 53, 102),
        Kind::Kit => Color32::from_rgb(164, 0, 0),
        Kind::Sample => Color32::from_rgb(6, 152, 154),
        Kind::MidiFile => Color32::from_rgb(136, 138, 133),
        Kind::Wavetable => Color32::from_rgb(196, 160, 0),
    }
}

/// The text of the "add" menu item for a place.
fn add_text(place: Place) -> String {
    match place {
        Place::Replace(_) | Place::Pad(..) => "Replace (hot-swap)".to_owned(),
        Place::Track(track) | Place::Timeline(track, _) => format!("Add to track {track}"),
        Place::Chain(ChannelTarget::Track(track), _) => format!("Add to track {track}"),
        Place::Chain(ChannelTarget::Return(id), _) => format!("Add to return {id}"),
        Place::Chain(ChannelTarget::Master, _) => "Add to the master".to_owned(),
        Place::Slot(track, scene) => format!("Load into slot {} of track {track}", scene + 1),
        Place::RackChain(..) => "Add to the chain".to_owned(),
        Place::NewTrack => "Add to a new track".to_owned(),
        Place::After(track) => format!("Add to a new track after track {track}"),
    }
}

/// The hover text of an entry: the kind, the detail and how to use it.
fn hover_text(entry: &Entry) -> String {
    let mut text = format!("{}: {}", entry.kind().name(), entry.name);
    if !entry.detail.is_empty() {
        text.push('\n');
        text.push_str(&entry.detail);
    }
    if !entry.tags.is_empty() {
        text.push_str("\nTags: ");
        text.push_str(&entry.tags.join(", "));
    }
    text.push_str("\nDouble-click: add. Drag: drop on a track, a chain, a slot or a pad.");
    text
}

/// The title of a user folder: its name.
pub(super) fn folder_title(folder: &std::path::Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}
