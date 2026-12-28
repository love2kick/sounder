//! What other views ask about a slot clip: its loop range and its warp.

use eframe::egui::{self, Color32};

use crate::controller::Controller;
use crate::gui::small_font;

/// Give the loop range of "Loop this" for a slot clip (start and end in
/// ticks): the loop keeps its start and gets the length of the clip,
/// rounded to whole beats.
pub(in crate::gui) fn slot_loop(
    controller: &Controller,
    clip: &sounder_model::SlotClip,
) -> (f64, f64) {
    let settings = controller.settings();
    let length = match clip {
        sounder_model::SlotClip::Midi(midi) => midi.length(),
        sounder_model::SlotClip::Audio(audio) => audio.content_ticks(controller.play_tempo()),
    };
    let beat = f64::from(settings.time_signature.ticks_per_beat());
    let start = settings.loop_range.start();
    (start, start + (length / beat).round().max(1.0) * beat)
}

/// Tell if `audio` has warp and streams from disk: it gets no render and
/// plays a real-time stretch of less quality.
pub(in crate::gui) fn streams_with_warp(audio: &sounder_model::AudioTimelineClip) -> bool {
    audio.warp.is_some() && matches!(audio.clip.source, sounder_model::ClipSource::Stream(_))
}

/// The hover text of a warped clip that streams from disk.
pub(in crate::gui) const STREAM_WARP_HINT: &str = "Warp needs a clip in memory for the best sound: this clip streams from disk and plays a real-time stretch.";

/// Draw the small "W" of a warped audio clip with its top right corner at
/// `corner`: the clip follows the project tempo.
pub(in crate::gui) fn warp_mark(painter: &egui::Painter, corner: egui::Pos2, color: Color32) {
    painter.text(
        corner,
        egui::Align2::RIGHT_TOP,
        "W",
        small_font(&painter.ctx().global_style()),
        color,
    );
}
