//! The texts of the cells: lengths, states, names and hints.

use eframe::egui::{self, Color32};
use sounder_engine::{LaunchMode, TrackId};
use sounder_model::{ClipRepeat, SceneModel, SlotState};

use super::Cell;
use super::clip_info::{STREAM_WARP_HINT, streams_with_warp};
use super::repeat::repeat_text;
use crate::controller::Controller;
use crate::gui::audio_panel;

/// Give a number of bars for people: "4 bars", "1 bar", "2 beats", "1.5 bars".
/// `beats` is the number of beats in a bar.
pub(super) fn bars_text(bars: f64, beats: u32) -> String {
    let near = |value: f64| (value - value.round()).abs() < 0.02 && value.round() >= 1.0;
    let count = |value: f64, unit: &str| {
        let plural = if value == 1.0 { "" } else { "s" };
        format!("{value} {unit}{plural}")
    };
    let in_beats = bars * f64::from(beats);
    if near(bars) {
        count(bars.round(), "bar")
    } else if bars < 1.0 && near(in_beats) {
        count(in_beats.round(), "beat")
    } else if bars < 0.1 {
        "short".to_owned()
    } else {
        count((bars * 10.0).round() / 10.0, "bar")
    }
}

/// Give the length text of a cell: "4 bars", with the repeats of a shorter loop in its
/// line ("2 bars ×2"), or "2 bars, once" for a clip that does not loop. `line` is the length of
/// the line and `step` the time from one repeat to the next, in bars. The button of the slot
/// shows a number of times.
fn length_text(bars: f64, beats: u32, repeat: ClipRepeat, line: f64, step: Option<f64>) -> String {
    let text = bars_text(bars, beats);
    match repeat {
        ClipRepeat::Once => return format!("{text}, once"),
        ClipRepeat::Times(_) => return text,
        ClipRepeat::Fill | ClipRepeat::Loop => {}
    }
    let repeats = line / step.unwrap_or(bars).max(1e-6);
    if repeats < 1.02 {
        text
    } else if (repeats - repeats.round()).abs() < 0.02 * repeats {
        format!("{text} ×{:.0}", repeats.round())
    } else {
        format!("{text} ×{repeats:.1}")
    }
}

/// The beats in a bar of a line.
fn line_beats(controller: &Controller, scene: usize) -> u32 {
    let own = (controller.project().scenes().get(scene)).and_then(SceneModel::time_signature);
    u32::from(
        own.unwrap_or(controller.settings().time_signature)
            .numerator(),
    )
}

/// Give the length text of the clip in a slot (see [`length_text`]).
pub(super) fn slot_length_text(
    controller: &Controller,
    (track, scene): Cell,
    slot: &sounder_model::SlotModel,
) -> String {
    length_text(
        controller.slot_bars(track, scene).unwrap_or(0.0),
        line_beats(controller, scene),
        slot.repeat(),
        f64::from(controller.line_bars(scene)),
        controller.slot_repeat_step(track, scene),
    )
}

/// The texts of a cell that records or waits for its recording.
pub(super) struct RecordText {
    /// The state: "3…", "◌ in 5 beats", "● bar 2 / 4", "● 3 bars".
    pub state: String,
    /// What a click does.
    pub click: &'static str,
    /// The part of the recording that is over, or `None` without a length.
    pub part: Option<f32>,
}

/// Give the texts of a slot that records or waits for it, or `None` for
/// a slot without a recording.
pub(super) fn record_text(
    controller: &Controller,
    track: TrackId,
    slot_state: SlotState,
) -> Option<RecordText> {
    let lane = controller.lane_status(track);
    match slot_state {
        SlotState::Recording => {
            let (bar, length) = controller.slot_record_bars(track).unwrap_or((1, None));
            let ticks = controller.slot_record_length(track).unwrap_or(0.0);
            let whole = lane.and_then(|lane| lane.record_length);
            Some(RecordText {
                state: match length {
                    Some(length) => format!("● bar {bar} / {length}"),
                    None if bar == 1 => "● 1 bar".to_owned(),
                    None => format!("● {bar} bars"),
                },
                click: "click: end early",
                part: whole.map(|whole| (ticks / whole).clamp(0.0, 1.0) as f32),
            })
        }
        SlotState::Queued => {
            let beats = controller.count_in_beats();
            let left = lane.map_or(0.0, |lane| lane.fires_at - controller.play_position());
            let state = if beats > 0 {
                format!("{beats}…")
            } else if controller.settings().playing && left > 0.0 {
                let left = (left / f64::from(sounder_core::time::TICKS_PER_QUARTER)).ceil();
                format!("◌ in {left} beats")
            } else {
                "◌ waits".to_owned()
            };
            Some(RecordText {
                state,
                click: "click: cancel",
                part: None,
            })
        }
        _ => None,
    }
}

