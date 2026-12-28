//! The panel of the vocoder: the card with the modulator and the carrier ([`sources`]), the
//! picture of the bands ([`bands`]) and the knobs.
//!
//! The levels come from the engine ([`sounder_dsp::BankLevels`]), the places and the gains of the
//! bands from the rules of the device ([`Bands`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Ui, vec2};
use sounder_dsp::effects::vocoder::{
    ATTACK, BANDS, CONSONANT_FREQ, CONSONANT_TYPE, CONSONANTS, FIRST_GAIN, FORMANT, FREEZE, GAIN,
    GAIN_POINTS, GATE, HIGH, LOW, MIX, RELEASE, SPREAD, WIDTH as BAND_WIDTH, band_count,
    band_gains_db, band_hz, points_of_band,
};
use sounder_dsp::{BankLevels, SoundParts};
use sounder_model::DeviceModel;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, panel_width};
use super::panel_window::DevicePanel;
use super::{history_picture, panel_window, picture};
use crate::controller::Controller;

mod bands;
mod sources;

/// The width of the panel in points.
const WIDTH: f32 = 750.0;

/// The width of the card with the modulator and the carrier in points.
const CARD: f32 = 190.0;

/// The space between the card and the picture in points.
const GAP: f32 = 6.0;

/// The height of the buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The part of the consonants that a click on a type sets while they are off.
const START_CONSONANTS: f32 = 0.5;

/// The time in seconds whose highest levels the picture shows.
const SHOWN_SECONDS: f32 = 0.05;

/// The kinds of consonants with their hints.
const CONSONANT_TYPES: [(&str, &str); 2] = [
    (
        "+Noise",
        "Consonants with noise: s, t and f of the voice add noise to the carrier, so words are \
         clear. Click again to turn it off",
    ),
    (
        "+Voice",
        "Consonants with the voice: s, t and f come from the voice itself. Click again to turn it \
         off",
    ),
];

/// The groups of the knobs.
const KNOBS: [&[(usize, &str)]; 4] = [
    &[
        (LOW, "Low"),
        (HIGH, "High"),
        (BAND_WIDTH, "Width"),
        (FORMANT, "Formant"),
        (SPREAD, "Spread"),
    ],
    &[(CONSONANTS, "Conson."), (CONSONANT_FREQ, "C. freq")],
    &[(GATE, "Gate"), (ATTACK, "Attack"), (RELEASE, "Release")],
    &[(GAIN, "Gain"), (MIX, "Mix")],
];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [1000.0, 460.0], 320.0).quiet();

/// Show the panel of a vocoder. In the large view (`large`) the picture fills the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(controller, device, large, "vocoder panel", "Reset value");
    let now = (controller.level_history(device.id))
        .filter(|history| history.now().is_some())
        .and_then(|history| {
            let recent = history.recent(SHOWN_SECONDS);
            let SoundParts::Bank(bank) = recent.parts else {
                return None;
            };
            Some(Now {
                modulator: recent.level,
                carrier: recent.output,
                bank,
            })
        });
    let panel = Panel {
        bands: Bands::new(&parts.values),
        now,
        parts,
    };
    let height = panel.parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let shown = ui.vertical(|ui| {
        panel.parts.with_knobs(|knobs| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let all = height + BUTTON_HEIGHT + ui.spacing().item_spacing.y;
                panel.sources(ui, knobs, vec2(CARD, all), actions);
                let room = width - CARD - GAP;
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.set_width(room);
                        ui.spacing_mut().item_spacing.x = 3.0;
                        ui.spacing_mut().interact_size.y = BUTTON_HEIGHT;
                        panel.buttons(ui, knobs, actions);
                        panel.parts.large_button(ui);
                    });
                    panel.bands_picture(ui, vec2(room, height), actions);
                });
            });
            ui.horizontal_top(|ui| {
                for (n, list) in KNOBS.iter().enumerate() {
                    if n > 0 {
                        panel.parts.mark(ui);
                    }
                    panel.parts.knobs(ui, knobs, list, knob_hint, actions);
                }
            });
        });
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        history_picture::watch(ui, controller, device.id);
    }
    if panel_window::takes_keys(ui, rect) {
        panel.keys(ui, actions);
    }
}

