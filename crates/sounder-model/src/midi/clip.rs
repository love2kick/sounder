//! The MIDI clip and its place on the timeline.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sounder_core::midi::{ControlKind, ControlPoint};

use crate::steps::StepSettings;

use super::note::{FULL_CHANCE, Note};

/// A MIDI clip: notes and controller values in a range of ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "MidiClipData", into = "MidiClipData")]
pub struct MidiClip {
    notes: Vec<Note>,
    /// The controller values, sorted by tick.
    controls: Vec<ControlPoint>,
    /// The clip length in ticks.
    length: f64,
    /// Tells if the content repeats.
    pub looped: bool,
    /// The settings of the step view, or `None` if the step view did not edit the clip.
    steps: Option<StepSettings>,
    /// The notes after the clip end that a shorter length hid. A longer
    /// length shows them again. The engine never plays them.
    hidden: Vec<Note>,
    /// The loop start in ticks. A looped clip plays from 0 to its length one
    /// time, then repeats the range from the loop start to its length.
    loop_start: f64,
    /// The live groove: the engine plays the notes with it, the notes stay as they are.
    groove: Option<ClipGroove>,
}

/// The live groove of a MIDI clip: a copy of a groove of the pool and its amounts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipGroove {
    /// The groove.
    pub groove: crate::song::Groove,
    /// How strongly the groove acts.
    pub amounts: crate::song::GrooveAmounts,
}

