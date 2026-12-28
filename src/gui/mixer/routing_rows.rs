//! The routing rows of the mixer strips: the output, the monitor, the MIDI or
//! audio input, the track delay, the crossfader side and the CPU load. One
//! switch in the tab bar shows them in all strips. While they are closed,
//! [`changes`] tells what a mark at the strip must name.

use std::time::Instant;

use eframe::egui::{
    Button, DragValue, Id, Layout, Rect, RichText, Slider, TextStyle, Ui, pos2, vec2,
};
use sounder_model::{
    AutomationOwner, AutomationTarget, ChannelTarget, Crossfade, MAX_TRACK_DELAY_MS, Project,
    TrackModel,
};
use sounder_ui::cell;

use super::super::menus;
use super::Context;
use super::strip::{Channel, Kind, part};
use crate::controller::{LearnTarget, percent};
use crate::gui::actions::{Action, MixerAction, RoutingAction};
use crate::gui::clip_editor::drag_field;
use crate::gui::info::Hint;
use crate::gui::routing::{self, PortNames};
use crate::gui::track_controls::learn_menu;

/// The height of one row in points.
const ROW: f32 = 20.0;

/// The rows: output, monitor, input, delay, crossfader side with the CPU load.
const ROWS: usize = 5;

/// The height of all rows in points.
pub(super) const HEIGHT: f32 = ROW * ROWS as f32;

/// The width of the button of a crossfader side in points.
const SIDE_WIDTH: f32 = 17.0;

/// Give a text for each routing setting of `channel` that is not the default,
/// without the settings that the strip shows: the group has its band.
pub(super) fn changes(context: &Context<'_>, channel: &Channel<'_>) -> Vec<String> {
    let project = context.project;
    let name = |id| {
        project
            .track(id)
            .map_or_else(|| format!("track {id}"), |t| t.name.clone())
    };
    let mut texts: Vec<String> = Vec::new();
    match channel.kind {
        Kind::Track(track) => texts.extend(track_changes(project, track)),
        Kind::Return(_) => {}
        Kind::Master => {
            if context.controller.crossfader() != 0.0 {
                texts.push("Crossfader: not in the center".to_owned());
            }
        }
    }
    for sidechain in sounder_model::rack::sidechains(channel.devices) {
        texts.push(format!("Side-chain from {}", name(sidechain.track)));
    }
    texts
}

/// Give the texts of [`changes`] for the settings of a track.
fn track_changes(project: &Project, track: &TrackModel) -> Vec<String> {
    let name = |id| {
        project
            .track(id)
            .map_or_else(|| format!("track {id}"), |t| t.name.clone())
    };
    let routing = &track.routing;
    let mut texts = Vec::new();
    if let Some(output) = routing.output
        && !project.track(output).is_some_and(|t| t.routing.group)
    {
        texts.push(format!("Output: {}", name(output)));
    }
    if let Some(input) = routing.audio_input {
        let source = name(input.track);
        texts.push(format!("Audio input: {source} ({})", input.tap.label()));
    }
    if routing.resample {
        texts.push("Audio input: the master output".to_owned());
    }
    if routing.external != sounder_model::ExternalInput::default() {
        texts.push(format!("Input channels: {}", routing.external.name()));
    }
    if track.monitor != sounder_model::Monitor::default() {
        texts.push(format!("Monitor: {:?}", track.monitor));
    }
    if track.midi_input != sounder_model::MidiInputRoute::default() || track.midi_output.is_some() {
        texts.push(format!("MIDI {}", routing::summary(track)));
    }
    if routing.delay_ms != 0.0 {
        texts.push(format!("Track delay: {:.1} ms", routing.delay_ms));
    }
    if routing.crossfade != Crossfade::None {
        texts.push(format!("Crossfader side {}", routing.crossfade.label()));
    }
    texts
}

/// Show the routing rows of `channel` in `rect`.
pub(super) fn show(
    ui: &mut Ui,
    context: &Context<'_>,
    channel: &Channel<'_>,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let row = |index: usize| {
        let top = rect.top() + index as f32 * ROW;
        Rect::from_x_y_ranges(rect.x_range(), top..=top + ROW - 2.0)
    };
    match channel.kind {
        Kind::Track(track) => track_rows(ui, context, track, row, actions),
        Kind::Return(_) => {}
        Kind::Master => crossfader(ui, context, row(0), actions),
    }
}

