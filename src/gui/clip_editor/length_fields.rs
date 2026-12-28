//! The number fields of the header: the clip length and the loop start in bars and beats.

use eframe::egui::{DragValue, Id, Response, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::MidiClip;

use super::ClipEditorUi;
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::info::Hint;

/// Show a drag value that gives its new value only at the end of the drag or
/// of the typing, so that one change is one undo step.
pub(in crate::gui) fn drag_field(
    ui: &mut Ui,
    id: Id,
    value: f64,
    field: impl FnOnce(&mut f64) -> DragValue<'_>,
) -> (Response, Option<f64>) {
    let mut edit = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(value);
    let response = ui.add(field(&mut edit));
    let active = response.dragged() || response.has_focus();
    let finished =
        response.drag_stopped() || response.lost_focus() || (response.changed() && !active);
    if active {
        ui.data_mut(|d| d.insert_temp(id, edit));
    } else {
        ui.data_mut(|d| d.remove::<f64>(id));
    }
    let new = (finished && (edit - value).abs() > 1e-9).then_some(edit);
    (response, new)
}

/// The length of a MIDI clip in bars and beats. The change applies at the end of the drag.
pub(super) fn length_field(
    ui: &mut Ui,
    state: &ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let beat = f64::from(signature.ticks_per_beat());
    let beats_per_bar = f64::from(signature.numerator());
    let length = state.length_drag.unwrap_or(midi.length());
    let max_beats = crate::controller::MAX_CLIP_BARS * beats_per_bar;
    let (response, new) = drag_field(ui, Id::unique("clip length"), length / beat, |beats| {
        DragValue::new(beats)
            .range(1.0..=max_beats)
            .speed(0.1)
            .fixed_decimals(0)
            .custom_formatter(move |v, _| {
                let beats = v.round();
                format!(
                    "{}.{}",
                    (beats / beats_per_bar).floor(),
                    beats % beats_per_bar
                )
            })
            .custom_parser(move |text| parse_bars_beats(text, beats_per_bar))
            .prefix("Length ")
    });
    response.hint("The clip length in bars and beats, for example 2.0 or 1.3. Drag or type.");
    if let Some(beats) = new {
        actions.push(MidiClipAction::Length(clip, beats.round().max(1.0) * beat).into());
    }
}

/// The loop start of a MIDI clip in bars and beats from the clip start
/// ("1.1" is the clip start). The change applies at the end of the drag.
pub(super) fn loop_start_field(
    ui: &mut Ui,
    state: &ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let beat = f64::from(signature.ticks_per_beat());
    let beats_per_bar = f64::from(signature.numerator());
    let start = state.loop_start_drag.unwrap_or(midi.loop_start());
    let last = ((midi.length() / beat).ceil() - 1.0).max(0.0);
    let (response, new) = drag_field(ui, Id::unique("clip loop start"), start / beat, |beats| {
        DragValue::new(beats)
            .range(0.0..=last)
            .speed(0.1)
            .fixed_decimals(0)
            .custom_formatter(move |v, _| {
                let beats = v.round();
                format!(
                    "{}.{}",
                    (beats / beats_per_bar).floor() + 1.0,
                    beats % beats_per_bar + 1.0
                )
            })
            .custom_parser(move |text| {
                // Positions count from 1.1: the clip start.
                parse_bars_beats(text, beats_per_bar).map(|b| b - beats_per_bar - 1.0)
            })
            .prefix("Loop from ")
    });
    response.hint("The loop start in bars and beats. The clip plays from 1.1 one time, then repeats from here.");
    if let Some(beats) = new {
        let start = (beats.round().max(0.0) * beat).min(midi.length() - 1.0);
        actions.push(MidiClipAction::Loop(clip, start, midi.length()).into());
    }
}

/// Read a length in bars and beats ("2", "2.0", "1.3") as a number of beats.
fn parse_bars_beats(text: &str, beats_per_bar: f64) -> Option<f64> {
    let text = text.trim();
    let (bars, beats) = text.split_once('.').unwrap_or((text, "0"));
    let bars: f64 = bars.trim().parse().ok()?;
    let beats: f64 = if beats.trim().is_empty() {
        0.0
    } else {
        beats.trim().parse().ok()?
    };
    let total = bars * beats_per_bar + beats;
    (total.is_finite() && total >= 1.0).then_some(total)
}

#[cfg(test)]
mod tests;