impl MidiClip {
    /// Make a clip. The notes are sorted by start.
    ///
    /// Notes that start before 0 or at or after `length` are removed. Notes
    /// that end after `length` end at `length`. A note shorter than one tick
    /// gets one tick.
    pub fn new(mut notes: Vec<Note>, length: f64, looped: bool) -> Self {
        let length = length.max(1.0);
        notes.retain(|n| n.start >= 0.0 && n.start < length && n.pitch < 128);
        for note in &mut notes {
            note.length = note.length.max(1.0).min(length - note.start);
            note.velocity = note.velocity.clamp(1, 127);
            note.chance = note.chance.clamp(1, FULL_CHANCE);
            note.offsets = note.offsets.clamped();
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
        Self {
            notes,
            controls: Vec::new(),
            length,
            looped,
            steps: None,
            hidden: Vec::new(),
            loop_start: 0.0,
            groove: None,
        }
    }

    /// The live groove, or `None`.
    pub fn groove(&self) -> Option<&ClipGroove> {
        self.groove.as_ref()
    }

    /// Give a copy with another live groove (`None` for no groove).
    pub fn with_groove(&self, groove: Option<ClipGroove>) -> Self {
        Self {
            groove,
            ..self.clone()
        }
    }

    /// Give the clip as the engine plays it: with the live groove in the
    /// notes and without the groove setting. A clip without a groove stays the same.
    pub fn played(self: &std::sync::Arc<Self>) -> std::sync::Arc<Self> {
        let Some(live) = &self.groove else {
            return std::sync::Arc::clone(self);
        };
        let mut notes = self.notes.clone();
        live.groove.apply(&mut notes, live.amounts);
        // A note that the groove moves after the end goes to the clip start (the next loop).
        for note in &mut notes {
            if note.start >= self.length {
                note.start -= self.length;
            }
        }
        std::sync::Arc::new(Self {
            groove: None,
            ..self.with_notes(notes)
        })
    }

    /// The loop start in ticks. The loop ends at the clip length.
    pub fn loop_start(&self) -> f64 {
        self.loop_start
    }

    /// Give a copy with the loop from `start` to `end` ticks.
    ///
    /// `end` becomes the clip length (see [`Self::with_length`]). The start
    /// stays at least one tick before the end.
    pub fn with_loop(&self, start: f64, end: f64) -> Self {
        let mut clip = self.with_length(end);
        clip.loop_start = start.clamp(0.0, clip.length - 1.0);
        clip
    }

    /// Give the loop pass and the content position in ticks for a play
    /// position `offset` ticks after the content start.
    ///
    /// Pass 0 plays from 0 to the length. The later passes play the loop
    /// range. A clip that does not loop gives `(0, offset)`.
    pub fn loop_position(&self, offset: f64) -> (u64, f64) {
        if !self.looped || offset < self.length {
            return (0, offset);
        }
        let span = self.length - self.loop_start;
        let after = offset - self.length;
        let pass = (after / span).floor();
        (pass as u64 + 1, self.loop_start + after - pass * span)
    }

    /// The notes after the clip end that a shorter length hid.
    pub fn hidden_notes(&self) -> &[Note] {
        &self.hidden
    }

    /// Tell if nothing is lost when the clip ends at `tick`: no note sounds and no
    /// controller value comes from there on, and the clip has no own loop start.
    fn is_empty_from(&self, tick: f64) -> bool {
        self.loop_start == 0.0
            && self.notes.iter().all(|note| note.end() <= tick)
            && self.controls.iter().all(|point| point.tick < tick)
    }

    /// Give a copy with another length in ticks.
    ///
    /// The notes that start at or after the new end move to the hidden
    /// notes. The hidden notes that start before the new end come back.
    /// A note that ends after the new end is cut at the end. The controller
    /// values after the new end are removed.
    pub fn with_length(&self, length: f64) -> Self {
        let length = length.max(1.0);
        let (shown, hidden): (Vec<Note>, Vec<Note>) = self
            .notes
            .iter()
            .chain(&self.hidden)
            .copied()
            .partition(|n| n.start < length);
        let clip = Self {
            steps: self.steps.clone(),
            hidden,
            loop_start: self.loop_start.min(length - 1.0).max(0.0),
            groove: self.groove.clone(),
            ..Self::new(shown, length, self.looped)
        };
        clip.with_controls(self.controls.clone())
    }

    /// Give a copy that is `factor` times as long: the notes (also the hidden
    /// notes), the controller values, the loop and the grid of the step view.
    /// A live groove keeps its own grid.
    pub fn stretched(&self, factor: f64) -> Self {
        let stretch = |note: &Note| Note {
            start: note.start * factor,
            length: (note.length * factor).max(1.0),
            ..*note
        };
        Self {
            notes: self.notes.iter().map(stretch).collect(),
            controls: self
                .controls
                .iter()
                .map(|c| ControlPoint {
                    tick: c.tick * factor,
                    ..*c
                })
                .collect(),
            length: self.length * factor,
            looped: self.looped,
            steps: self.steps.clone().map(|steps| StepSettings {
                step: steps.step * factor,
                ..steps
            }),
            hidden: self.hidden.iter().map(stretch).collect(),
            loop_start: self.loop_start * factor,
            groove: self.groove.clone(),
        }
    }

    /// The settings of the step view, or `None`.
    pub fn steps(&self) -> Option<&StepSettings> {
        self.steps.as_ref()
    }

    /// Give a copy with other notes, another length and step view settings.
    /// The loop, the controller values and the hidden notes in the new length do not change.
    pub fn with_steps(&self, notes: Vec<Note>, length: f64, steps: StepSettings) -> Self {
        let clip = Self {
            steps: Some(steps),
            loop_start: self.loop_start.min(length.max(1.0) - 1.0).max(0.0),
            hidden: self
                .hidden
                .iter()
                .filter(|n| n.start >= length)
                .copied()
                .collect(),
            groove: self.groove.clone(),
            ..Self::new(notes, length, self.looped)
        };
        clip.with_controls(self.controls.clone())
    }

    /// The notes, sorted by start.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The controller values, sorted by tick.
    pub fn controls(&self) -> &[ControlPoint] {
        &self.controls
    }

    /// Give a copy with other controller values. The values outside the
    /// clip are removed, the others are sorted by tick and limited to the
    /// range of their kind.
    pub fn with_controls(&self, mut controls: Vec<ControlPoint>) -> Self {
        controls.retain(|c| c.tick >= 0.0 && c.tick < self.length);
        for control in &mut controls {
            control.value = control.value.min(control.kind.max());
        }
        // A stable sort keeps the order of values at the same tick.
        controls.sort_by(|a, b| a.tick.total_cmp(&b.tick));
        Self {
            controls,
            ..self.clone()
        }
    }

    /// The kinds of controller that the clip has, each one time, sorted.
    pub fn control_kinds(&self) -> Vec<ControlKind> {
        let mut kinds: Vec<ControlKind> = self.controls.iter().map(|c| c.kind).collect();
        kinds.sort();
        kinds.dedup();
        kinds
    }

    /// The clip length in ticks.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// Give a copy with other notes. The length, the loop and the controller values do not change.
    pub fn with_notes(&self, notes: Vec<Note>) -> Self {
        Self {
            controls: self.controls.clone(),
            steps: self.steps.clone(),
            hidden: self.hidden.clone(),
            loop_start: self.loop_start,
            groove: self.groove.clone(),
            ..Self::new(notes, self.length, self.looped)
        }
    }

    /// Give a copy with the hidden notes (after the clip end) moved by `ticks`.
    ///
    /// An edit that inserts or deletes time before the clip end moves them, so
    /// they stay after the new end at the same distance.
    pub fn with_hidden_shifted(&self, ticks: f64) -> Self {
        let mut clip = self.clone();
        for note in &mut clip.hidden {
            note.start += ticks;
        }
        clip
    }

    /// Give a copy with the note starts moved to the nearest step of `step` ticks.
    ///
    /// The note lengths do not change. A note that moves to the clip end
    /// goes to the clip start (the next loop).
    pub fn quantized(&self, step: f64) -> Self {
        if step <= 0.0 {
            return self.clone();
        }
        let notes = self
            .notes
            .iter()
            .map(|note| {
                let start = (note.start / step).round() * step;
                Note {
                    start: if start >= self.length { 0.0 } else { start },
                    ..*note
                }
            })
            .collect();
        self.with_notes(notes)
    }
}

/// The fields of a MIDI clip in a project file.
///
/// A file gives them through [`MidiClip::new`], which sorts the notes and
/// removes notes outside the clip.
#[derive(Clone, Serialize, Deserialize)]
struct MidiClipData {
    notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    controls: Vec<ControlPoint>,
    length: f64,
    looped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    steps: Option<StepSettings>,
    /// The hidden notes after the clip end. Older files do not have them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden: Vec<Note>,
    /// The loop start. Files before version 10 do not have it.
    #[serde(default, skip_serializing_if = "is_zero_tick")]
    loop_start: f64,
    /// The live groove. Older files do not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    groove: Option<ClipGroove>,
}

impl From<MidiClipData> for MidiClip {
    fn from(data: MidiClipData) -> Self {
        let mut hidden = data.hidden;
        hidden.retain(|n| n.start >= data.length && n.pitch < 128);
        let length = data.length.max(1.0);
        Self {
            steps: data.steps,
            hidden,
            loop_start: data.loop_start.clamp(0.0, length - 1.0),
            groove: data.groove,
            ..Self::new(data.notes, data.length, data.looped).with_controls(data.controls)
        }
    }
}

impl From<MidiClip> for MidiClipData {
    fn from(clip: MidiClip) -> Self {
        Self {
            notes: clip.notes,
            controls: clip.controls,
            length: clip.length,
            looped: clip.looped,
            steps: clip.steps,
            hidden: clip.hidden,
            loop_start: clip.loop_start,
            groove: clip.groove,
        }
    }
}

/// A MIDI clip on the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MidiArrangementClip {
    /// The clip.
    pub clip: Arc<MidiClip>,
    /// The clip position on the timeline in ticks.
    pub start: f64,
    /// The clip length on the timeline in ticks. A looped clip repeats its
    /// content in this length. A clip that is not looped plays its content
    /// one time, at most for this length.
    pub length: f64,
    /// The content position at the clip start in ticks. A clip after a split
    /// or a trim of its start starts inside its content.
    pub offset: f64,
}

impl MidiArrangementClip {
    /// Tell if the clip plays the content position `tick`: a trim or a split
    /// can leave a part of the content out.
    pub fn reaches(&self, tick: f64) -> bool {
        let end = self.offset + self.length;
        let repeated = end - self.clip.length();
        let start = self.clip.loop_start();
        (self.offset..end).contains(&tick)
            || (self.clip.looped && repeated > 0.0 && (start..start + repeated).contains(&tick))
    }

    /// Set the length on the timeline for a trim of the clip end.
    ///
    /// A clip that does not loop gets empty room in its content when it is longer
    /// than the content, and gives empty room back when it gets shorter. The content
    /// keeps the notes and the controller values that a shorter clip does not play.
    pub fn trim_length(&mut self, length: f64) {
        self.length = length;
        let end = self.offset + length;
        if !self.clip.looped && (end > self.clip.length() || self.clip.is_empty_from(end)) {
            self.clip = Arc::new(self.clip.with_length(end));
        }
    }
}

fn is_zero_tick(tick: &f64) -> bool {
    *tick == 0.0
}
