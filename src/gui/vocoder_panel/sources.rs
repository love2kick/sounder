//! The card of the vocoder that tells what the modulator and the carrier are, how loud they are,
//! and in plain words what is missing.

use eframe::egui::{
    Align, Button, Color32, Layout, Popup, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2,
};
use sounder_dsp::effects::vocoder::CARRIER;
use sounder_model::{ChannelTarget, Tap};

use super::{BUTTON_HEIGHT, Panel};
use crate::gui::actions::Action;
use crate::gui::devices::channel_name;
use crate::gui::info::Hint;
use crate::gui::panel_parts::PanelKnobs;
use crate::gui::theme::Palette;
use crate::gui::{label_font, menus, small_font};

/// The height of a level bar in points.
const BAR: f32 = 4.0;

/// The space between two rows of the card in points.
const ROW_GAP: f32 = 3.0;

/// The level in dB at the left end of a bar. 0 dB is at the right end.
const FLOOR_DB: f32 = -60.0;

/// The level in dB under which a sound counts as silent.
const SILENT_DB: f32 = -60.0;

/// The time in seconds without a sound after which the card says so.
const SILENT_SECONDS: f32 = 1.0;

/// The kinds of carriers with their hints.
const CARRIERS: [(&str, &str); 3] = [
    (
        "Side-chain",
        "The carrier is the sound of another track, for example a synth. Choose the track below",
    ),
    (
        "Noise",
        "The carrier is noise: a whisper. It needs no other track",
    ),
    (
        "Pitch",
        "The carrier is a saw at the pitch of the modulator: a voice keeps its melody. It needs no \
         other track",
    ),
];

/// What the card tells in its last lines.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    /// Something is missing: the vocoder makes no sound.
    Missing(String),
    /// A tip, or how it works.
    Tip(String),
}

/// The things that the status depends on.
struct State<'a> {
    is_off: bool,
    /// The step of the carrier.
    carrier: usize,
    /// The name of the source track of the side-chain.
    source: Option<&'a str>,
    /// Tells if the source is muted at the point that the side-chain takes.
    is_muted: bool,
    /// The highest levels of the modulator and of the carrier in the last time in dB, while the
    /// engine runs.
    levels: Option<[f32; 2]>,
}

impl State<'_> {
    fn status(&self) -> Status {
        let missing = |text: &str| Status::Missing(text.to_owned());
        let tip = |text: &str| Status::Tip(text.to_owned());
        if self.is_off {
            return tip("The device is off.");
        }
        if self.carrier == 0 {
            let Some(name) = self.source else {
                return missing("No carrier: you hear nothing. Choose the track of a synth above.");
            };
            if self.is_muted {
                return Status::Missing(format!(
                    "{name} is muted. Choose its point Post FX above: then only the vocoder plays it."
                ));
            }
        }
        let is_silent = |level: f32| level < SILENT_DB;
        match (self.levels, self.source) {
            (None, _) => tip("The modulator shapes the carrier: play both at the same time."),
            (Some([modulator, _]), _) if is_silent(modulator) => {
                tip("The modulator is silent. Play a voice or drums on this track.")
            }
            (Some([_, carrier]), Some(name)) if self.carrier == 0 && is_silent(carrier) => {
                Status::Missing(format!("The carrier is silent. Play notes on {name}."))
            }
            _ => tip("The modulator opens the bands of the carrier."),
        }
    }
}

