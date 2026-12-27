//! "Add automation": a small window that finds the parameter for a new
//! automation lane in the Arrangement.
//!
//! The search field has the keyboard. At the left are the parts of the channel:
//! "Usual" (the parameters that people automate most), the mixer, the
//! instrument and each device. At the right are the parameters with their
//! values. The search finds parts, sections, names and the plain words of the
//! usual parameters. Up and Down select, Enter adds, Tab goes to the next
//! part, Esc or a click outside closes the window.
//!
//! The window takes all keys and clicks while it is open, so a letter plays no
//! note and Space does not start the song. It reads the parameters only after a
//! change of the project and draws only the visible rows: a plugin can have
//! hundreds of parameters.
//!
//! The clip envelope editor uses the same window for its parameter: there a
//! "●" marks a parameter with points in the clip, and "Usual" starts with these.
//!
//! [`menu_item`] is the item "Add automation" of the knob menus.

use eframe::egui::{
    self, Align2, Color32, Context, Id, Rect, RichText, ScrollArea, Ui, UiBuilder, pos2,
};
use sounder_engine::{ChannelTarget, model_params};
use sounder_model::automation::lane;
use sounder_model::{AutomationOwner, AutomationTarget, LearnTarget};

use super::actions::{Action, ShowAction, WindowAction};
use super::chooser::{self, Keys};
use super::info::Hint;
use super::mixer::cut_text;
use super::theme::Palette;
use super::{label_font, params, small_mono};
use crate::controller::{AutomationGroup, AutomationParam, ChannelPart, Controller};

/// The width of the value cell of a parameter in points.
const VALUE: f32 = 78.0;

/// The width of the cell with "Show" or "Add" in points.
const STATE: f32 = 36.0;

/// The part "Usual" or a part of the channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Usual,
    Part(ChannelPart),
}

/// One row of the parameter list.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    /// The name of a part or of a section.
    Heading(String),
    /// The parameter `param` of the group `group`. With `path`, the row shows
    /// the name of the group too.
    Param {
        group: usize,
        param: usize,
        path: bool,
    },
}

/// What a choice does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    /// Add or show the lane of the channel in the Arrangement.
    Lane,
    /// Show the envelope of the clip in the clip editor.
    Envelope(AutomationOwner),
}

/// The open window.
#[derive(Debug)]
struct Open {
    goal: Goal,
    channel: ChannelTarget,
    /// The track header or the button that the window stands beside.
    anchor: Option<Rect>,
    /// The parameters of the channel, and the project revision that they are from.
    /// For a clip, `has_lane` tells if the clip has points for the parameter.
    groups: Vec<AutomationGroup>,
    revision: Option<u64>,
    /// The parameter that the user moved last before the window opened.
    moved: Option<AutomationTarget>,
    page: Page,
    query: String,
    rows: Vec<Row>,
    /// The index of the selected row in `rows`.
    selected: usize,
    /// Tells if the list scrolls to the selected row in this frame.
    follow: bool,
    keys: Keys,
}

/// The state of the window "Add automation".
#[derive(Debug, Default)]
pub struct AutomationChooser {
    open: Option<Open>,
}

/// Give the ID of the search field.
fn search_id() -> Id {
    Id::unique("automation search")
}

impl AutomationChooser {
    /// Open the window for `channel` beside `anchor` (its track header), or at
    /// the top of the program window.
    pub fn open(&mut self, controller: &Controller, channel: ChannelTarget, anchor: Option<Rect>) {
        self.open_for(controller, Goal::Lane, channel, anchor);
    }

    /// Open the window for the clip envelopes of `owner` beside the button `anchor`.
    pub fn open_envelope(&mut self, controller: &Controller, owner: AutomationOwner, anchor: Rect) {
        let goal = Goal::Envelope(owner);
        self.open_for(controller, goal, owner.channel(), Some(anchor));
    }

    fn open_for(
        &mut self,
        controller: &Controller,
        goal: Goal,
        channel: ChannelTarget,
        anchor: Option<Rect>,
    ) {
        self.open = Some(Open {
            goal,
            channel,
            anchor,
            groups: Vec::new(),
            revision: None,
            moved: controller.last_moved(channel),
            page: Page::Usual,
            query: String::new(),
            rows: Vec::new(),
            selected: 0,
            follow: true,
            keys: Keys::default(),
        });
    }