/// Show the rows of a track. `row` gives the rectangle of a row.
fn track_rows(
    ui: &mut Ui,
    context: &Context<'_>,
    track: &TrackModel,
    row: impl Fn(usize) -> Rect,
    actions: &mut Vec<Action>,
) {
    let controller = context.controller;
    let target = ChannelTarget::Track(track.id);
    let name = |id| context.project.track(id).map_or("?", |t| t.name.as_str());
    let small = |text: String| RichText::new(text).small();

    part(ui, (target, "output"), row(0), |ui| {
        let output = track.routing.output.map_or("Master", name);
        menu(ui, small(format!("→ {output}")), |ui| {
            menus::output_items(ui, controller, track, actions);
        })
        .hint("The output of the track. Click to change it");
    });
    if !track.routing.group {
        part(ui, (target, "monitor"), row(1), |ui| {
            let width = ui.max_rect().width();
            routing::monitor_buttons(ui, track, Some(width), actions);
        });
        part(ui, (target, "input"), row(2), |ui| {
            if track.is_midi() {
                menu(ui, small(routing::summary(track)), |ui| {
                    let ports = context.ports.get_or_init(|| PortNames::of(controller));
                    routing::routes(ui, track, ports, 180.0, actions);
                    menus::audio_input_items(ui, controller, track, actions);
                })
                .hint_with(|| {
                    format!(
                        "The MIDI input and the MIDI output. Click to change them. {}",
                        routing::summary(track)
                    )
                });
            } else {
                let source = match track.routing.audio_input {
                    _ if track.routing.resample => "Master",
                    Some(input) => name(input.track),
                    None => &track.routing.external.name(),
                };
                menu(ui, small(format!("← {source}")), |ui| {
                    menus::audio_input_items(ui, controller, track, actions);
                })
                .hint("The audio input: channels of the audio device, or another track");
            }
        });
    }
    part(ui, (target, "delay"), row(3), |ui| {
        ui.style_mut().override_text_style = Some(TextStyle::Small);
        let layout = Layout::centered_and_justified(ui.layout().main_dir());
        let field =
            ui.allocate_ui_with_layout(ui.max_rect().size(), layout, |ui| delay_field(ui, track));
        if let Some(delay) = field.inner {
            actions.push(Action::Routing(RoutingAction::Delay(track.id, delay)));
        }
    });
    part(ui, (target, "side"), row(4), |ui| {
        let height = ui.max_rect().height();
        for side in [Crossfade::A, Crossfade::B] {
            let on = track.routing.crossfade == side;
            let button = Button::new(side.label()).selected(on);
            if ui
                .add_sized([SIDE_WIDTH, height], button)
                .hint("Put the track on this side of the crossfader")
                .clicked()
            {
                let new = if on { Crossfade::None } else { side };
                actions.push(Action::Routing(RoutingAction::Crossfade(track.id, new)));
            }
        }
        cpu(ui, context, track);
    });
}

/// Show the field of the track delay. Give the new delay in milliseconds at the end of a drag or
/// of the typing: a step of the drag does not build the render graph again.
fn delay_field(ui: &mut Ui, track: &TrackModel) -> Option<f32> {
    let id = Id::unique(("mixer track delay", track.id));
    let limit = f64::from(MAX_TRACK_DELAY_MS);
    let (response, delay) = drag_field(ui, id, track.routing.delay_ms.into(), |delay| {
        DragValue::new(delay)
            .range(-limit..=limit)
            .speed(0.1)
            .fixed_decimals(1)
            .suffix(" ms")
    });
    response.hint("Track delay: a positive value plays later, a negative value earlier");
    delay.map(|delay| delay as f32)
}

/// Show the CPU load of a track in the rest of the row, in the warning color for a heavy track.
fn cpu(ui: &mut Ui, context: &Context<'_>, track: &TrackModel) {
    let load = context.load.track(track.id);
    let heavy = context.load.is_heavy(track.id, Instant::now());
    let color = if heavy {
        context.palette.warning
    } else {
        context.palette.text
    };
    let rect = ui.available_rect_before_wrap();
    let look = (crate::gui::small_mono(ui.style()), color);
    let text = format!("{:.0}%", (load * 100.0).max(0.0));
    super::bars::cut_text(ui, rect, &text, look, eframe::egui::Align2::RIGHT_CENTER);
    let id = eframe::egui::Id::unique(("mixer cpu", track.id));
    ui.interact(rect, id, eframe::egui::Sense::hover())
        .hint_with(|| cpu_hint(load));
}

/// Give the hint of the CPU load of a track.
pub(super) fn cpu_hint(load: f32) -> String {
    format!(
        "CPU {}: the processing time of the track as a part of the audio time. A heavy track: \
         Freeze it in the track menu (right-click)",
        percent(load)
    )
}

/// Show a button with `text` as wide as the row that opens a menu.
fn menu(ui: &mut Ui, text: RichText, contents: impl FnOnce(&mut Ui)) -> eframe::egui::Response {
    let size = ui.max_rect().size();
    let button = Button::new(text).truncate().min_size(size);
    super::open_menu(button).ui(ui, contents).0
}

