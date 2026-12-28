//! The notes that sound in a synth, for the live marks of its panel: the dots on the envelopes and
//! the LFOs, the moved filter curve and the live values of the modulation sources.

use std::time::Duration;

use eframe::egui::Ui;
use sounder_engine::TrackId;

use crate::controller::{Controller, VoiceTime};

/// The time between two frames while a voice dot moves: 30 frames a second.
const DOT_FRAME: Duration = Duration::from_millis(33);

/// The time in seconds that a voice dot needs to cross the sustain part of an envelope display.
const SUSTAIN_CROSS: f32 = 1.0;

/// The shortest stage time in seconds for the voice dots (no division by 0).
const MIN_STAGE: f32 = 0.001;

/// The notes of the instrument of one track for the voice dots of the displays.
#[derive(Clone)]
pub struct Voices {
    notes: Vec<VoiceTime>,
    /// The time of the window in seconds, for the LFOs that run free.
    time: f64,
    /// Tells if the transport plays: a free LFO shows its dot then too.
    playing: bool,
    /// The tempo in beats a minute, for the synced LFOs.
    pub(super) tempo: f64,
}

impl Voices {
    /// Give the notes of the instrument of `track`. While a note sounds the
    /// window draws again at 30 frames a second.
    pub fn of(ui: &Ui, controller: &Controller, track: TrackId) -> Self {
        let notes = controller.voice_times(track);
        if !notes.is_empty() {
            ui.ctx().request_repaint_after(DOT_FRAME);
        }
        Self {
            notes,
            time: ui.input(|i| i.time),
            playing: controller.settings().playing,
            tempo: controller.settings().tempo,
        }
    }

    /// Give the number of notes that are held down.
    pub fn held(&self) -> usize {
        self.notes.iter().filter(|note| note.off.is_none()).count()
    }

    /// Give the newest note, or `None` while no note sounds.
    pub fn newest(&self) -> Option<VoiceTime> {
        self.notes.last().copied()
    }

    /// Give the time of the window in seconds and the tempo in beats a minute.
    pub fn clock(&self) -> (f64, f64) {
        (self.time, self.tempo)
    }

    /// Give the place of each voice on an envelope display with the stage
    /// times `[attack, decay, release]` in seconds: the segment (0 attack,
    /// 1 decay, 2 sustain, 3 release) and the part of it (0 to 1). A voice
    /// after the end of its release has no place.
    pub fn envelope_places(&self, times: [f32; 3]) -> Vec<(usize, f32)> {
        self.notes
            .iter()
            .filter_map(|note| envelope_place(times, *note))
            .collect()
    }

    /// Give the level (0 to 1) of an envelope with the stage times `times`
    /// (see [`Self::envelope_places`]) and `sustain` for the newest voice,
    /// or `None` without a voice.
    pub fn newest_level(&self, times: [f32; 3], sustain: f32) -> Option<f32> {
        let (segment, part) = self
            .notes
            .iter()
            .rev()
            .find_map(|note| envelope_place(times, *note))?;
        Some(match segment {
            0 => part,
            1 => 1.0 - (1.0 - sustain) * part,
            2 => sustain,
            _ => sustain * (1.0 - part),
        })
    }

    /// Give the phases (0 to 1) of an LFO of `hz` for the dots: one for
    /// each held voice when the LFO starts again at each note (`retrigger`),
    /// else one phase of the window clock while a note sounds or the
    /// transport plays.
    pub fn lfo_phases(&self, hz: f32, retrigger: bool) -> Vec<f32> {
        if retrigger {
            return self
                .notes
                .iter()
                .filter(|note| note.off.is_none())
                .map(|note| (note.on * hz).fract())
                .collect();
        }
        if self.playing || self.notes.iter().any(|note| note.off.is_none()) {
            vec![(self.time * f64::from(hz)).fract() as f32]
        } else {
            Vec::new()
        }
    }
}

/// Give the place of a note on an envelope display (see [`Voices::envelope_places`]).
fn envelope_place(times: [f32; 3], note: VoiceTime) -> Option<(usize, f32)> {
    let [attack, decay, release] = times.map(|t| t.max(MIN_STAGE));
    match note.off {
        Some(off) => (off < release).then_some((3, off / release)),
        None if note.on < attack => Some((0, note.on / attack)),
        None if note.on < attack + decay => Some((1, (note.on - attack) / decay)),
        None => Some((2, ((note.on - attack - decay) / SUSTAIN_CROSS).min(1.0))),
    }
}

#[cfg(test)]
mod tests;