    /// Put `text` into the search of the open window.
    pub fn search_for(&mut self, controller: &Controller, text: &str) {
        if let Some(open) = &mut self.open {
            open.update(controller);
            open.type_text(text);
        }
    }

    /// Close the window and give the action of its selected parameter.
    pub fn take_selected(&mut self) -> Option<Action> {
        let open = self.open.take()?;
        let target = open.selected_target()?;
        Some(open.action(target))
    }

    /// Tell if the window is open.
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Give the number of rows in the parameter list, for the window tests.
    #[cfg(test)]
    pub fn row_count(&self) -> usize {
        self.open.as_ref().map_or(0, |open| open.rows.len())
    }

    /// Take the keys of the open window before the views read them. Call this
    /// at the start of each frame.
    pub fn take_keys(&mut self, ctx: &Context) {
        let Some(open) = &mut self.open else {
            return;
        };
        let (keys, typed) = Keys::take(ctx, search_id());
        open.keys = keys;
        if !typed.is_empty() {
            open.type_text(&typed);
        }
    }

    /// Show the window if it is open. A choice gives an action and closes it.
    pub fn show(&mut self, ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let gone = match open.goal {
            Goal::Lane => !controller.project().has_channel(open.channel),
            Goal::Envelope(owner) => controller.project().lanes(owner).is_none(),
        };
        if open.keys.escape || gone {
            self.open = None;
            return;
        }
        open.update(controller);
        let id = Id::unique("add automation");
        let (chosen, closes) =
            chooser::window(ctx, id, open.anchor, |ui| open.contents(ui, controller));
        if let Some(target) = chosen {
            actions.push(open.action(target));
        }
        if chosen.is_some() || closes {
            self.open = None;
        }
    }
}

/// Give the rank of `param` of the part `part` for the search `words` (see
/// [`chooser::rank`]). The section and the plain word count like the part.
fn rank(words: &[String], part: &str, param: &AutomationParam) -> Option<u8> {
    let plain = param.usual.map_or("", |usual| usual.word);
    chooser::rank(words, &param.name, part, &[param.section, plain])
}

impl Open {
    /// Give the action of the choice `target`.
    fn action(&self, target: AutomationTarget) -> Action {
        match self.goal {
            Goal::Lane => Action::Window(WindowAction::Show(ShowAction::Automation(
                self.channel,
                target,
            ))),
            Goal::Envelope(owner) => {
                Action::Window(WindowAction::Show(ShowAction::ClipEnvelope(owner, target)))
            }
        }
    }

    /// Add typed text to the search.
    fn type_text(&mut self, text: &str) {
        self.query.push_str(text);
        self.search_changed();
    }

    /// Read the rows again after a change of the search: the first one is selected.
    fn search_changed(&mut self) {
        self.selected = 0;
        self.make_rows();
        self.follow = true;
    }

    /// Read the parameters after a change of the project, and use the keys.
    fn update(&mut self, controller: &Controller) {
        let revision = controller.project().revision();
        if self.revision != Some(revision) {
            self.groups = controller.automation_groups(self.channel);
            hide_inactive(controller, self.channel, &mut self.groups);
            if let Goal::Envelope(owner) = self.goal {
                let lanes = controller.project().lanes(owner).unwrap_or_default();
                for param in self.groups.iter_mut().flat_map(|group| &mut group.params) {
                    let lane = lane(lanes, param.target);
                    param.has_lane = lane.is_some_and(|lane| !lane.envelope.is_empty());
                }
            }
            self.revision = Some(revision);
            let gone = |part| self.groups.iter().all(|group| group.part != part);
            if matches!(self.page, Page::Part(part) if gone(part)) {
                self.page = Page::Usual;
            }
            self.make_rows();
        }
        if self.keys.page != 0 {
            let pages = self.pages();
            let now = pages.iter().position(|page| *page == self.page);
            let now = now.unwrap_or(0) as isize;
            self.go_to(pages[(now + self.keys.page).rem_euclid(pages.len() as isize) as usize]);
        }
        for _ in 0..self.keys.step.unsigned_abs() {
            let down = self.keys.step > 0;
            self.selected = self.next_param(down).unwrap_or(self.selected);
            self.follow = true;
        }
    }

