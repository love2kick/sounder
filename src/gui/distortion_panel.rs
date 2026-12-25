//! The panel of the distortion: the bands on a picture of the sound.
//!
//! The rows: the 4 places for bands with the names of the pages, the picture
//! with the transfer curve of the selected band next to it, the page, and the
//! level of the band with the values of the device. The page "Drive" has the
//! curve and the filter, the page "Dynamics" the gate, the dynamics, the
//! feedback and the width. A wide large view shows both. The picture has
//! the spectrum after the device and an area for each band. A double-click on
//! a band or a click on "+" splits a band. All curves come from the formulas
//! and the coefficients of the engine ([`distortion::Response`]).
//!
//! The selected band and the page are in the egui memory: the panel and the
//! large view ([`super::large_view`]) share them. While the pointer is on the panel, the
//! keys of [`Panel::keys`] belong to the selected band.

use eframe::egui::{
    self, Align2, Button, Context, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::distortion::{
    self, BAND, BANDS, FilterKind, Kind, STATE_BYPASS, STATE_MUTE, STATE_ON,
};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::graphs::{self, FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::{self, GRIP, Grip, Tag};
use sounder_ui::wheel;

use super::actions::Action;
use super::info::Hint;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::theme::Palette;
use super::track_controls::{self, SOLO_COLOR};
use super::{knob_link, label_font, label_mono, large_view, small_mono};
use crate::controller::Controller;
use crate::controller::distortion::split_range;

/// The width of the panel in points.
pub const WIDTH: f32 = 500.0;

/// The lowest and the highest picture in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The width of the transfer curve in the device panel and in the large view.
const CURVE_WIDTHS: (f32, f32) = (110.0, 220.0);

/// The space between the picture and the transfer curve in points.
const GAP: f32 = 6.0;

/// The levels in dB at the top and at the bottom of the picture: the range
/// of the level of a band.
const RANGE: (f32, f32) = (12.0, -36.0);

/// The levels in dB with a line and a number.
const GRID_DB: [f32; 3] = [0.0, -12.0, -24.0];

/// The size of the box of a place in the first row in points.
const CHIP: Vec2 = vec2(22.0, 18.0);

/// The size of a button of the selected band in points.
const BUTTON: Vec2 = vec2(66.0, 20.0);

/// The scale of the knobs in the device panel: two rows fit under the picture.
const KNOB_SCALE: f32 = 0.85;

/// The width in points from which the large view has both pages in one row,
/// with the knobs of the device panel.
const BOTH_WIDTH: f32 = 880.0;

/// The space around a handle and a split line that takes the pointer, in points.
const REACH: f32 = 2.0;

/// The drive in dB for one point of the wheel or of a drag.
const DRIVE_PER_POINT: f32 = 0.02;

/// The drive in dB for one point of a drag on the transfer curve or with Alt.
const DRIVE_PER_DRAG: f32 = 0.25;

/// The bias for one point of a drag on the transfer curve.
const BIAS_PER_DRAG: f32 = 0.01;

/// The shape for one point of the wheel.
const SHAPE_PER_POINT: f32 = 0.001;

/// The height of the bar of the highest drive in points.
const DRIVE_BAR: f32 = 10.0;

/// The distance of the points of an area on the picture in points.
const AREA_STEP: usize = 3;

const NO_DRIVE: &str = "Clean has no drive. Select a type.";
const NO_FILTER: &str = "The filter is off. Select a filter.";
const BYPASSED: &str = "This band is bypassed. Click On.";
const MUTED: &str = "This band is muted. Click On.";
const NO_GATE: &str = "The gate is off. Turn \"Gate\" up from -80 dB.";
const NO_FEEDBACK: &str = "The feedback is off. Turn \"Feedback\" up.";

/// The pages of the controls of a band, with their hints.
const PAGES: [(&str, &str); 2] = [
    ("Drive", "The type, the drive and the filter of the band"),
    (
        "Dynamics",
        "The gate, the dynamics, the feedback and the width of the band",
    ),
];

/// The size of the button of a page in points.
const TAB: Vec2 = vec2(70.0, 18.0);

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

/// Show in the status bar which band sounds alone. The solo stays on while
/// the user works in another place: a click on the text ends it.
pub fn solo_status(ui: &mut Ui, controller: &mut Controller) {
    let Some((id, band)) = controller.distortion_solo() else {
        return;
    };
    super::line_light::separator(ui);
    let device = controller.device_label(id);
    let text = RichText::new(format!("Solo: band {} of {device}", band + 1));
    let button = Button::new(text.color(egui::Color32::BLACK)).fill(SOLO_COLOR);
    let hint = "Only this band sounds. Click to hear all bands. An export never has the solo";
    if ui.add(button).hint(hint).clicked() {
        controller.solo_distortion_band(None);
    }
}

/// Show the panel of a distortion. In the large view (`large`) the picture
/// fills the window.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let infos = model_params(device);
    let value = |n: usize| device.params.get(n).copied().unwrap_or(infos[n].default);
    let values: Vec<f32> = (0..infos.len()).map(value).collect();
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let both = large && width >= BOTH_WIDTH;
    let panel = Panel {
        controller,
        id: device.id,
        infos,
        response: distortion::Response::new(&values, rate),
        values,
        large,
        both,
        scale: match (large, both) {
            (false, _) => KNOB_SCALE,
            (true, false) => 1.0,
            (true, true) => (KNOB_SCALE * width / BOTH_WIDTH).min(1.0),
        },
    };
    // The picture takes the room that the other rows leave.
    let gap = ui.spacing().item_spacing.y;
    let rest = CHIP.y + 2.0 * panel.knob_height() + 5.0 * gap;
    let room = ui.available_height() - rest;
    let height = if large {
        room.max(HEIGHTS.1)
    } else {
        room.clamp(HEIGHTS.0, HEIGHTS.1)
    };
    let shown = ui.vertical(|ui| {
        panel.follow_link(ui);
        panel.watch(ui, actions);
        panel.places(ui, width, actions);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let side = if large {
                CURVE_WIDTHS.1
            } else {
                CURVE_WIDTHS.0
            };
            panel.picture(ui, vec2(width - side - GAP, height), actions);
            panel.transfer(ui, vec2(side, height.min(side.max(HEIGHTS.1))), actions);
        });
        panel.controls(ui, actions);
    });
    if large_view::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    controller: &'a Controller,
    id: DeviceId,
    infos: &'static [ParamInfo],
    /// The curves of the bands.
    response: distortion::Response,
    /// All parameter values.
    values: Vec<f32>,
    large: bool,
    /// Tells if both pages of controls show, next to each other.
    both: bool,
    /// The scale of the knobs.
    scale: f32,
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str, n: usize) -> Id {
        Id::unique(("distortion", part, self.id.0, n, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    /// The number of bands that run.
    fn count(&self) -> usize {
        self.response.bands()
    }

    fn state(&self, n: usize) -> f32 {
        self.values[BAND[n].state]
    }

    fn kind(&self, n: usize) -> Kind {
        Kind::from_value(self.values[BAND[n].kind])
    }

    /// Give a value as text, for example `12.0 dB`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the selected band. A new device shows the band above the clean one.
    fn selected(&self, ctx: &Context) -> usize {
        ctx.data(|d| d.get_temp::<usize>(self.selection_id()))
            .unwrap_or(1)
            .min(self.count() - 1)
    }

    fn selection_id(&self) -> Id {
        Id::unique(("distortion band", self.id.0))
    }

    fn select(&self, ctx: &Context, n: usize) {
        ctx.data_mut(|d| d.insert_temp(self.selection_id(), n));
    }

    /// The ID of the page: the number of an entry of [`PAGES`].
    fn page_id(&self) -> Id {
        Id::unique(("distortion page", self.id.0))
    }

    fn page(&self, ctx: &Context) -> usize {
        ctx.data(|d| d.get_temp(self.page_id())).unwrap_or(0)
    }

    fn open_page(&self, ctx: &Context, page: usize) {
        ctx.data_mut(|d| d.insert_temp(self.page_id(), page));
    }

    /// Show the band and the page of the knob that a modulator or an
    /// automation lane looks for.
    fn follow_link(&self, ui: &Ui) {
        let learn = |index| Some(LearnTarget::Device(self.id, index));
        let wanted = knob_link::wanted_index(ui.ctx(), self.infos.len(), learn);
        let Some((index, band)) =
            wanted.and_then(|index| Some((index, distortion::band_of(index)?)))
        else {
            return;
        };
        self.select(ui.ctx(), band);
        let on_page = |page: usize| page_controls(page, band).iter().any(|c| c.0 == index);
        if let Some(page) = (0..PAGES.len()).find(|page| on_page(*page)) {
            self.open_page(ui.ctx(), page);
        }
    }

    /// Tell if only band `n` sounds.
    fn is_solo(&self, n: usize) -> bool {
        self.controller.distortion_solo() == Some((self.id, n))
    }

    /// Give the action of a click on Solo: this band alone, or all bands again.
    fn toggle_solo(&self, n: usize) -> Action {
        Action::SoloBand((!self.is_solo(n)).then_some((self.id, n)))
    }

    /// Ask for the level of the selected band. Only one device has its
    /// spectrum on the window, and it is the one with a live level.
    fn watch(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let band = self.selected(ui.ctx());
        if self.controller.scope() == Some(self.id)
            && self.controller.needs_distortion_watch((self.id, band))
        {
            actions.push(Action::WatchBand(self.id, band));
        }
    }

    /// Give an action that changes the device in an undo step of its own.
    fn edit(&self, label: &'static str, changes: Vec<(usize, f32)>) -> Action {
        Action::EditDevice(self.id, label, changes)
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        Action::DeviceParam(self.id, index, self.infos[index].clamp(value))
    }

    fn set_kind(&self, n: usize, kind: Kind) -> Action {
        self.edit("Band type", vec![(BAND[n].kind, kind.value())])
    }

    fn set_state(&self, n: usize, state: f32) -> Action {
        self.edit("Band state", vec![(BAND[n].state, state)])
    }

    /// Give the action of the On button and of Enter: bypass, or on again.
    fn toggle_on(&self, n: usize) -> Action {
        let is_on = self.state(n) == STATE_ON;
        self.set_state(n, if is_on { STATE_BYPASS } else { STATE_ON })
    }

    fn toggle_mute(&self, n: usize) -> Action {
        let is_mute = self.state(n) == STATE_MUTE;
        self.set_state(n, if is_mute { STATE_ON } else { STATE_MUTE })
    }

    /// Give the action that changes the drive by a part in dB, or `None` for
    /// a band without a drive.
    fn turn_drive(&self, n: usize, db: f32) -> Option<Action> {
        let drive = BAND[n].drive;
        (self.kind(n) != Kind::Clean).then(|| self.set(drive, self.values[drive] + db))
    }

    /// Give the band at a frequency in Hz.
    fn band_at(&self, hz: f32) -> usize {
        let splits = self.response.splits();
        splits.iter().filter(|split| **split <= hz).count()
    }

    /// Give the frequency in Hz in the middle of a band.
    fn center(&self, n: usize) -> f32 {
        let (low, high) = self.response.range(n);
        (low * high).sqrt()
    }

    /// Split the band at `hz` and select the new one.
    fn split(&self, ctx: &Context, hz: f32, actions: &mut Vec<Action>) {
        if self.count() < BANDS {
            self.select(ctx, self.band_at(hz) + 1);
        }
        actions.push(Action::SplitBand(self.id, hz));
    }

    /// Remove a band and select its neighbor.
    fn remove(&self, ctx: &Context, n: usize, actions: &mut Vec<Action>) {
        if self.count() > 1 {
            self.select(ctx, n.saturating_sub(1));
        }
        actions.push(Action::RemoveBand(self.id, n));
    }

    /// Tell why all controls of a band are dim, or `None`.
    fn off_reason(&self, n: usize) -> Option<&'static str> {
        match self.state(n) {
            STATE_BYPASS => Some(BYPASSED),
            STATE_MUTE => Some(MUTED),
            _ => None,
        }
    }

    /// Show the 4 places: a number for each band, "+" for the next one.
    fn places(&self, ui: &mut Ui, width: f32, actions: &mut Vec<Action>) {
        let selected = self.selected(ui.ctx());
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            for n in 0..BANDS {
                if n > self.count() {
                    // The place stays: the text after it does not move.
                    ui.allocate_exact_size(CHIP, Sense::hover());
                } else if n == self.count() {
                    if self.add_chip(ui, n + 1).clicked() {
                        self.split(ui.ctx(), self.center(n - 1), actions);
                    }
                } else {
                    let response = self.chip(ui, n, n == selected);
                    if response.clicked() {
                        self.select(ui.ctx(), n);
                    }
                    let hz = self.center(n);
                    response.context_menu(|ui| self.band_menu(ui, n, hz, actions));
                }
            }
            ui.add_space(8.0);
            if !self.both {
                let page = self.page(ui.ctx());
                for (n, (name, hint)) in PAGES.into_iter().enumerate() {
                    let button = Button::selectable(n == page, name).min_size(TAB);
                    if ui.add_sized(TAB, button).hint(hint).clicked() {
                        self.open_page(ui.ctx(), n);
                    }
                }
                ui.add_space(8.0);
            }
            ui.label(
                RichText::new("Double-click a band to split it")
                    .weak()
                    .font(label_font(ui.style())),
            );
            if !self.large {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    large_view::button(ui, self.id);
                });
            }
        });
    }

    /// Show the box that splits the highest band.
    fn add_chip(&self, ui: &mut Ui, number: usize) -> Response {
        let (rect, response) = ui.allocate_exact_size(CHIP, Sense::click());
        response.widget_info(|| {
            let text = format!("Add band {number}");
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        let palette = Palette::of_ui(ui);
        let color = if response.hovered() {
            palette.text
        } else {
            ui.visuals().weak_text_color()
        };
        let edge = Stroke::new(1.0, palette.grid_line);
        let painter = ui.painter();
        painter.rect_stroke(rect, 3.0, edge, StrokeKind::Inside);
        let font = label_font(ui.style());
        painter.text(rect.center(), Align2::CENTER_CENTER, "+", font, color);
        response.hint("Split the highest band in its middle")
    }

    /// Show the box of band `n`.
    fn chip(&self, ui: &mut Ui, n: usize, selected: bool) -> Response {
        let (rect, response) = ui.allocate_exact_size(CHIP, Sense::click());
        let number = n + 1;
        response.widget_info(|| {
            let text = format!("Band {number}");
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        self.band_box(ui, ui.painter(), rect, n, (selected, response.hovered()));
        response.hint_with(|| {
            let state = match self.state(n) {
                STATE_BYPASS => "bypassed",
                STATE_MUTE => "muted",
                _ => "on",
            };
            let solo = if self.is_solo(n) {
                " Only this band sounds: click Solo to hear all bands."
            } else {
                ""
            };
            format!("Band {number} is {state}.{solo} Click to select it. Right-click for the menu.")
        })
    }

    /// Paint the box with the number of a band: weak for a bypass, with a line
    /// through it for a mute.
    fn band_box(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        n: usize,
        (selected, hot): (bool, bool),
    ) {
        let edge = if hot { 2.0 } else { 1.0 };
        let look = Grip {
            filled: selected,
            off: self.state(n) != STATE_ON,
            edge: Palette::of_ui(ui).line_width.max(edge),
        };
        let text = (n + 1).to_string();
        if self.is_solo(n) {
            // The color of each solo in the program. A frame shows the selection.
            let ink = egui::Color32::BLACK;
            painter.rect_filled(rect, 3.0, SOLO_COLOR);
            if selected || hot {
                let edge = Stroke::new(edge + 0.5, ui.visuals().text_color());
                painter.rect_stroke(rect, 3.0, edge, StrokeKind::Inside);
            }
            let font = label_font(ui.style());
            painter.text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
            return;
        }
        handle::grip(ui, painter, rect, &text, label_font(ui.style()), look);
        if self.state(n) == STATE_MUTE {
            let color = if selected {
                ui.visuals().panel_fill
            } else {
                sounder_ui::widgets::dim_color(ui.visuals())
            };
            let line = rect.shrink(3.0);
            painter.line_segment([line.left_bottom(), line.right_top()], (1.5, color));
        }
    }

    /// Show the picture with the bands, the split lines and the handles.
    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let rate = self.controller.sample_rate().unwrap_or(48_000) as f32;
        let selected = self.selected(ui.ctx());
        let spectrum = self.controller.spectrum(self.id);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &GRID_DB,
            foot: DRIVE_BAR,
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE)
        };
        let is_muted = self.state(selected) == STATE_MUTE;
        let (response, axes) = plot.show(ui, |hz| {
            if is_muted {
                // Under the picture: the band gives no sound.
                2.0 * RANGE.1
            } else {
                self.response.band_db(selected, hz)
            }
        });
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Distortion picture")
        });
        if ui.is_rect_visible(axes.rect) {
            self.areas(ui, &axes, selected);
        }
        let pointed = |at: Pos2| axes.hz(at.x);
        if let Some(at) = response.interact_pointer_pos() {
            if response.double_clicked() {
                self.split(ui.ctx(), pointed(at), actions);
            } else if response.clicked() || response.secondary_clicked() {
                self.select(ui.ctx(), self.band_at(pointed(at)));
            }
            if response.secondary_clicked() {
                ui.data_mut(|d| d.insert_temp(self.part_id("menu place", 0), pointed(at)));
            }
        }
        let wheel = wheel::turn_points(ui, &response, self.part_id("wheel", 0));
        if wheel != 0.0
            && let Some(at) = response.hover_pos()
        {
            let n = self.band_at(pointed(at));
            self.select(ui.ctx(), n);
            actions.extend(self.turn_drive(n, wheel * DRIVE_PER_POINT));
        }
        response.context_menu(|ui| {
            let hz = ui.data(|d| d.get_temp::<f32>(self.part_id("menu place", 0)));
            let hz = hz.unwrap_or_else(|| self.center(selected));
            self.band_menu(ui, self.band_at(hz), hz, actions);
        });
        response.hint(
            "Double-click a band to split it. Wheel: drive. Right-click for the menu. The filled \
             area at the back is the spectrum after the device. The bar at the bottom of a band \
             is its drive.",
        );

        for n in 0..self.response.splits().len() {
            self.split_line(ui, &axes, n, actions);
        }
        // The selected handle is the last one: it is on top.
        let others = (0..self.count()).filter(|n| *n != selected);
        let mut tag = None;
        for n in others.chain([selected]) {
            let (grip, hot) = self.handle(ui, &axes, n, n == selected, actions);
            if hot {
                tag = Some((n, grip));
            }
        }
        if let Some((n, grip)) = tag {
            let drive = if self.kind(n) == Kind::Clean {
                String::new()
            } else {
                format!(" · drive {}", self.text(BAND[n].drive))
            };
            let level = self.text(BAND[n].level);
            let text = format!("{}{drive} · level {level}", self.kind(n).name());
            self.tag(ui, &axes, grip, text);
        }
    }

    /// Show a text under a handle, or above it near the bottom of the picture.
    fn tag(&self, ui: &Ui, axes: &FrequencyAxes, grip: Rect, text: String) {
        let tag = Tag::new(ui, text, label_mono(ui.style()));
        let size = tag.size();
        let below = grip.bottom() + 5.0;
        let y = if below + size.y < axes.rect.bottom() - DRIVE_BAR {
            below
        } else {
            grip.top() - 5.0 - size.y
        };
        let at = pos2(grip.center().x - size.x / 2.0, y);
        tag.paint(ui, &ui.painter_at(axes.rect), axes.rect, at);
    }

    /// Paint the areas of the bands and the bars of their drives.
    fn areas(&self, ui: &Ui, axes: &FrequencyAxes, selected: usize) {
        let painter = ui.painter_at(axes.rect);
        let visuals = ui.visuals();
        let (accent, text) = (visuals.selection.stroke.color, visuals.text_color());
        let width = axes.rect.width() as usize;
        let solo = (0..self.count()).find(|n| self.is_solo(*n));
        for (n, place) in BAND.iter().enumerate().take(self.count()) {
            let is_selected = n == selected;
            let color = if is_selected { accent } else { text };
            let (low, high) = self.response.range(n);
            if solo == Some(n) {
                self.solo_mark(ui, &painter, axes, n);
            } else if solo.is_some() {
                // This band is silent now: only its handle stays.
                continue;
            }
            if self.state(n) != STATE_MUTE {
                let line: Vec<Pos2> = (0..=width / AREA_STEP)
                    .map(|step| axes.rect.left() + (step * AREA_STEP) as f32)
                    .map(|x| axes.point(axes.hz(x), self.response.band_db(n, axes.hz(x))))
                    .collect();
                let strength = if is_selected { 0.22 } else { 0.08 };
                graphs::fill_below(&painter, axes.rect, &line, color.gamma_multiply(strength));
                if !is_selected {
                    let line = line.into_iter().filter(|at| at.y < axes.rect.bottom());
                    let stroke = Stroke::new(1.0, color.gamma_multiply(0.5));
                    painter.add(Shape::line(line.collect(), stroke));
                }
            }
            if self.state(n) == STATE_ON && self.kind(n) != Kind::Clean {
                let info = &self.infos[place.drive];
                let part = (self.values[place.drive] / info.max).max(0.0);
                let bar = Rect::from_x_y_ranges(
                    axes.x(low) + 2.0..=axes.x(high) - 2.0,
                    axes.rect.bottom() - DRIVE_BAR * part..=axes.rect.bottom(),
                );
                painter.rect_filled(bar, 0.0, color.gamma_multiply(0.45));
            }
        }
    }

    /// Paint the range of the band `n` that sounds alone, with a text.
    fn solo_mark(&self, ui: &Ui, painter: &egui::Painter, axes: &FrequencyAxes, n: usize) {
        let (low, high) = self.response.range(n);
        let area = Rect::from_x_y_ranges(axes.x(low)..=axes.x(high), axes.rect.y_range());
        painter.rect_filled(area, 0.0, SOLO_COLOR.gamma_multiply(0.25));
        let font = label_font(ui.style());
        let galley = painter.layout_no_wrap("Solo".to_owned(), font, egui::Color32::BLACK);
        let size = galley.size() + vec2(8.0, 2.0);
        // At the top, or under the handles of the split lines (a narrow band) and of
        // the band. Always in the picture.
        let room = axes.rect.shrink2(size / 2.0);
        let x = area.center().x.clamp(room.left(), room.right());
        let place = |top: f32| Rect::from_min_size(pos2(x - size.x / 2.0, top), size);
        let grip = self.grip_box(axes, n);
        let (top, under_lines) = (axes.rect.top() + 1.0, axes.rect.top() + GRIP.y + 2.0);
        let is_narrow = area.width() < size.x + 2.0 * GRIP.x;
        let first = place(if is_narrow { under_lines } else { top });
        let rect = if first.expand(1.0).intersects(grip) {
            place(under_lines.max(grip.bottom() + 2.0))
        } else {
            first
        };
        painter.rect_filled(rect, 3.0, SOLO_COLOR);
        painter.galley(rect.min + vec2(4.0, 1.0), galley, egui::Color32::BLACK);
    }

    /// Show the line of split `n` with its handle, and move it with a drag.
    fn split_line(&self, ui: &Ui, axes: &FrequencyAxes, n: usize, actions: &mut Vec<Action>) {
        let splits = self.response.splits();
        let x = axes.x(splits[n]);
        let rect = axes.rect;
        let top = pos2(x, rect.top() + GRIP.y / 2.0);
        let line = Rect::from_x_y_ranges(x - 3.0 - REACH..=x + 3.0 + REACH, rect.y_range());
        let response = ui.interact(line, self.part_id("split", n), Sense::click_and_drag());
        response.widget_info(|| {
            let position = f64::from(self.infos[distortion::SPLIT].to_normalized(splits[n]));
            egui::WidgetInfo::slider(true, position, format!("Split {} line", n + 1))
        });
        if response.dragged()
            && let Some(at) = handle::drag_place(ui, &response, top)
        {
            let (low, high) = split_range(splits, n);
            // Two lines can be so near that the range is empty: the line stays.
            if low <= high {
                let hz = axes.hz(at.x).clamp(low, high);
                actions.push(self.set(distortion::SPLIT + n, hz));
            }
        }
        response.context_menu(|ui| {
            if ui
                .button("Remove")
                .hint("Remove the line: the band above it joins the band below it")
                .clicked()
            {
                self.remove(ui.ctx(), n + 1, actions);
                ui.close();
            }
        });
        let hot = response.hovered() || response.dragged();
        let painter = ui.painter_at(rect);
        let color = if hot {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().text_color()
        };
        let edge = Palette::of_ui(ui).line_width.max(1.0);
        painter.vline(x, rect.y_range(), Stroke::new(edge, color));
        // The handle: an arrow to each side.
        let grip = Rect::from_center_size(top, GRIP);
        let look = Grip {
            filled: hot,
            off: false,
            edge,
        };
        handle::grip(ui, &painter, grip, "", label_font(ui.style()), look);
        let ink = if hot {
            ui.visuals().panel_fill
        } else {
            ui.visuals().text_color()
        };
        for side in [-1.0, 1.0] {
            let at = |dx: f32, dy: f32| top + vec2(side * dx, dy);
            let arrow = vec![at(4.5, 0.0), at(1.5, -3.0), at(1.5, 3.0)];
            painter.add(Shape::convex_polygon(arrow, ink, Stroke::NONE));
        }
        if hot {
            self.tag(
                ui,
                axes,
                grip,
                self.infos[distortion::SPLIT].format(splits[n]),
            );
        }
        response
            .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal)
            .hint_with(|| {
                format!(
                    "Split between band {} and band {}: {}\nDrag: frequency. Shift: fine steps. \
                     Right-click: remove.",
                    n + 1,
                    n + 2,
                    self.infos[distortion::SPLIT].format(splits[n])
                )
            });
    }

    /// Give the box of the handle of band `n`.
    fn grip_box(&self, axes: &FrequencyAxes, n: usize) -> Rect {
        let at = axes.point(self.center(n), self.values[BAND[n].level]);
        let room = axes.rect.shrink2(GRIP / 2.0);
        Rect::from_center_size(room.clamp(at), GRIP)
    }

    /// Show the handle of band `n` and change its level with a drag. Give its
    /// box and tell if the pointer has it.
    fn handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        n: usize,
        selected: bool,
        actions: &mut Vec<Action>,
    ) -> (Rect, bool) {
        let place = &BAND[n];
        let at = axes.point(self.center(n), self.values[place.level]);
        let grip = self.grip_box(axes, n);
        let id = self.part_id("handle", n);
        let response = ui.interact(grip.expand(REACH), id, Sense::click_and_drag());
        response.widget_info(|| {
            let info = &self.infos[place.level];
            let position = f64::from(info.to_normalized(self.values[place.level]));
            egui::WidgetInfo::slider(true, position, format!("Band {} handle", n + 1))
        });
        if response.clicked() || response.secondary_clicked() || response.drag_started() {
            self.select(ui.ctx(), n);
        }
        let wheel = wheel::turn_points(ui, &response, self.part_id("wheel", 0));
        if response.double_clicked() {
            // No undo step without a change.
            if self.values[place.level] != 0.0 {
                actions.push(self.edit("Band level", vec![(place.level, 0.0)]));
            }
        } else if wheel != 0.0 {
            actions.extend(self.turn_drive(n, wheel * DRIVE_PER_POINT));
        } else if response.dragged() {
            if ui.input(|i| i.modifiers.alt) {
                // The handle stays: only the drive changes.
                let step = handle::drag_step(ui, &response);
                if step.y != 0.0 {
                    actions.extend(self.turn_drive(n, -step.y * DRIVE_PER_DRAG));
                }
                handle::keep_place(ui, &response, at);
            } else if let Some(at) = handle::drag_place(ui, &response, at) {
                actions.push(self.set(place.level, axes.db(at.y)));
            }
        }
        response.context_menu(|ui| self.band_menu(ui, n, self.center(n), actions));
        let hot = response.hovered() || response.dragged();
        self.band_box(ui, &ui.painter_at(axes.rect), grip, n, (selected, hot));
        response
            .on_hover_and_drag_cursor(CursorIcon::ResizeVertical)
            .hint_with(|| {
                format!(
                    "Band {}: {}, drive {}, level {}\nDrag: level. Wheel or Alt and drag: drive. \
                     Shift: fine steps. Double-click: 0 dB. Right-click: type.",
                    n + 1,
                    self.kind(n).name(),
                    self.text(place.drive),
                    self.text(place.level),
                )
            });
        (grip, hot)
    }

    /// Show the menu of a band: the types, the state, split at `hz`, and remove.
    fn band_menu(&self, ui: &mut Ui, n: usize, hz: f32, actions: &mut Vec<Action>) {
        for kind in Kind::ALL {
            if ui.radio(kind == self.kind(n), kind.name()).clicked() {
                if kind != self.kind(n) {
                    actions.push(self.set_kind(n, kind));
                }
                ui.close();
            }
        }
        ui.separator();
        let mut on = self.state(n) == STATE_ON;
        if ui.checkbox(&mut on, "On").clicked() {
            actions.push(self.toggle_on(n));
            ui.close();
        }
        let mut mute = self.state(n) == STATE_MUTE;
        if ui.checkbox(&mut mute, "Mute").clicked() {
            actions.push(self.toggle_mute(n));
            ui.close();
        }
        let mut solo = self.is_solo(n);
        if ui.checkbox(&mut solo, "Solo").clicked() {
            actions.push(self.toggle_solo(n));
            ui.close();
        }
        ui.separator();
        if ui.button("Split here").clicked() {
            self.split(ui.ctx(), hz, actions);
            ui.close();
        }
        if ui.button("Copy this band to all bands").clicked() {
            actions.push(Action::CopyBand(self.id, n));
            ui.close();
        }
        if ui.button("Remove band").clicked() {
            self.remove(ui.ctx(), n, actions);
            ui.close();
        }
    }

    /// Show the transfer curve of the selected band. A drag on it changes the
    /// drive and the bias.
    fn transfer(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Transfer curve")
        });
        let place = &BAND[n];
        let kind = self.kind(n);
        if kind != Kind::Clean {
            let wheel = wheel::turn_points(ui, &response, response.id);
            if response.double_clicked() {
                let list = [place.drive, place.shape, place.bias];
                let changes = list.map(|index| (index, self.infos[index].default));
                actions.push(self.edit("Reset curve", changes.to_vec()));
            } else if wheel != 0.0 {
                let shape = self.values[place.shape] + wheel * SHAPE_PER_POINT;
                actions.push(self.set(place.shape, shape));
            } else if response.dragged() {
                let step = handle::drag_step(ui, &response);
                if step != Vec2::ZERO {
                    let changes = [
                        (place.drive, -step.y * DRIVE_PER_DRAG),
                        (place.bias, step.x * BIAS_PER_DRAG),
                    ]
                    .map(|(index, change)| {
                        let value = self.values[index] + change;
                        (index, self.infos[index].clamp(value))
                    });
                    actions.push(Action::DeviceParams(self.id, changes.to_vec()));
                }
            }
        }
        if ui.is_rect_visible(rect) {
            self.paint_transfer(ui, rect, n);
        }
        response
            .on_hover_and_drag_cursor(CursorIcon::Move)
            .hint_with(|| {
                let text = match kind {
                    Kind::Clean => return NO_DRIVE.to_owned(),
                    Kind::Slew => " Slew acts on fast changes. The curve shows slow signals.",
                    _ => "",
                };
                format!(
                    "The output of band {} for each input level. The thick part is the level now.\
                     {text}\nDrag up and down: drive. Left and right: bias. Wheel: shape. \
                     Shift: fine steps. Double-click: defaults.",
                    n + 1
                )
            });
    }

    /// Paint the transfer curve of band `n`, from the input -1 to 1.
    fn paint_transfer(&self, ui: &Ui, rect: Rect, n: usize) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        painter.hline(rect.x_range(), rect.center().y, line);
        painter.vline(rect.center().x, rect.y_range(), line);

        let transfer = self.response.transfer(n);
        // Two points for each pixel column: folds and steps stay sharp.
        let count = 2 * rect.width() as usize;
        let samples: Vec<(f32, f32)> = (0..=count)
            .map(|step| 2.0 * step as f32 / count as f32 - 1.0)
            .map(|x| (x, transfer.at(x)))
            .collect();
        // A bias or an offset can lift the curve over 1: it always fits.
        let peak = samples
            .iter()
            .fold(1.0_f32, |peak, (_, y)| peak.max(y.abs()));
        let half = rect.size() / 2.0 - vec2(0.0, 4.0);
        let at = |(x, y): (f32, f32)| rect.center() + vec2(x * half.x, -y / peak * half.y);
        let color = if self.off_reason(n).is_some() {
            sounder_ui::widgets::dim_color(visuals)
        } else {
            visuals.selection.stroke.color
        };
        let points: Vec<Pos2> = samples.iter().copied().map(at).collect();
        painter.add(Shape::line(points, Stroke::new(1.5, color)));
        let level = (self.controller.scope() == Some(self.id))
            .then(|| self.controller.distortion_level((self.id, n)))
            .flatten();
        if let Some(db) = level.filter(|_| self.off_reason(n).is_none()) {
            // The level is after the drive, the axis is before it.
            let reach = sounder_core::level::db_to_gain(db) / transfer.drive;
            let used = samples.into_iter().filter(|(x, _)| x.abs() <= reach);
            let points: Vec<Pos2> = used.map(at).collect();
            painter.add(Shape::line(points, Stroke::new(3.5, color)));
        }
    }

    /// Show the controls of the selected band and of the device.
    fn controls(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let place = BAND[n];
        let id = self.id;
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Device(id, index)),
            action: |index, value| {
                if index == place.kind {
                    self.set_kind(n, Kind::from_value(value))
                } else {
                    Action::DeviceParam(id, index, value)
                }
            },
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let filter = FilterKind::from_value(self.values[place.filter]);
        let reasons = |index: usize| {
            distortion::band_of(index)?;
            self.off_reason(n).or_else(|| {
                let curve = [place.drive, place.shape, place.bias].contains(&index);
                let tone = [place.cutoff, place.resonance].contains(&index);
                let gate = [place.gate_amount, place.gate_release].contains(&index);
                let ring = [place.feedback_freq, place.spread].contains(&index);
                if curve && self.kind(n) == Kind::Clean {
                    Some(NO_DRIVE)
                } else if tone && filter == FilterKind::Off {
                    Some(NO_FILTER)
                } else if gate && self.values[place.gate] <= self.infos[place.gate].min {
                    Some(NO_GATE)
                } else if ring && self.values[place.feedback] <= 0.0 {
                    Some(NO_FEEDBACK)
                } else {
                    None
                }
            })
        };
        let salt = self.part_id("knobs", 0);
        let knobs = Knobs::new(self.controller, salt, self.infos, &self.values, &target)
            .with_reasons(&reasons)
            .styled(sounder_ui::knob::KnobStyle::Ring, self.scale);
        let row = |ui: &mut Ui, list: &[(usize, &str)], actions: &mut Vec<Action>| {
            for (index, label) in list {
                let response = knobs.control_labeled(ui, *index, label, actions);
                let hint = if *index == place.shape {
                    Some(shape_hint(self.kind(n)))
                } else {
                    shaping_hint(&place, *index)
                };
                if let Some((response, hint)) = response.zip(hint) {
                    response.hint(hint);
                }
            }
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = KNOB_GAP;
            if self.both {
                row(ui, &page_controls(0, n), actions);
                self.device_mark(ui);
                row(ui, &page_controls(1, n), actions);
            } else {
                row(ui, &page_controls(self.page(ui.ctx()), n), actions);
            }
        });
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = KNOB_GAP;
            let band = [
                (place.level, "Level"),
                (place.pan, "Pan"),
                (place.mix, "Mix"),
            ];
            row(ui, &band, actions);
            ui.vertical(|ui| self.buttons(ui, n, actions));
            self.device_mark(ui);
            let device = [
                (distortion::INPUT, "Input"),
                (distortion::OUTPUT, "Output"),
                (distortion::MIX, "Mix all"),
            ];
            row(ui, &device, actions);
        });
    }

    /// Paint the line between the values of the band and of the device.
    fn device_mark(&self, ui: &mut Ui) {
        let size = vec2(MARK, self.knob_height());
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
        ui.painter().vline(rect.center().x, rect.y_range(), line);
    }

    /// Show the buttons of the selected band in two rows.
    fn buttons(&self, ui: &mut Ui, n: usize, actions: &mut Vec<Action>) {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().interact_size.y = BUTTON.y;
        ui.spacing_mut().button_padding = vec2(4.0, 1.0);
        ui.add_space((self.knob_height() - 2.0 * BUTTON.y - 4.0) / 2.0);
        let state = self.state(n);
        ui.horizontal(|ui| {
            let (text, hint) = if state == STATE_BYPASS {
                ("Bypass", "The band is bypassed: its part of the input goes through. Click to turn it on (Enter)")
            } else {
                ("On", "Turn the band on, or let its part of the input through (Enter)")
            };
            let button = Button::new(text).selected(state == STATE_ON);
            if ui.add_sized(BUTTON, button).hint(hint).clicked() {
                actions.push(self.toggle_on(n));
            }
            let button = Button::new("Mute").selected(state == STATE_MUTE);
            let hint = "Silence the band. The dry sound of \"Mix all\" stays";
            if ui.add_sized(BUTTON, button).hint(hint).clicked() {
                actions.push(self.toggle_mute(n));
            }
        });
        ui.horizontal(|ui| {
            let solo = track_controls::button("Solo", self.is_solo(n), SOLO_COLOR, BUTTON);
            let hint = "Hear only this band. Click again to hear all bands. The solo is not a \
                        part of the project, and an export never has it";
            if ui.add_sized(BUTTON, solo).hint(hint).clicked() {
                actions.push(self.toggle_solo(n));
            }
            let remove = ui
                .add_sized(BUTTON, Button::new("Remove"))
                .hint("Remove the band (Delete). Its neighbor takes its range");
            if remove.clicked() {
                self.remove(ui.ctx(), n, actions);
            }
        });
    }

    /// Do the keys of the selected band: the arrows select a band and move
    /// its level, Page Up and Page Down change the drive, Enter turns it on
    /// or to bypass, Delete removes it.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let (delete, enter, [along, up, drive], fine) = ui.input_mut(|input| {
            let mut count = |key| input.count_and_consume_key(Modifiers::NONE, key) as f32;
            let delete = count(Key::Delete) + count(Key::Backspace);
            let enter = count(Key::Enter);
            let steps = [
                count(Key::ArrowRight) - count(Key::ArrowLeft),
                count(Key::ArrowUp) - count(Key::ArrowDown),
                count(Key::PageUp) - count(Key::PageDown),
            ];
            (delete, enter, steps, input.modifiers.shift)
        });
        if delete > 0.0 {
            self.remove(ui.ctx(), n, actions);
            return;
        }
        if enter > 0.0 {
            actions.push(self.toggle_on(n));
        }
        if along != 0.0 {
            let last = self.count() as f32 - 1.0;
            self.select(ui.ctx(), (n as f32 + along).clamp(0.0, last) as usize);
        }
        if up != 0.0 {
            let level = BAND[n].level;
            let step = if fine { 0.1 } else { 0.5 };
            actions.push(self.set(level, self.values[level] + up * step));
        }
        if drive != 0.0 {
            let step = if fine { 0.1 } else { 1.0 };
            actions.extend(self.turn_drive(n, drive * step));
        }
    }
}