/// Give the hover text of the launch button of a full slot: what a click does.
pub(super) fn launch_hover(mode: LaunchMode, state: SlotState) -> String {
    let click = match (mode, state) {
        (LaunchMode::Toggle, SlotState::Playing) => "Stop the clip at the next grid step.",
        (LaunchMode::Toggle, SlotState::Queued) => "Cancel the launch.",
        (LaunchMode::Toggle, SlotState::Stopping) => "Cancel the stop: the clip plays on.",
        (LaunchMode::Trigger, SlotState::Playing) => "Launch the clip again from its start.",
        (LaunchMode::Gate, _) => "Launch the clip. It plays while you hold the button.",
        (LaunchMode::Repeat, _) => {
            "Launch the clip. It starts again at each grid step while you hold the button."
        }
        _ => "Launch the clip. The transport starts too.",
    };
    format!("{click} The clip is {}.", state_text(state))
}

/// The kind of a clip, as its slot shows it.
pub(super) fn kind_text(clip: &sounder_model::SlotClip) -> &'static str {
    match clip {
        sounder_model::SlotClip::Midi(_) => "MIDI",
        sounder_model::SlotClip::Audio(_) => "Audio",
    }
}

/// Give the label of a slot button: the name with its launch mode mark, and
/// a small "W" first for a warped audio clip (it follows the project tempo).
/// The "W" is grey for a clip that streams from disk. `ink` is the text color.
pub(super) fn slot_label(
    slot: &sounder_model::SlotModel,
    style: &egui::Style,
    ink: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Button.resolve(style);
    if let Some(audio) = slot.clip.audio().filter(|a| a.warp.is_some()) {
        let small = egui::FontId::proportional(font.size * 0.75);
        let alpha = if streams_with_warp(audio) { 0.35 } else { 0.7 };
        job.append(
            "W ",
            0.0,
            egui::TextFormat::simple(small, ink.gamma_multiply(alpha)),
        );
    }
    // An audio slot of an opened project is grey until its audio comes.
    let loading = slot
        .clip
        .audio()
        .is_some_and(|a| a.clip.source.is_placeholder());
    let color = if loading {
        ink.gamma_multiply(0.45)
    } else {
        ink
    };
    job.append(&slot_name(slot), 0.0, egui::TextFormat::simple(font, color));
    job
}

/// Give the name of a slot with its launch mode mark.
pub(super) fn slot_name(slot: &sounder_model::SlotModel) -> String {
    let mode = match slot.mode {
        LaunchMode::Trigger | LaunchMode::Toggle => "",
        LaunchMode::Gate => " [G]",
        LaunchMode::Repeat => " [R]",
    };
    let follow = if slot.launch.follow.is_some() {
        " ↻"
    } else {
        ""
    };
    format!("{}{mode}{follow}", slot.name)
}

/// Give the hover text of the clip name of a full slot.
pub(super) fn slot_hover(
    slot: &sounder_model::SlotModel,
    length: &str,
    state: SlotState,
    rendering: audio_panel::RenderState,
) -> String {
    let warp = slot
        .clip
        .audio()
        .map(|a| {
            let stream = if streams_with_warp(a) {
                format!(" {STREAM_WARP_HINT}")
            } else if matches!(a.clip.source, sounder_model::ClipSource::Stream(_)) {
                " The clip streams from disk.".to_owned()
            } else {
                String::new()
            };
            format!(" {}.{stream}", audio_panel::warp_line(a, rendering))
        })
        .unwrap_or_default();
    format!(
        "{}: {} clip, {length}, {}. Mode: {}. {}.{warp} A click selects the clip, a double-click edits it, a drag moves it (Ctrl+drag copies it).",
        slot.name,
        kind_text(&slot.clip),
        state_text(state),
        slot.mode.label(),
        repeat_text(slot.repeat())
    )
}

/// Give the state of a slot for people.
fn state_text(state: SlotState) -> &'static str {
    match state {
        SlotState::Empty => "empty",
        SlotState::Stopped => "stopped",
        SlotState::Queued => "starts at the next grid step",
        SlotState::Playing => "playing",
        SlotState::Stopping => "stops at the next grid step",
        SlotState::Recording => "recording",
    }
}

#[cfg(test)]
mod tests;
