//! The line of the gate that tells in plain words why it is closed, with the level that its
//! detector hears next to the threshold, and the button that sets the threshold from this level.

use eframe::egui::{self, Button, Role, Sense, Ui, Vec2, WidgetInfo, vec2};
use sounder_dsp::effects::gate;
use sounder_engine::{GateState, TracePoint};

use super::{Panel, SWITCH, WIDE_SWITCH};
use crate::controller::level_history::HISTORY_SECONDS;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::label_font;
use crate::gui::theme::Palette;

/// The time in seconds whose levels the line tells: a kick comes back in this time.
const HEARD_SECONDS: f32 = 3.0;

/// The level in dB under which a sound counts as silent.
const SILENT_DB: f32 = -80.0;

/// The level in dB under which a filtered sound counts as nothing.
const NOTHING_DB: f32 = -60.0;

/// The distance in dB from the loudest level to the threshold that "Set threshold" makes: soft
/// hits open the gate too, and the bleed of other drums is mostly quieter.
const UNDER_PEAK: f32 = 8.0;

/// What the line tells.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    /// The reason why the gate stays closed.
    Closed(String),
    /// What the gate hears, or what to do to see it.
    Tip(String),
}

/// The things that the line depends on.
struct State<'a> {
    is_off: bool,
    threshold: f32,
    /// The part of the sound that the detector hears, for example "under 200 Hz", or `None`
    /// without a filter.
    band: Option<String>,
    /// The name of the track of the side-chain.
    source: Option<&'a str>,
    /// The levels of the last seconds, while the engine runs.
    heard: Option<TracePoint>,
}

impl State<'_> {
    fn status(&self) -> Status {
        let tip = |text: &str| Status::Tip(text.to_owned());
        if self.is_off {
            return tip("The device is off.");
        }
        let Some(heard) = self.heard else {
            return tip("Play the song: here you see what the gate hears.");
        };
        let (level, threshold) = (heard.level, self.threshold);
        let opens = format!("The gate opens at {threshold:.1} dB.");
        let band = self.band.as_deref();
        if heard.gate != GateState::Closed {
            let band = band.map_or(String::new(), |band| format!(" {band}"));
            return Status::Tip(format!("It hears up to {level:.1} dB{band}. {opens}"));
        }
        if heard.output < SILENT_DB {
            return match self.source {
                Some(name) => Status::Closed(format!("Closed: the side-chain {name} is silent.")),
                None => tip("No sound comes in. Play this track."),
            };
        }
        Status::Closed(match band {
            Some(band) if level < NOTHING_DB => {
                format!("Closed: nothing {band} in this sound. Move the SC cuts.")
            }
            Some(band) => format!("Closed: only {level:.1} dB {band}. {opens}"),
            None => format!("Closed: the sound has only {level:.1} dB. {opens}"),
        })
    }
}

/// Give the threshold for a sound whose loudest level is `level` dB, or `None` for silence.
fn threshold_for(level: f32) -> Option<f32> {
    (level >= SILENT_DB).then(|| (level - UNDER_PEAK).round())
}