    /// Give the pages in their order: "Usual", then the parts.
    fn pages(&self) -> Vec<Page> {
        let parts = self.groups.iter().map(|group| Page::Part(group.part));
        std::iter::once(Page::Usual).chain(parts).collect()
    }

    /// Show the parameters of `page` and clear the search.
    fn go_to(&mut self, page: Page) {
        self.page = page;
        self.query.clear();
        self.search_changed();
    }

    /// Give the next row with a parameter below or above the selected row.
    fn next_param(&self, down: bool) -> Option<usize> {
        let is_param = |index: &usize| matches!(self.rows[*index], Row::Param { .. });
        if down {
            (self.selected + 1..self.rows.len()).find(is_param)
        } else {
            (0..self.selected.min(self.rows.len())).rev().find(is_param)
        }
    }

    /// Give the parameter of the selected row.
    fn selected_target(&self) -> Option<AutomationTarget> {
        match self.rows.get(self.selected)? {
            Row::Param { group, param, .. } => Some(self.groups[*group].params[*param].target),
            Row::Heading(_) => None,
        }
    }

    /// Make the rows of the search or of the page. The selection stays on a parameter.
    fn make_rows(&mut self) {
        let words = chooser::words(&self.query);
        self.rows = if words.is_empty() {
            match self.page {
                Page::Usual => self.usual_rows(),
                Page::Part(part) => self.part_rows(part),
            }
        } else {
            self.found_rows(&words)
        };
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        if matches!(self.rows.get(self.selected), Some(Row::Heading(_))) {
            let next = self.next_param(true).or_else(|| self.next_param(false));
            self.selected = next.unwrap_or(0);
        }
    }