/// The places and the gains of the bands.
struct Bands {
    count: usize,
    low: f32,
    high: f32,
    /// The factor from the frequency of a band to the one of its carrier band.
    shift: f32,
    /// The points of the curve of the gains in dB.
    points: [f32; GAIN_POINTS],
}

impl Bands {
    fn new(values: &[f32]) -> Self {
        Self {
            count: band_count(values[BANDS]),
            low: values[LOW],
            high: values[HIGH],
            shift: (values[FORMANT] / 12.0).exp2(),
            points: std::array::from_fn(|n| values[FIRST_GAIN + n]),
        }
    }

    /// Give the center of band `n` in Hz.
    fn hz(&self, n: usize) -> f32 {
        band_hz(self.low, self.high, self.count, n)
    }

    /// Give the band that is nearest to a frequency in Hz.
    fn at(&self, hz: f32) -> usize {
        let last = self.count - 1;
        let place = (hz / self.low).ln() / (self.high / self.low).ln() * last as f32;
        (place.round().max(0.0) as usize).min(last)
    }

    /// Give the frequency in the middle of the range in Hz.
    fn middle(&self) -> f32 {
        (self.low * self.high).sqrt()
    }

    fn gains_db(&self) -> [f32; GAIN_POINTS] {
        band_gains_db(&self.points, self.count)
    }

    /// Give the changes of the parameters that set band `n` to `db`.
    fn set(&self, n: usize, db: f32) -> impl Iterator<Item = (usize, f32)> + '_ {
        points_of_band(n, self.count)
            .filter(move |point| self.points[*point] != db)
            .map(move |point| (FIRST_GAIN + point, db))
    }
}

/// The levels of now.
#[derive(Clone, Copy)]
struct Now {
    /// The levels of the whole modulator and of the whole carrier in dB.
    modulator: f32,
    carrier: f32,
    bank: BankLevels,
}

/// The things that the parts need.
struct Panel<'a> {
    parts: Parts<'a>,
    bands: Bands,
    /// The levels of now, while the engine runs the device.
    now: Option<Now>,
}

