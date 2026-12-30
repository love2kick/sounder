//! The rows of the browser: the sections and the items.

use std::path::Path;

use eframe::egui::{
    self, Align, Button, CollapsingHeader, Color32, Rect, Response, RichText, ScrollArea, Sense,
    Ui, vec2,
};
use sounder_engine::ChannelTarget;

use super::drops::BrowserDrag;
use super::keys::PresetTarget;
use super::lists::Section;
use super::preview::{hear, preset_card, sample_facts};
use super::{BrowserUi, Shown, candidates, reveal_section};
use crate::browser::sort::Group;
use crate::browser::{BrowserItem, Entry, Kind};
use crate::candidates::MAX_CANDIDATES;
use crate::controller::Place;
use crate::gui::actions::{Action, BrowserAction, ShowAction, SoundAction, WindowAction};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};

/// The width of the cell of one mark at the right end of a row in points.
const MARK_WIDTH: f32 = 16.0;

/// The mark cells of a row, from the right: "✓" and "◆".
const MARK_CELLS: usize = 2;

/// The cell of the mark "✓", counted from the right end of the row.
const HEARD_CELL: usize = 0;

/// The cell of the mark "◆", counted from the right end of the row.
const CANDIDATE_CELL: usize = 1;

/// The list of the browser in one frame.
pub(super) struct List<'a> {
    pub(super) shown: &'a Shown<'a>,
    pub(super) target: &'a PresetTarget<'a>,
    pub(super) sections: &'a [Section],
    /// Tells if a search runs.
    pub(super) searching: bool,
    /// The rows of the section "Candidates" that a compare shows, or `None`.
    pub(super) compared: Option<Vec<usize>>,
}

impl List<'_> {
    /// Show the sections, or only the rows of a compare. Give the scroll place.
    pub(super) fn show(
        &self,
        ui: &mut Ui,
        state: &mut BrowserUi,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let compares = self.compared.is_some();
        let reveal = (state.reveal && !compares).then(|| reveal_section(self.sections, state));
        state.section = (0, 0.0);
        let mut area = ScrollArea::vertical();
        if let Some(offset) = state.scroll_offset.take().filter(|_| !compares) {
            area = area.vertical_scroll_offset(offset);
        }
        let area = area
            .id_salt(if compares {
                // An own scroll place: the full list comes back as it was.
                "browser compare"
            } else if self.searching {
                "browser results"
            } else {
                "browser tree"
            })
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut rows = Rows {
                    state,
                    shown: self.shown,
                    actions,
                    target: self.target,
                };
                if let Some(compared) = &self.compared {
                    let section = &self.sections[0];
                    for &index in compared {
                        rows.row(ui, &section.entries[index], &section.keys[index], false);
                    }
                    return;
                }
                for (index, section) in self.sections.iter().enumerate() {
                    rows.section(ui, section, self.searching, reveal == Some(Some(index)));
                }
                if self.shown.settings.user_folders.is_empty() {
                    folder_line(ui, rows.actions);
                }
            });
        area.state.clamped_offset().y
    }
}

/// Show the button that adds the first folder with samples.
fn folder_line(ui: &mut Ui, actions: &mut Vec<Action>) {
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.weak("Your own samples:");
        if ui
            .button("Add a folder…")
            .hint("Choose a folder with samples. Settings (Ctrl+,) lists the folders.")
            .clicked()
        {
            actions.push(ShowAction::ChooseSampleFolder.into());
        }
    });
}

/// The rows of the list and what they need.
struct Rows<'a> {
    state: &'a mut BrowserUi,
    shown: &'a Shown<'a>,
    actions: &'a mut Vec<Action>,
    target: &'a PresetTarget<'a>,
}

