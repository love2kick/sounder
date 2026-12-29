//! The panel of the synth MDRC with live pictures of the sound (phase 245).
//!
//! The page "Sound" ([`sound`]) has all parts of the chip side by side: the three oscillators with
//! their waves and envelopes, the filter, the output and the notes. The page "Tables" ([`tables`])
//! is the editor of the frame tables. The large window ([`super::synth_window`]) has both, one over
//! the other. The controls have four sizes ([`room`]). The live data come from the newest chip that
//! sounds ([`sounder_mdrc::LiveSound`]). Without a sound the pictures show the calculated waves, dim.

use eframe::egui::{
    self, Align, Align2, Button, Id, Layout, Popup, Rect, Response, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo, vec2,
};
use sounder_mdrc::{LiveSound, Version, index};
use sounder_ui::knob::KnobStyle;
use sounder_ui::widgets::dim_color;

use self::room::{Room, set_small};
use super::actions::{Action, InstrumentAction};
use super::info::Hint;
use super::params::Knobs;
use super::synth_layouts::MdrcPage;
use super::synth_view::SynthView;
use super::text::small_font;
use crate::controller::LearnTarget;

mod filter;
mod oscillator;
mod room;
mod scope;
mod sound;
mod tables;

/// The space between two controls or two blocks in points.
const GAP: f32 = 4.0;

/// The width of the source rail at the left of a page in points.
const RAIL: f32 = 100.0;

/// The space between the frame of a block and its controls in points.
const MARGIN: f32 = 3.0;

/// The highest list of a menu in points.
const MENU_HEIGHT: f32 = 320.0;

/// The panel in one frame.
pub struct MdrcPanel<'a, 'k, L, A> {
    synth: SynthView<'a>,
    knobs: Knobs<'k, L, A>,
    /// The sound of the newest chip, while the engine runs.
    live: Option<LiveSound>,
    room: Room,
    /// The size of the small texts outside the panel: the knobs scale it on their own.
    small: f32,
    /// Tells if the panel is in the large window: it has its own IDs.
    is_large: bool,
}

/// Give the smallest size of the content of the large window in points.
pub fn least_window() -> Vec2 {
    room::least_window()
}

impl<'a, 'k, L, A> MdrcPanel<'a, 'k, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    fn new(
        ui: &Ui,
        synth: SynthView<'a>,
        knobs: &Knobs<'k, L, A>,
        (room, is_large): (Room, bool),
    ) -> Self {
        let live = synth.controller.live_sound(synth.track);
        let live = live.filter(LiveSound::is_sounding);
        if live.is_some() {
            // Also the end of a note after its key.
            ui.ctx().request_repaint_after(scope::FRAME);
        }
        Self {
            synth,
            knobs: knobs.styled(KnobStyle::Slim, room.step.knobs),
            live,
            room,
            small: small_font(ui.style()).size,
            is_large,
        }
    }

    /// Show `page` of the panel of the MDRC `synth` in the device panel or in its tab.
    pub fn show(
        ui: &mut Ui,
        synth: SynthView<'a>,
        knobs: &Knobs<'k, L, A>,
        page: MdrcPage,
        actions: &mut Vec<Action>,
    ) {
        let clip = ui.clip_rect();
        let height = clip.bottom() - ui.cursor().top() - 2.0 * MARGIN - 14.0;
        // The width does not depend on the place of the scroll bar of the device chain.
        let room = Room::of_page(vec2(clip.width() - RAIL, height));
        let panel = Self::new(ui, synth, knobs, (room, false));
        panel.styled(ui, |ui| match page {
            MdrcPage::Sound => panel.sound(ui, room.height, actions),
            MdrcPage::Tables => panel.tables(ui, room.height, actions),
        });
    }

    /// Show the page "Sound" and the tables under it in the large window.
    pub fn show_window(
        ui: &mut Ui,
        synth: SynthView<'a>,
        knobs: &Knobs<'k, L, A>,
        actions: &mut Vec<Action>,
    ) {
        let room = Room::of_window(ui.available_size());
        let panel = Self::new(ui, synth, knobs, (room, true));
        panel.styled(ui, |ui| {
            ui.vertical(|ui| {
                panel.sound(ui, room.height, actions);
                panel.tables(ui, room.tables, actions);
            });
        });
    }

    /// Show `add` with the texts and the spaces of the panel.
    fn styled(&self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        ui.scope(|ui| {
            let line = self.room.set_text(ui);
            let spacing = ui.spacing_mut();
            spacing.item_spacing = vec2(GAP, GAP);
            spacing.button_padding = vec2(2.0, 0.0);
            spacing.interact_size.y = line;
            add(ui);
        });
    }

    /// Give an ID for a part of the panel.
    fn part_id(&self, part: &str) -> Id {
        Id::unique(("mdrc", part, self.synth.track.0, self.is_large))
    }

    /// Give the version of the chip.
    fn version(&self) -> Version {
        Version::ALL[usize::from(self.is_on(index::CHIP))]
    }

    /// Tell if the switch `index` is on.
    fn is_on(&self, index: usize) -> bool {
        self.synth.value(index) >= 0.5
    }

    /// Show a small button that sets the parameter `index` to `to`. It is lit while `is_on`.
    fn button(
        &self,
        ui: &mut Ui,
        (width, text, hint): (f32, &str, &str),
        (index, to, is_on): (usize, f32, bool),
        actions: &mut Vec<Action>,
    ) {
        let size = vec2(width, row_height(ui));
        let button = Button::new(RichText::new(text).small()).selected(is_on);
        let response = ui.add_sized(size, button).hint(hint);
        let is_click = self.knobs.attach(ui, &response, index, actions) && response.clicked();
        if is_click && self.synth.value(index) != to {
            actions.push(InstrumentAction::Param(self.synth.track, index, to).into());
        }
    }

    /// Show a small button that switches the parameter `index` on and off.
    fn switch(
        &self,
        ui: &mut Ui,
        texts: (f32, &str, &str),
        index: usize,
        actions: &mut Vec<Action>,
    ) {
        let is_on = self.is_on(index);
        let to = if is_on { 0.0 } else { 1.0 };
        self.button(ui, texts, (index, to, is_on), actions);
    }

    /// Show a small menu with the steps of the parameter `index`.
    fn steps(
        &self,
        ui: &mut Ui,
        (width, label): (f32, &str),
        index: usize,
        actions: &mut Vec<Action>,
    ) {
        let info = &self.synth.infos[index];
        let value = self.synth.step_name(index);
        let response = menu_cell(ui, width, label, value, info.name);
        let response = response.hint(format!("{}: {value}", info.name));
        let is_free = self.knobs.attach(ui, &response, index, actions);
        let now = self.synth.value(index).round() as usize;
        if let Some(step) = menu(&response, is_free, now, info.steps.iter().copied()) {
            actions.push(InstrumentAction::Param(self.synth.track, index, step as f32).into());
        }
    }

    /// Show a knob with its short name.
    fn knob(&self, ui: &mut Ui, index: usize, name: &str, actions: &mut Vec<Action>) {
        // The knob scales the text of the window.
        let size = small_font(ui.style()).size;
        set_small(ui, self.small);
        self.knobs.control_labeled(ui, index, name, actions);
        set_small(ui, size);
    }

    /// Show the knobs of the parameters with their short names in one row over the block.
    fn knob_row(&self, ui: &mut Ui, knobs: &[(usize, &str)], actions: &mut Vec<Action>) {
        let cell = self.room.knob();
        row(ui, cell.y, |ui| {
            ui.spacing_mut().item_spacing.x = self.knob_gap();
            for (index, name) in knobs {
                self.knob(ui, *index, name, actions);
            }
        });
    }

    /// Give the space between two of the four knobs of a block.
    fn knob_gap(&self) -> f32 {
        ((self.room.block - 4.0 * self.room.knob().x) / 3.0).floor()
    }
}

