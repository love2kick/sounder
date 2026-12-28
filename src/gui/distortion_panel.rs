//! The panel of the distortion: the bands on a picture of the sound.
//!
//! The rows: the 4 places for bands with the names of the pages and the switch of the
//! oversampling ([`rate`]), the picture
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

use eframe::egui::{self, Button, Context, Id, Key, Modifiers, RichText, Ui, vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::distortion::{
    self, BAND, BANDS, Kind, STATE_BYPASS, STATE_MUTE, STATE_ON,
};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};

use super::actions::{Action, AnalyzerAction, DeviceAction};
use super::info::Hint;
use super::panel_parts::Parts;
use super::track_controls::SOLO_COLOR;
use super::{knob_link, large_view};
use crate::controller::Controller;

mod areas;
mod band_menu;
mod controls;
mod hints;
mod places;
mod rate;
mod sound_picture;
mod transfer;

use self::controls::page_controls;
use self::places::CHIP;

/// The width of the panel in points.
pub const WIDTH: f32 = 500.0;

/// The lowest and the highest picture in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The width of the transfer curve in the device panel and in the large view.
const CURVE_WIDTHS: (f32, f32) = (110.0, 220.0);

/// The space between the picture and the transfer curve in points.
const GAP: f32 = 6.0;

/// The scale of the knobs in the device panel: two rows fit under the picture.
const KNOB_SCALE: f32 = 0.85;

/// The width in points from which the large view has both pages in one row,
/// with the knobs of the device panel.
const BOTH_WIDTH: f32 = 880.0;

/// The drive in dB for one point of a drag on the transfer curve or with Alt.
const DRIVE_PER_DRAG: f32 = 0.25;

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

/// Show in the status bar which band sounds alone. The solo stays on while
/// the user works in another place: a click on the text ends it.
pub fn solo_status(ui: &mut Ui, controller: &mut Controller) {
    let Some((id, band)) = controller.band_solo() else {
        return;
    };
    super::line_light::separator(ui);
    let device = controller.device_label(id);
    let band = controller.band_name(id, band);
    let text = RichText::new(format!("Solo: {band} of {device}"));
    let button = Button::new(text.color(egui::Color32::BLACK)).fill(SOLO_COLOR);
    let hint = "Only this band sounds. Click to hear all bands. An export never has the solo";
    if ui.add(button).hint(hint).clicked() {
        controller.solo_band(None);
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
        parts: Parts::new(controller, device, large, "distortion rate", ""),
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
    /// The device for the switch of the oversampling.
    parts: Parts<'a>,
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
        self.controller.band_solo() == Some((self.id, n))
    }

    /// Give the action of a click on Solo: this band alone, or all bands again.
    fn toggle_solo(&self, n: usize) -> Action {
        AnalyzerAction::SoloBand((!self.is_solo(n)).then_some((self.id, n))).into()
    }

    /// Ask for the level of the selected band. Only one device has its
    /// spectrum on the window, and it is the one with a live level.
    fn watch(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let band = self.selected(ui.ctx());
        if self.controller.scope() == Some(self.id)
            && self.controller.needs_distortion_watch((self.id, band))
        {
            actions.push(AnalyzerAction::WatchBand(self.id, band).into());
        }
    }

    /// Give an action that changes the device in an undo step of its own.
    fn edit(&self, label: &'static str, changes: Vec<(usize, f32)>) -> Action {
        Action::Device(DeviceAction::Edit(self.id, label, changes))
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        DeviceAction::Param(self.id, index, self.infos[index].clamp(value)).into()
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
        actions.push(DeviceAction::SplitBand(self.id, hz).into());
    }

    /// Remove a band and select its neighbor.
    fn remove(&self, ctx: &Context, n: usize, actions: &mut Vec<Action>) {
        if self.count() > 1 {
            self.select(ctx, n.saturating_sub(1));
        }
        actions.push(DeviceAction::RemoveBand(self.id, n).into());
    }

    /// Tell why all controls of a band are dim, or `None`.
    fn off_reason(&self, n: usize) -> Option<&'static str> {
        match self.state(n) {
            STATE_BYPASS => Some(BYPASSED),
            STATE_MUTE => Some(MUTED),
            _ => None,
        }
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