    /// Give the rows of "Usual": for a clip, the parameters with points in it. Then
    /// the parameter that the user moved last and the usual parameters of each part.
    fn usual_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if matches!(self.goal, Goal::Envelope(_)) {
            for (group, g) in self.groups.iter().enumerate() {
                let params = g.params.iter().enumerate();
                let with_points = params.filter(|(_, p)| p.has_lane);
                rows.extend(with_points.map(|(param, _)| Row::Param {
                    group,
                    param,
                    path: true,
                }));
            }
            if !rows.is_empty() {
                rows.insert(0, Row::Heading("In this clip".to_owned()));
            }
        }
        let moved = self.moved.and_then(|target| {
            let mut groups = self.groups.iter().enumerate();
            groups.find_map(|(group, g)| {
                let param = g.params.iter().position(|p| p.target == target)?;
                Some(Row::Param {
                    group,
                    param,
                    path: true,
                })
            })
        });
        if let Some(row) = moved {
            rows.extend([Row::Heading("Last moved".to_owned()), row]);
        }
        for (group, g) in self.groups.iter().enumerate() {
            let params = g.params.iter().enumerate();
            let mut usual: Vec<(usize, usize)> = params
                .filter_map(|(param, p)| Some((p.usual?.rank, param)))
                .collect();
            usual.sort_unstable();
            if !usual.is_empty() {
                rows.push(Row::Heading(heading(g)));
            }
            rows.extend(usual.into_iter().map(|(_, param)| Row::Param {
                group,
                param,
                path: false,
            }));
        }
        rows
    }

    /// Give the rows of one part with a heading for each section.
    fn part_rows(&self, part: ChannelPart) -> Vec<Row> {
        let mut rows = Vec::new();
        let Some(group) = self.groups.iter().position(|g| g.part == part) else {
            return rows;
        };
        let g = &self.groups[group];
        let mut section = None;
        for (param, p) in g.params.iter().enumerate() {
            if section != Some(p.section) {
                if !p.section.is_empty() {
                    rows.push(Row::Heading(p.section.to_owned()));
                } else if rows.is_empty() {
                    rows.push(Row::Heading(heading(g)));
                }
                section = Some(p.section);
            }
            rows.push(Row::Param {
                group,
                param,
                path: false,
            });
        }
        rows
    }

    /// Give the parameters of all parts that have all `words`, the best first.
    /// Usual parameters come before the others of the same rank.
    fn found_rows(&self, words: &[String]) -> Vec<Row> {
        let mut found: Vec<(u8, bool, usize, usize)> = Vec::new();
        for (group, g) in self.groups.iter().enumerate() {
            for (param, p) in g.params.iter().enumerate() {
                if let Some(rank) = rank(words, &g.name, p) {
                    found.push((rank, p.usual.is_none(), group, param));
                }
            }
        }
        found.sort_unstable();
        let rows = found.into_iter();
        rows.map(|(_, _, group, param)| Row::Param {
            group,
            param,
            path: true,
        })
        .collect()
    }

    /// Show the contents in the size of `ui`. Give the parameter that the user chose.
    fn contents(&mut self, ui: &mut Ui, controller: &Controller) -> Option<AutomationTarget> {
        let warning = Palette::of_ui(ui).warning;
        let (title, enter) = match self.goal {
            Goal::Lane => ("Add automation", "add"),
            Goal::Envelope(_) => ("Clip envelope", "show"),
        };
        let title = format!("{title} · {}", channel_name(controller, self.channel));
        let notes = notes(controller, self.goal, self.channel);
        let notes: Vec<(&str, Color32)> = notes.into_iter().map(|note| (note, warning)).collect();
        let keys = format!("Up, Down: select · Enter: {enter} · Tab: next part · Esc: close");
        let places = chooser::frame(ui, &title, &notes, &keys);
        let hint = "Search, for example \"cutoff\" or \"reverb mix\"";
        if chooser::search(ui, places.search, search_id(), &mut self.query, hint) {
            self.search_changed();
        }
        self.parts(ui, places.parts);
        self.params(ui, controller, places.list)
    }

    /// Show the list of the parts in `rect`.
    fn parts(&mut self, ui: &mut Ui, rect: Rect) {
        let mut chosen = None;
        let searches = !self.query.trim().is_empty();
        let body = UiBuilder::new().id_salt("automation parts").max_rect(rect);
        ui.scope_builder(body, |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for page in self.pages() {
                        let group = match page {
                            Page::Usual => None,
                            Page::Part(part) => self.groups.iter().find(|g| g.part == part),
                        };
                        let name = group.map_or("Usual", |g| g.name.as_str());
                        let place = group.and_then(|g| g.place.as_deref());
                        let selected = !searches && page == self.page;
                        // A device in a rack chain stands under its rack.
                        let indent = if place.is_some() { 12.0 } else { 4.0 };
                        let response = chooser::part_row(ui, name, selected, indent);
                        let hint = match (group, place) {
                            (None, _) => "The parameters that people automate most".to_owned(),
                            (_, Some(place)) => format!("{name} in {place}"),
                            _ => format!("All parameters of {name}"),
                        };
                        if response.hint(hint).clicked() {
                            chosen = Some(page);
                        }
                    }
                });
        });
        if let Some(page) = chosen {
            self.go_to(page);
        }
    }

    /// Show the parameter list in `rect`. Give the parameter that the user chose.
    fn params(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        rect: Rect,
    ) -> Option<AutomationTarget> {
        let follow = std::mem::take(&mut self.follow);
        let mut chosen = None;
        if self.rows.is_empty() {
            let text = RichText::new("No parameter has these words.").font(label_font(ui.style()));
            ui.put(
                rect.with_max_y(rect.top() + chooser::ROW),
                egui::Label::new(text),
            );
        }
        // With the heading above the first parameter of a part.
        let above = self.selected.checked_sub(1);
        let above = above.filter(|i| matches!(self.rows.get(*i), Some(Row::Heading(_))));
        let follow = follow.then(|| (above.unwrap_or(self.selected), self.selected));
        chooser::list(
            ui,
            rect,
            "automation list",
            self.rows.len(),
            follow,
            |ui, index| {
                if let Some(target) = self.row(ui, controller, index) {
                    chosen = Some(target);
                }
            },
        );
        if self.keys.enter {
            chosen = self.selected_target();
        }
        chosen
    }

    /// Show row `index`. Give its parameter on a click.
    fn row(&self, ui: &mut Ui, controller: &Controller, index: usize) -> Option<AutomationTarget> {
        let (group, param, path) = match &self.rows[index] {
            Row::Heading(text) => {
                chooser::heading_row(ui, text);
                return None;
            }
            Row::Param { group, param, path } => (&self.groups[*group], *param, *path),
        };
        let param = &group.params[param];
        let name = if path {
            format!("{} › {}", group.name, param.name)
        } else {
            param.name.to_string()
        };
        let selected = index == self.selected;
        let (rect, response) = chooser::row_base(ui, &name, selected);
        let (body, strong) = (
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().strong_text_color(),
        );
        let state = rect.with_min_x(rect.right() - STATE);
        let value =
            Rect::from_x_y_ranges(state.left() - VALUE..=state.left() - 6.0, rect.y_range());
        let text = Rect::from_x_y_ranges(rect.left() + 8.0..=value.left() - 4.0, rect.y_range());
        let name = cut_text(ui, text, &name, (body, strong), Align2::LEFT_CENTER);
        let word = param.usual.map_or("", |usual| usual.word);
        let color = ui.visuals().text_color();
        let small = label_font(ui.style());
        // The plain word shows only with room for all of it.
        let plain = ui
            .painter()
            .layout_no_wrap(word.to_owned(), small.clone(), color);
        if name.right() + 8.0 + plain.size().x <= text.right() {
            let at = pos2(name.right() + 8.0, rect.center().y - plain.size().y / 2.0);
            ui.painter().galley(at, plain, color);
        }
        if let Some(now) = value_text(controller, self.goal, self.channel, param) {
            let look = (small_mono(ui.style()), color);
            cut_text(ui, value, &now, look, Align2::RIGHT_CENTER);
        }
        let lane = self.goal == Goal::Lane;
        let (tag, color) = match (param.has_lane, selected || response.hovered()) {
            (true, _) => (if lane { "Show" } else { "●" }, Palette::of_ui(ui).ok),
            (false, true) if lane => ("Add", strong),
            _ => ("", strong),
        };
        cut_text(ui, state, tag, (small, color), Align2::LEFT_CENTER);
        let place = group.place.as_deref().map(|place| format!(" in {place}"));
        let place = place.unwrap_or_default();
        let response = response.hint_with(|| {
            let word = if word.is_empty() {
                String::new()
            } else {
                format!(" ({word})")
            };
            let what = match (lane, param.has_lane) {
                (true, true) => "The lane exists already: click to go to it",
                (true, false) => "Click to add a lane under the track",
                (false, true) => "The clip has points for it: click to show its envelope",
                (false, false) => "Click to show its envelope in the clip",
            };
            format!("{}{place}: {}{word}. {what}", group.name, param.name)
        });
        response.clicked().then_some(param.target)
    }
}