impl Panel<'_> {
    fn is_on(&self, index: usize) -> bool {
        self.parts.values[index] >= 0.5
    }

    /// Show the number of bands, the kinds of consonants and Freeze.
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        ui.label("Bands");
        for (step, name) in parts.infos[BANDS].steps.iter().enumerate() {
            let to = step as f32;
            let hint = "Number of bands: few sound like a robot, many make words clear. The gains \
                        that you draw keep their form";
            let state = (BANDS, to, parts.values[BANDS] == to);
            let size = vec2(28.0, BUTTON_HEIGHT);
            parts.switch(ui, knobs, (size, name, hint), state, actions);
        }
        ui.add_space(8.0);
        ui.label("Consonants");
        for (step, (name, hint)) in CONSONANT_TYPES.into_iter().enumerate() {
            let to = step as f32;
            let has_some = parts.values[CONSONANTS] > 0.0;
            let is_on = has_some && parts.values[CONSONANT_TYPE] == to;
            let button = eframe::egui::Button::selectable(is_on, name);
            let response = ui.add_sized(vec2(52.0, BUTTON_HEIGHT), button).hint(hint);
            if knobs.attach(ui, &response, CONSONANT_TYPE, actions) && response.clicked() {
                let mut changes = vec![(CONSONANT_TYPE, to)];
                if is_on {
                    changes = vec![(CONSONANTS, 0.0)];
                } else if !has_some {
                    changes.push((CONSONANTS, START_CONSONANTS));
                }
                actions.push(DeviceAction::Edit(parts.id, "Consonants", changes).into());
            }
        }
        ui.add_space(8.0);
        let is_on = self.is_on(FREEZE);
        let hint = "Freeze: the bands stay as they are now, and the carrier plays on through them \
                    (Enter)";
        let state = (FREEZE, if is_on { 0.0 } else { 1.0 }, is_on);
        let size = vec2(52.0, BUTTON_HEIGHT);
        parts.switch(ui, knobs, (size, "Freeze", hint), state, actions);
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let gains: Vec<usize> = (FIRST_GAIN..FIRST_GAIN + GAIN_POINTS).collect();
        for (name, list) in [
            ("Reset band gains", &gains[..]),
            ("Reset range and width", &[LOW, HIGH, BAND_WIDTH]),
            ("Reset formant and spread", &[FORMANT, SPREAD]),
            (
                "Reset consonants",
                &[CONSONANTS, CONSONANT_TYPE, CONSONANT_FREQ],
            ),
        ] {
            menu_item(ui, name, self.parts.reset(name, list), actions);
        }
    }

    /// Do the keys of the panel: Left and Right move the formants, Up and Down change the gain,
    /// Page Up and Page Down the width, Enter turns Freeze on and off.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let parts = &self.parts;
        if keys.enter {
            let to = if self.is_on(FREEZE) { 0.0 } else { 1.0 };
            actions.push(DeviceAction::Edit(parts.id, "Freeze", vec![(FREEZE, to)]).into());
        }
        let (step, width) = if keys.fine { (0.1, 0.01) } else { (1.0, 0.05) };
        for (index, change) in [
            (FORMANT, along * step),
            (GAIN, up * step),
            (BAND_WIDTH, page * width),
        ] {
            if change != 0.0 {
                actions.push(parts.set(index, parts.values[index] + change));
            }
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Low" => "Low: the frequency of the lowest band",
        "High" => "High: the frequency of the highest band",
        "Width" => {
            "Width of the bands: narrow bands ring, wide bands are soft (wheel on the picture)"
        }
        "Formant" => {
            "Formant: moves the bands of the carrier up (a smaller voice) or down (a larger voice). \
             The notes stay"
        }
        "Spread" => "Spread: each second band goes to the left, the others to the right",
        "Conson." => "Consonants: how loud s, t and f come through",
        "C. freq" => "Consonant frequency: a sound with much power over it is a consonant",
        "Gate" => "Gate: a quieter modulator does not open the bands. The lowest value is off",
        "Attack" => "Attack: the time in which a band opens",
        "Release" => "Release: the time in which a band closes",
        "Gain" => "Gain of the vocoder sound",
        _ => "Mix: the input at 0 %, the vocoder at 100 %. Between them you hear both",
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::effects::vocoder::PARAMS;
    use sounder_dsp::param::defaults;

    use super::*;

    #[test]
    fn a_frequency_finds_its_band() {
        for step in 0..4 {
            let mut values = defaults(&PARAMS);
            values[BANDS] = step as f32;
            let bands = Bands::new(&values);
            for n in 0..bands.count {
                assert_eq!(bands.at(bands.hz(n)), n);
            }
            assert_eq!((bands.at(20.0), bands.at(20_000.0)), (0, bands.count - 1));
        }
    }

    #[test]
    fn a_new_gain_changes_only_the_points_of_its_band() {
        let mut values = defaults(&PARAMS);
        values[BANDS] = 0.0;
        let changes: Vec<_> = Bands::new(&values).set(2, -6.0).collect();
        assert!(changes.len() > 1);
        for (index, value) in changes {
            values[index] = value;
        }
        let bands = Bands::new(&values);
        assert_eq!(bands.gains_db()[..4], [0.0, 0.0, -6.0, 0.0]);
        assert_eq!(bands.set(2, -6.0).count(), 0);
    }
}