/// Show the crossfader of the master in `rect`.
fn crossfader(ui: &mut Ui, context: &Context<'_>, rect: Rect, actions: &mut Vec<Action>) {
    let controller = context.controller;
    let automated =
        controller.automated_value(AutomationOwner::Master, AutomationTarget::Crossfader);
    let mut position = automated.unwrap_or_else(|| controller.crossfader());
    let look = (crate::gui::label_font(ui.style()), context.palette.text);
    let edge = 10.0;
    let a = rect.with_max_x(rect.left() + edge);
    let b = rect.with_min_x(rect.right() - edge);
    let center = eframe::egui::Align2::CENTER_CENTER;
    super::bars::cut_text(ui, a, "A", look.clone(), center);
    super::bars::cut_text(ui, b, "B", look, center);
    let middle = Rect::from_min_max(pos2(a.right(), rect.top()), pos2(b.left(), rect.bottom()));
    part(ui, "crossfader", middle.shrink2(vec2(2.0, 0.0)), |ui| {
        ui.spacing_mut().slider_width = ui.max_rect().width();
        let slider = Slider::new(&mut position, -1.0..=1.0).show_value(false);
        let response = ui.add(slider);
        // The slider of egui takes drags only.
        let response = response
            .union(response.interact(eframe::egui::Sense::click()))
            .hint(if automated.is_some() {
                "The crossfader. Automation moves it now"
            } else {
                "The crossfader. Double-click for the center. Right-click for MIDI learn"
            });
        if response.double_clicked() {
            actions.push(Action::Routing(RoutingAction::Crossfader(0.0)));
        } else if response.changed() {
            actions.push(Action::Routing(RoutingAction::Crossfader(position)));
        }
        let learn = LearnTarget::Crossfader;
        crate::gui::knob_link::mark(ui, response.rect, learn);
        learn_menu(&response, controller, learn, actions);
    });
}

/// Show the volume of the cue output in `rect` (see Settings → Audio → Cue output).
pub(super) fn cue_volume(
    ui: &mut Ui,
    context: &Context<'_>,
    rect: Rect,
    mut db: f32,
    actions: &mut Vec<Action>,
) {
    part(ui, "cue", rect, |ui| {
        let drag = DragValue::new(&mut db)
            .range(-60.0..=12.0)
            .speed(0.2)
            .fixed_decimals(1)
            .prefix("Cue ");
        ui.style_mut().override_text_style = Some(eframe::egui::TextStyle::Small);
        // `Cue -60.0`.
        let response = cell::drag_box(ui, drag, 9).hint(if context.controller.cue_active() {
            "The volume of the cue output in dB: the browser preview on the outputs 3 and 4"
        } else {
            "The volume of the cue output in dB. The output device has fewer than 4 channels: \
             the preview plays in the master"
        });
        if response.changed() {
            actions.push(MixerAction::CueVolume(db).into());
        }
    });
}

#[cfg(test)]
mod tests {
    use sounder_model::{AudioInput, ExternalInput, MidiInputRoute, MidiOutputRoute, Monitor, Tap};

    use super::*;

    /// Each saved routing setting has its text: the mark at a strip hides nothing.
    #[test]
    fn each_changed_routing_setting_has_a_text() {
        let mut project = Project::new();
        let [id, other, group] = ["Lead", "Bus", "Drums"].map(|name| project.add_track(name));
        project.track_mut(group).unwrap().routing.group = true;
        let texts = |project: &Project| track_changes(project, project.track(id).unwrap());
        assert!(texts(&project).is_empty());
        // The band shows the group of a track.
        project.track_mut(id).unwrap().routing.output = Some(group);
        assert!(texts(&project).is_empty());

        let track = project.track_mut(id).unwrap();
        track.routing.output = Some(other);
        let tap = Tap::ALL[0];
        track.routing.audio_input = Some(AudioInput { track: other, tap });
        track.routing.resample = true;
        track.routing.external = ExternalInput {
            first: 2,
            stereo: true,
        };
        track.routing.delay_ms = -3.0;
        track.routing.crossfade = Crossfade::B;
        track.monitor = Monitor::Off;
        track.midi_input = MidiInputRoute {
            channel: Some(4),
            ..MidiInputRoute::default()
        };
        track.midi_output = Some(MidiOutputRoute::default());
        let shown = texts(&project).join("|");
        for part in [
            "Output: Bus",
            "Audio input: Bus",
            "the master output",
            "Input channels: 3/4",
            "Monitor: Off",
            "Ch. 5",
            "Track delay: -3.0 ms",
            "Crossfader side B",
        ] {
            assert!(shown.contains(part), "{part}: {shown}");
        }
    }
}