/// Give the heading of a group: its name, and its rack chains.
fn heading(group: &AutomationGroup) -> String {
    match &group.place {
        Some(place) => format!("{} · {place}", group.name),
        None => group.name.clone(),
    }
}

/// Take the usual mark from the parameters that have no effect now, for example
/// the time of a delay that follows the tempo.
fn hide_inactive(controller: &Controller, channel: ChannelTarget, groups: &mut [AutomationGroup]) {
    let project = controller.project();
    for group in groups {
        let (infos, values) = match (group.part, channel) {
            (ChannelPart::Device(id), _) => match project.device(id) {
                Some(device) => (model_params(device), &device.params),
                None => continue,
            },
            (ChannelPart::Instrument, ChannelTarget::Track(track)) => {
                match project.track(track).and_then(|t| t.instrument.as_ref()) {
                    Some(instrument) => (
                        sounder_engine::instrument_model_params(instrument),
                        &instrument.params,
                    ),
                    None => continue,
                }
            }
            _ => continue,
        };
        for param in group.params.iter_mut().filter(|p| p.usual.is_some()) {
            if let AutomationTarget::Device(_, index) | AutomationTarget::Instrument(index) =
                param.target
                && params::inactive(infos, values, index)
            {
                param.usual = None;
            }
        }
    }
}

/// Give the value of a parameter now as text: the value of the knob or the
/// fader. For a lane, the value of the lane while it plays.
fn value_text(
    controller: &Controller,
    goal: Goal,
    channel: ChannelTarget,
    param: &AutomationParam,
) -> Option<String> {
    let owner = AutomationOwner::of_channel(channel);
    let played = (goal == Goal::Lane)
        .then(|| controller.automated_value(owner, param.target))
        .flatten();
    let value = played.or_else(|| controller.value_on(channel, param.target, param.scale))?;
    Some(param.scale.format(value))
}