impl Panel<'_> {
    /// Give the height of the line with the space under it in points.
    pub(super) fn status_height(ui: &Ui) -> f32 {
        let font = label_font(ui.style());
        ui.fonts_mut(|fonts| fonts.row_height(&font)) + ui.spacing().item_spacing.y
    }

    /// Give the part of the sound that the side-chain filter of the gate leaves.
    fn band(&self) -> Option<String> {
        let is_on = |index: usize| self.parts.values[index] != self.parts.infos[index].default;
        let [low, high] = [gate::LOW_CUT, gate::HIGH_CUT].map(|index| self.parts.text(index));
        match (is_on(gate::LOW_CUT), is_on(gate::HIGH_CUT)) {
            (false, false) => None,
            (true, false) => Some(format!("over {low}")),
            (false, true) => Some(format!("under {high}")),
            (true, true) => Some(format!("from {low} to {high}")),
        }
    }

    /// Show the line. Its place does not depend on the text.
    pub(super) fn gate_status(&self, ui: &mut Ui, width: f32) {
        let (controller, device) = (self.parts.controller, self.parts.device);
        let source = (device.sidechain).and_then(|side| controller.project().track(side.track));
        let source = source.map(|track| format!("{} {}", track.id, track.name));
        let history = controller.level_history(self.parts.id);
        let state = State {
            is_off: device.bypass,
            threshold: self.parts.values[gate::THRESHOLD],
            band: self.band(),
            source: source.as_deref(),
            heard: (history.filter(|history| history.now().is_some()))
                .map(|history| history.recent(HEARD_SECONDS)),
        };
        let (text, color) = match state.status() {
            Status::Closed(text) => (text, Palette::of_ui(ui).warning),
            Status::Tip(text) => (text, ui.visuals().text_color()),
        };
        let height = Self::status_height(ui) - ui.spacing().item_spacing.y;
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let font = label_font(ui.style());
        let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        ui.painter_at(rect).galley(rect.min, galley, color);
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
        response.hint(text);
    }

    /// Show the button that puts the threshold under the loudest sound of the history.
    pub(super) fn set_threshold_button(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let history = self.parts.controller.level_history(self.parts.id);
        let heard = history.map(|history| history.recent(HISTORY_SECONDS).level);
        let to = heard.and_then(threshold_for);
        let size = Vec2::new(WIDE_SWITCH.x, SWITCH.y);
        ui.add_enabled_ui(to.is_some(), |ui| {
            let button = ui
                .add_sized(size, Button::new("Set threshold"))
                .hint(
                    "Put the threshold 8 dB under the loudest sound that the detector heard in \
                     the last 5 seconds",
                )
                .why("The detector heard nothing. Play the song first");
            let index = gate::THRESHOLD;
            if let Some(to) = to.map(|to| self.parts.infos[index].clamp(to))
                && button.clicked()
                && to != self.parts.values[index]
            {
                let change = vec![(index, to)];
                actions.push(DeviceAction::Edit(self.parts.id, "Set threshold", change).into());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_tells_why_the_gate_is_closed() {
        let point = |level, output, gate| {
            Some(TracePoint {
                level,
                output,
                gate,
                ..TracePoint::SILENCE
            })
        };
        let (closed, open) = (GateState::Closed, GateState::Open);
        for (is_off, has_band, source, heard, is_closed, wanted) in [
            (true, true, None, None, false, "The device is off."),
            (false, true, None, None, false, "Play the song"),
            (
                false,
                true,
                None,
                point(-8.0, -3.0, open),
                false,
                "It hears up to -8.0 dB under 200 Hz. The gate opens at -20.0 dB.",
            ),
            (
                false,
                false,
                None,
                point(-20.4, -20.4, GateState::Hold),
                false,
                "It hears up to -20.4 dB. The gate opens",
            ),
            (
                false,
                true,
                None,
                point(-31.2, -6.0, closed),
                true,
                "Closed: only -31.2 dB under 200 Hz. The gate opens at -20.0 dB.",
            ),
            (
                false,
                true,
                None,
                point(-70.0, -6.0, closed),
                true,
                "Closed: nothing under 200 Hz in this sound.",
            ),
            (
                false,
                false,
                None,
                point(-31.2, -31.2, closed),
                true,
                "Closed: the sound has only -31.2 dB. The gate opens at -20.0 dB.",
            ),
            (
                false,
                true,
                None,
                point(-120.0, -120.0, closed),
                false,
                "No sound comes in.",
            ),
            (
                false,
                true,
                Some("2 Drums"),
                point(-120.0, -120.0, closed),
                true,
                "Closed: the side-chain 2 Drums is silent.",
            ),
        ] {
            let state = State {
                is_off,
                threshold: -20.0,
                band: has_band.then(|| "under 200 Hz".to_owned()),
                source,
                heard,
            };
            let status = state.status();
            let (Status::Closed(text) | Status::Tip(text)) = &status;
            assert!(text.starts_with(wanted), "{text}");
            assert_eq!(matches!(status, Status::Closed(_)), is_closed, "{text}");
        }
    }

    #[test]
    fn the_threshold_goes_under_the_loudest_sound() {
        assert_eq!(threshold_for(-5.9), Some(-14.0));
        assert_eq!(threshold_for(-90.0), None);
    }
}