/// Give the controls of a page (see [`PAGES`]) of band `n`: the parameters
/// and their labels.
fn page_controls(page: usize, n: usize) -> Vec<(usize, &'static str)> {
    let place = &BAND[n];
    if page == 0 {
        vec![
            (place.kind, "Type"),
            (place.drive, "Drive"),
            (place.shape, "Shape"),
            (place.bias, "Bias"),
            (place.filter, "Filter"),
            (place.cutoff, "Cutoff"),
            (place.resonance, "Reso"),
        ]
    } else {
        vec![
            (place.gate, "Gate"),
            (place.gate_amount, "Amount"),
            (place.gate_release, "Release"),
            (place.dynamics, "Dynamics"),
            (place.feedback, "Feedback"),
            (place.feedback_freq, "Freq"),
            (place.spread, "Spread"),
            (place.width, "Width"),
        ]
    }
}

/// Tell what a control of the page "Dynamics" does.
fn shaping_hint(place: &distortion::BandParams, index: usize) -> Option<&'static str> {
    let hints = [
        (
            place.gate,
            "Gate: the band opens when the input of the device is louder than this level. \
             -80 dB is off",
        ),
        (
            place.gate_amount,
            "Amount: 100 % silences the parts under the threshold, -100 % the parts above it",
        ),
        (
            place.gate_release,
            "Release: the time in which the gate closes",
        ),
        (
            place.dynamics,
            "Dynamics: to the left Thick (lifts quiet parts), to the right Sharp (louder \
             attacks, shorter tails)",
        ),
        (
            place.feedback,
            "Feedback: a part of the output goes back to the input and rings. It ends 2 s after \
             the input",
        ),
        (
            place.feedback_freq,
            "Freq: the tone at which the feedback rings",
        ),
        (
            place.spread,
            "Spread: 0 % is a mono feedback, 100 % keeps left and right apart, -100 % crosses them",
        ),
        (
            place.width,
            "Width: 0 % is mono, 100 % leaves the image as it is, 200 % is wide",
        ),
    ];
    let hint = hints.into_iter().find(|(own, _)| *own == index);
    hint.map(|(_, hint)| hint)
}

/// Tell what Shape does for a type.
fn shape_hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Clean => NO_DRIVE,
        Kind::Soft => "Shape: the lower half clips earlier (even harmonics)",
        Kind::Tube => "Shape: the offset of the tube (more even harmonics)",
        Kind::Hard => "Shape: the width of the knee. 0 % is a hard clip",
        Kind::Fuzz => "Shape: a dead zone. The end of a note breaks up",
        Kind::Fold => "Shape: from a round fold to a sharp fold",
        Kind::Rectify => "Shape: turns the lower half up. 100 % is one octave higher",
        Kind::Crush => "Shape: fewer steps",
        Kind::Cross => "Shape: the gap around zero (thin and buzzy)",
        Kind::Slew => "Shape: slower changes (dull and soft)",
    }
}