impl Panel<'_> {
    /// Show the card with the modulator, the carrier and the status.
    pub(super) fn sources(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        size: Vec2,
        actions: &mut Vec<Action>,
    ) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let layout = Layout::top_down(Align::Min);
        let mut card = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
        card.shrink_clip_rect(rect);
        let ui = &mut card;
        ui.spacing_mut().item_spacing = vec2(3.0, ROW_GAP);
        ui.spacing_mut().interact_size.y = BUTTON_HEIGHT;
        let (controller, device) = (self.parts.controller, self.parts.device);
        let project = controller.project();
        let target = (project.device_channel(device.id)).unwrap_or(ChannelTarget::Master);
        let own = channel_name(project, target);
        let response = level_row(
            ui,
            &format!("Modulator: {own}"),
            self.now.map(|now| now.modulator),
        );
        response.hint_with(|| {
            format!(
                "The modulator is the sound of {own} at this place in the chain: a voice or drums. \
                 Its level in each band opens the same band of the carrier. Bar: its level"
            )
        });
        let carrier = self.parts.values[CARRIER].round() as usize;
        let response = level_row(
            ui,
            "Carrier: the sound that you hear",
            self.now.map(|now| now.carrier),
        );
        response.hint(
            "The carrier is the sound that you hear: it gets the words of the modulator. Bar: its \
             level",
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = 3.0;
            let widths = [size.x - 2.0 * 53.0, 50.0, 50.0];
            for (step, ((name, hint), width)) in CARRIERS.into_iter().zip(widths).enumerate() {
                let state = (CARRIER, step as f32, carrier == step);
                let size = vec2(width, BUTTON_HEIGHT);
                (self.parts).switch(ui, knobs, (size, name, hint), state, actions);
            }
        });
        let side = device.sidechain;
        let source = side.and_then(|side| project.track(side.track));
        let name = source.map(|track| format!("{} {}", track.id, track.name));
        ui.add_enabled_ui(carrier == 0, |ui| {
            let text = match (&name, side) {
                (Some(name), Some(side)) => format!("{name} · {}", side.tap.label()),
                _ => "Choose a track…".to_owned(),
            };
            let button = Button::new(text).truncate();
            let button = ui
                .add_sized(vec2(size.x, BUTTON_HEIGHT), button)
                .hint(
                    "The track of the carrier and the point where the vocoder takes its sound. \
                     With Post FX you can mute the track: then only the vocoder plays it",
                )
                .why("Noise and Pitch make the carrier in the device: they need no track");
            Popup::menu(&button)
                .show(|ui| menus::sidechain_items(ui, controller, target, device, actions));
        });
        let state = State {
            is_off: device.bypass,
            carrier,
            source: name.as_deref(),
            is_muted: side.is_some_and(|side| side.tap == Tap::PostMixer)
                && source.is_some_and(|track| track.channel.mute),
            levels: self.now.and_then(|_| {
                let history = controller.level_history(device.id)?;
                let recent = history.recent(SILENT_SECONDS);
                Some([recent.level, recent.output])
            }),
        };
        let (text, color) = match state.status() {
            Status::Missing(text) => (text, Palette::of_ui(ui).warning),
            Status::Tip(text) => (text, ui.visuals().text_color()),
        };
        paint_status(ui, rect, &text, color);
    }
}

/// Paint a text in the rest of the card. The hint has the full text.
fn paint_status(ui: &mut Ui, card: Rect, text: &str, color: Color32) {
    let top = ui.cursor().top();
    let rest = Rect::from_min_max(pos2(card.left(), top), card.max);
    let response = ui.allocate_rect(rest, Sense::hover());
    let font = small_font(ui.style());
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, color, rest.width());
    ui.painter_at(rest).galley(rest.min, galley, color);
    let label = text.to_owned();
    response
        .widget_info(|| eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Label, true, &label));
    response.hint(text);
}

/// Show a name with the bar of a level in dB under it.
fn level_row(ui: &mut Ui, name: &str, level: Option<f32>) -> eframe::egui::Response {
    let font = label_font(ui.style());
    let height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let size = vec2(ui.available_width(), height + BAR + 1.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.text(
        rect.min,
        eframe::egui::Align2::LEFT_TOP,
        name,
        font,
        visuals.strong_text_color(),
    );
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - BAR), rect.max);
    painter.rect_filled(bar, 1.0, visuals.extreme_bg_color);
    let part = level.map_or(0.0, |db| (1.0 - db / FLOOR_DB).clamp(0.0, 1.0));
    let level = Rect::from_min_size(bar.min, vec2(bar.width() * part, BAR));
    painter.rect_filled(level, 1.0, visuals.selection.stroke.color);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_tells_what_is_missing() {
        let state = |carrier, source, is_muted, levels| State {
            is_off: false,
            carrier,
            source,
            is_muted,
            levels,
        };
        let name = Some("2 Synth");
        for (state, is_missing, part) in [
            (state(0, None, false, None), true, "No carrier"),
            (state(0, name, true, None), true, "2 Synth is muted"),
            (state(0, name, false, None), false, "play both"),
            (
                state(0, name, false, Some([-90.0, -10.0])),
                false,
                "modulator is silent",
            ),
            (
                state(0, name, false, Some([-10.0, -90.0])),
                true,
                "Play notes on 2 Synth",
            ),
            (
                state(0, name, false, Some([-10.0, -10.0])),
                false,
                "opens the bands",
            ),
            // The own carriers need no track.
            (state(1, None, false, None), false, "play both"),
            (
                state(2, None, false, Some([-10.0, -90.0])),
                false,
                "opens the bands",
            ),
        ] {
            let status = state.status();
            let (Status::Missing(text) | Status::Tip(text)) = &status;
            assert!(text.contains(part), "{text}");
            assert_eq!(matches!(status, Status::Missing(_)), is_missing, "{text}");
        }
    }
}