/// Give the height of a row of buttons.
fn row_height(ui: &Ui) -> f32 {
    ui.spacing().interact_size.y
}

/// Show controls side by side in a row of `height` points.
fn row<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), height);
    let layout = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_height(height);
        add(ui)
    })
    .inner
}

/// Show controls in a frame. `size` is the size in the frame.
fn block(ui: &mut Ui, size: Vec2, add: impl FnOnce(&mut Ui)) {
    // A quiet line: the curves are the first thing to see.
    let line = dim_color(ui.visuals()).gamma_multiply(0.35);
    egui::Frame::new()
        .stroke(Stroke::new(1.0, line))
        .corner_radius(3)
        .inner_margin(MARGIN)
        .show(ui, |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            ui.vertical(add);
        });
}

/// Show the title of a block in `width` points.
fn title(ui: &mut Ui, width: f32, text: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, row_height(ui)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, text));
    let (font, color) = (small_font(ui.style()), ui.visuals().strong_text_color());
    let at = rect.left_center();
    ui.painter()
        .text(at, Align2::LEFT_CENTER, text, font, color);
}

/// Show a button with a weak `label` at the left and its `value` at the right. `name` is for the
/// accessibility tools.
fn menu_cell(ui: &mut Ui, width: f32, label: &str, value: &str, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, row_height(ui)), Sense::click());
    response.widget_info(|| {
        // The form of the step menus in the other panels.
        WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{name}: {value}"))
    });
    let look = ui.style().interact(&response);
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        look.corner_radius,
        look.weak_bg_fill,
        look.bg_stroke,
        StrokeKind::Inside,
    );
    let font = small_font(ui.style());
    let inner = rect.shrink2(vec2(3.0, 0.0));
    let hint = super::theme::Palette::of_ui(ui).hint;
    let left = inner.left_center();
    painter.text(left, Align2::LEFT_CENTER, label, font.clone(), hint);
    // A value without a label is in the middle.
    let (at, align) = if label.is_empty() {
        (inner.center(), Align2::CENTER_CENTER)
    } else {
        (inner.right_center(), Align2::RIGHT_CENTER)
    };
    painter.text(at, align, value, font, ui.visuals().text_color());
    response
}

/// Show the list of a [`menu_cell`] after a click on it. Give the step that the user selects.
/// `is_free` tells that the click is for the list.
fn menu(
    response: &Response,
    is_free: bool,
    now: usize,
    steps: impl Iterator<Item = impl Into<String>>,
) -> Option<usize> {
    let popup = Popup::menu(response);
    if !popup.is_open() && !(is_free && response.clicked()) {
        return None;
    }
    let mut selected = None;
    popup.show(|ui| {
        ScrollArea::vertical()
            .max_height(MENU_HEIGHT)
            .show(ui, |ui| {
                for (n, step) in steps.enumerate() {
                    if ui.selectable_label(n == now, step.into()).clicked() {
                        selected = Some(n);
                    }
                }
            });
    });
    selected
}

/// Give the lower `height` points of `rect`, and the rest over them.
fn split_bottom(rect: Rect, height: f32) -> (Rect, Rect) {
    rect.split_top_bottom_at_y(rect.bottom() - height)
}