/// Give the name of a channel for the title.
fn channel_name(controller: &Controller, channel: ChannelTarget) -> String {
    let project = controller.project();
    match channel {
        ChannelTarget::Track(id) => {
            let track = project.track(id);
            track.map_or_else(|| id.to_string(), |t| format!("{id} {}", t.name))
        }
        ChannelTarget::Return(id) => {
            let ret = project.return_track(id);
            ret.map_or_else(|| id.to_string(), |r| format!("{} (return)", r.name))
        }
        ChannelTarget::Master => "Master".to_owned(),
    }
}

/// Give the notes for a channel: why a part is missing, and why a lane does not play.
fn notes(controller: &Controller, goal: Goal, channel: ChannelTarget) -> Vec<&'static str> {
    let mut notes = Vec::new();
    if let ChannelTarget::Track(id) = channel {
        let track = controller.project().track(id);
        let instrument = track.and_then(|t| t.instrument.as_ref());
        if controller.is_frozen(id) {
            notes.push(
                "The track is frozen: only the mixer has automation. \"Back to MIDI\" in the \
                 track menu gives the instrument and its effects back.",
            );
        }
        if instrument.is_some_and(|i| i.pad_chains.iter().any(|chain| !chain.is_empty())) {
            notes.push("The effects in the chains of the drum pads have no automation.");
        }
    }
    if goal == Goal::Lane && controller.is_grid_playing() {
        notes.push(
            "The Session plays now: lanes play only in the song. \"Back to the Arrangement\" \
             (Ctrl+B) starts them.",
        );
    }
    notes
}

/// Show the item "Add automation" or "Show automation" for the control with the
/// MIDI learn target `control`. The item goes to the lane in the Arrangement.
///
/// `None` is a knob of an instrument in a rack chain. A knob that cannot have a
/// lane gives the reason. A control that is not a parameter shows no item.
pub fn menu_item(
    ui: &mut Ui,
    controller: &Controller,
    control: Option<LearnTarget>,
    actions: &mut Vec<Action>,
) {
    let place = match control {
        Some(control) => match controller.automation_place(control) {
            Some(place) => place,
            None => return,
        },
        None => Err(
            "The instruments in the chains of a rack have no automation. Map the knob to a \
             macro of the rack, then automate the macro.",
        ),
    };
    match place {
        Ok((channel, target)) => {
            let (text, hint) = if controller.has_automation_lane(channel, target) {
                (
                    "Show automation",
                    "Go to the lane of this parameter in the Arrangement",
                )
            } else {
                (
                    "Add automation",
                    "Add a lane for this parameter in the Arrangement: the parameter then \
                     changes along the song",
                )
            };
            if ui.button(text).hint(hint).clicked() {
                actions.push(ShowAction::Automation(channel, target).into());
                ui.close();
            }
        }
        Err(reason) => {
            ui.add_enabled(false, egui::Button::new("Add automation"))
                .why(reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AU-2: the full name first, then a start of a word, then the part, then the rest.
    #[test]
    fn the_search_prefers_the_start_of_a_word_of_the_name() {
        let param = |name: &'static str, section, word| AutomationParam {
            target: AutomationTarget::Volume,
            name: name.into(),
            section,
            usual: (!str::is_empty(word)).then_some(crate::controller::Usual { rank: 0, word }),
            scale: crate::controller::ValueScale::Gain,
            has_lane: false,
        };
        let score = |query: &str, part: &str, param: &AutomationParam| {
            let words: Vec<String> = query.split(' ').map(str::to_owned).collect();
            rank(&words, part, param)
        };
        let cutoff = param("Filter 1 cutoff", "Filter 1", "brightness");
        assert_eq!(score("mix", "Reverb", &param("Mix", "", "amount")), Some(0));
        assert_eq!(score("cut", "Synth", &cutoff), Some(1));
        assert_eq!(score("bright", "Synth", &cutoff), Some(2));
        assert_eq!(score("syn cut", "Synth", &cutoff), Some(2));
        assert_eq!(score("toff", "Synth", &cutoff), Some(3));
        assert_eq!(score("cut reverb", "Synth", &cutoff), None);
        assert_eq!(score("mix", "Mixer", &param("Volume", "", "")), Some(2));
        assert_eq!(
            score("reverb mix", "Reverb", &param("Mix", "", "")),
            Some(1)
        );
    }
}