impl Rows<'_> {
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
    fn section(&mut self, ui: &mut Ui, section: &Section, searching: bool, reveal: bool) {
        let entries = &section.entries;
        let candidates = self.shown.controller.candidates().keys().len();
        let full = section.candidates && candidates == MAX_CANDIDATES;
        if entries.is_empty() && !full {
            return;
        }
        let (top, before) = (ui.cursor().top(), self.state.next_visible.len());
        let selected = reveal.then(|| self.state.selected.clone()).flatten();
        // The headers open with an animation: the row has its place at the end of it.
        let mut opened = true;
        let (title, cut) = header_title(ui, &section.title, entries.len());
        let shown = CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("browser section", &section.salt, searching))
            .default_open(section.open || searching)
            .open(reveal.then_some(true))
            .show(ui, |ui| {
                for group in &section.groups {
                    if group.title.is_empty() {
                        self.group_rows(ui, section, group, selected.as_ref());
                    } else {
                        opened &= self.group(ui, section, group, searching, selected.as_ref());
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

    /// Show the rows of a group. The list scrolls to the row with the key `reveal`.
    fn group_rows(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        group: &Group,
        reveal: Option<&String>,
    ) {
        for index in group.rows.clone() {
            let key = &section.keys[index];
            self.row(ui, &section.entries[index], key, reveal == Some(key));
        }
    }

    /// Show a group with its header. The header opens if the group has the row with the key
    /// `reveal`: `false` until it is open.
    fn group(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        group: &Group,
        searching: bool,
        reveal: Option<&String>,
    ) -> bool {
        let holds = reveal.is_some_and(|key| section.keys[group.rows.clone()].contains(key));
        let count = group.rows.len();
        let (title, cut) = header_title(ui, &group.title, count);
        let shown = CollapsingHeader::new(title)
            .id_salt(("browser group", &section.salt, &group.title, searching))
            .default_open(searching)
            .open(holds.then_some(true))
            .show(ui, |ui| self.group_rows(ui, section, group, reveal));
        let open = !holds || shown.fully_open();
        if cut {
            let full = format!("{} ({count})", group.title);
            shown.header_response.hint(full);
        }
        open
    }

    /// Show one item: click, double-click, drag, its marks and its menu. With `reveal`,
    /// the list scrolls to the row.
    fn row(&mut self, ui: &mut Ui, entry: &Entry, key: &str, reveal: bool) {
        let selected = self.state.selected.as_deref() == Some(key);
        let at = self.state.next_visible.len();
        if reveal {
            self.state.selected_at = at;
        }
        let scrolls = selected && self.state.scroll_to_selected && self.state.selected_at == at;
        if let Some(height) = self.state.row_height
            && !(scrolls || reveal)
            && let size = vec2(ui.available_width(), height)
            && !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size))
        {
            ui.allocate_exact_size(size, Sense::hover());
            self.state.next_visible.push(key.to_owned());
            return;
        }
        let response = self.paint(ui, entry, key, selected);
        start_drag(ui, entry, &response);
        self.state.next_visible.push(key.to_owned());
        if scrolls || reveal {
            // Without an animation: a held key must not run out of the view.
            let align = reveal.then_some(Align::Center);
            response.scroll_to_me_animation(align, egui::style::ScrollAnimation::none());
        }
        let response = self.hover(entry, response);
        set_bounds(ui, &response);
        if response.clicked() {
            self.state.selected = Some(key.to_owned());
            self.state.selected_at = at;
            self.state.keys = true;
            self.state.rest.cancel();
            self.state.note = None;
            if self.state.plays() {
                hear(self.target, entry, self.actions);
            }
        }
        if response.double_clicked() {
            self.use_entry(entry);
        }
        response.context_menu(|ui| self.menu(ui, entry, key));
    }

    /// Give the place where a double-click puts an item.
    fn place(&self, entry: &Entry) -> Place {
        let hot_swap = self.state.hot_swap.as_ref();
        self.shown.place(&entry.item, hot_swap)
    }

    /// Put an item at its place.
    fn use_entry(&mut self, entry: &Entry) {
        let place = self.place(entry);
        self.state
            .use_entry(self.target, entry, place, self.actions);
    }

    /// Tell if an item is a favorite.
    fn is_favorite(&self, key: &str) -> bool {
        self.shown.settings.favorites.iter().any(|f| f == key)
    }

    /// Tell if an item is a candidate.
    fn is_candidate(&self, key: &str) -> bool {
        self.shown.controller.candidates().has(key)
    }

    /// Show the badge, the name and the marks of a row. Give the response of the name.
    fn paint(&mut self, ui: &mut Ui, entry: &Entry, key: &str, selected: bool) -> Response {
        let mut text = if self.is_favorite(key) {
            format!("★ {}", entry.name)
        } else {
            entry.name.clone()
        };
        if !entry.badge.is_empty() {
            text = format!("{text}  [{}]", entry.badge);
        }
        let kind = entry.kind();
        let heard = self.shown.settings.heard_marks && self.state.heard.has(key);
        let candidate = self.is_candidate(key);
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
        row.inner.inner
    }

    /// Show the menu of a row.
    fn menu(&mut self, ui: &mut Ui, entry: &Entry, key: &str) {
        if ui
            .add(menu_button(
                add_text(self.place(entry)),
                KeyCommand::UseItem,
            ))
            .clicked()
        {
            self.use_entry(entry);
            ui.close();
        }
        if ui.button("Add to a new track").clicked() {
            self.push(SoundAction::Use(entry.item.clone(), Place::NewTrack));
            ui.close();
        }
        if let BrowserItem::Track(path) = &entry.item {
            self.track_item(ui, path);
        }
        if entry.item.can_preview()
            && ui
                .add(menu_button("Preview", KeyCommand::PreviewItem))
                .clicked()
        {
            self.push(SoundAction::Preview(entry.item.clone()));
            ui.close();
        }
        let favorite_text = if self.is_favorite(key) {
            "Remove from favorites"
        } else {
            "Add to favorites"
        };
        if ui.button(favorite_text).clicked() {
            self.push(BrowserAction::Favorite(key.to_owned()));
            ui.close();
        }
        self.mark_items(ui, key);
    }

    /// Show the menu item that makes a saved track the default of new MIDI tracks, or takes it back.
    fn track_item(&mut self, ui: &mut Ui, path: &Path) {
        if self.shown.settings.default_midi_track.as_deref() == Some(path) {
            crate::gui::menus::factory_midi_track_item(ui, self.actions);
        } else if ui
            .button("Use as default MIDI track")
            .hint("Each new MIDI track (Ctrl+Shift+T) is a copy of this track")
            .clicked()
        {
            self.push(WindowAction::DefaultMidiTrack(Some(path.to_owned())));
            ui.close();
        }
    }

    /// Show the menu items for the marks "◆" and "✓".
    fn mark_items(&mut self, ui: &mut Ui, key: &str) {
        if self.is_candidate(key) {
            if ui
                .add(menu_button(
                    "Remove from candidates",
                    KeyCommand::RemoveCandidate,
                ))
                .clicked()
            {
                self.push(BrowserAction::RemoveCandidate(key.to_owned()));
                ui.close();
            }
        } else if ui
            .add(menu_button("Add to candidates", KeyCommand::AddCandidate))
            .hint("Put it aside to compare it later")
            .clicked()
        {
            self.push(BrowserAction::AddCandidate(key.to_owned()));
            ui.close();
        }
        let marks = self.state.heard.len();
        if self.shown.settings.heard_marks
            && marks > 0
            && ui
                .button(format!("Clear the heard marks ({marks})"))
                .hint("Remove the ✓ of all rows")
                .clicked()
        {
            self.push(BrowserAction::ClearHeardMarks);
            ui.close();
        }
    }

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

/// Give the item of a row to a drag of its name.
fn start_drag(ui: &Ui, entry: &Entry, response: &Response) {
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
}

/// Give the window tools the part of a row that the list shows.
fn set_bounds(ui: &Ui, response: &Response) {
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
