//! MIDI data: notes, MIDI clips and the instrument of a MIDI track.

use std::path::PathBuf;
use std::sync::Arc;

use crate::device::DeviceModel;
use crate::plugin::PluginRef;
use crate::rack::RackModel;
use crate::steps::StepSettings;
use serde::{Deserialize, Serialize};
use sounder_core::buffer::AudioBuffer;
use sounder_core::midi::{ControlKind, ControlPoint, MidiEvent, NoteOffsets};
use sounder_core::warp::WarpMode;

/// One note of a MIDI clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// The start in ticks from the clip start.
    pub start: f64,
    /// The length in ticks.
    pub length: f64,
    /// The MIDI note number (60 is C4).
    pub pitch: u8,
    /// The velocity from 1 to 127.
    pub velocity: u8,
    /// The chance in percent (1 to 100) that the note plays at each pass.
    #[serde(default = "full_chance", skip_serializing_if = "is_full_chance")]
    pub chance: u8,
    /// Tells if the note is muted: it stays in the clip, but it does not play.
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    /// The velocity range: each play gives a random velocity from `velocity`
    /// to `velocity + velocity_range` (a negative range goes down).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub velocity_range: i8,
    /// The release velocity from 0 to 127.
    #[serde(
        default = "default_release",
        skip_serializing_if = "is_default_release"
    )]
    pub release_velocity: u8,
    /// The pitch, pan and decay changes for the drum machine.
    #[serde(default, skip_serializing_if = "NoteOffsets::is_default")]
    pub offsets: NoteOffsets,
}

impl Default for Note {
    /// A note at the clip start: one quarter note of C4 with velocity 100.
    fn default() -> Self {
        Self {
            start: 0.0,
            length: f64::from(sounder_core::time::TICKS_PER_QUARTER),
            pitch: 60,
            velocity: 100,
            chance: FULL_CHANCE,
            muted: false,
            velocity_range: 0,
            release_velocity: DEFAULT_RELEASE,
            offsets: NoteOffsets::default(),
        }
    }
}

impl Note {
    /// Make a note that always plays. `start` and `length` are in ticks.
    pub fn new(start: f64, length: f64, pitch: u8, velocity: u8) -> Self {
        Self {
            start,
            length,
            pitch,
            velocity,
            ..Self::default()
        }
    }

    /// The end of the note in ticks from the clip start.
    pub fn end(&self) -> f64 {
        self.start + self.length
    }

    /// Give the velocity of one play. `random` is a number from 0 to 1.
    pub fn play_velocity(&self, random: f64) -> u8 {
        if self.velocity_range == 0 {
            return self.velocity;
        }
        let change = (f64::from(self.velocity_range) * random).round() as i32;
        (i32::from(self.velocity) + change).clamp(1, 127) as u8
    }
}

/// The release velocity of a note when the input gives none.
pub const DEFAULT_RELEASE: u8 = 64;

fn default_release() -> u8 {
    DEFAULT_RELEASE
}

fn is_default_release(velocity: &u8) -> bool {
    *velocity == DEFAULT_RELEASE
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &i8) -> bool {
    *value == 0
}

/// The chance of a note that always plays.
pub const FULL_CHANCE: u8 = 100;

fn full_chance() -> u8 {
    FULL_CHANCE
}

fn is_full_chance(chance: &u8) -> bool {
    *chance >= FULL_CHANCE
}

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

fn is_zero_tick(tick: &f64) -> bool {
    *tick == 0.0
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

/// Move notes toward the nearest steps of a grid.
///
/// `step` is the grid step in ticks. `strength` is the part of the way to the
/// grid step, from 0 to 1 (1 puts the notes on the grid). `swing` moves each
/// second grid step later by a part of half a step, from 0 to 1. With `ends`,
/// the note ends also move. A note end that comes at or before its start gets
/// one step of length. A start that comes at or after `length` (the clip end)
/// goes to 0: the next loop of the clip.
pub fn quantize_notes(
    notes: &[Note],
    step: f64,
    strength: f32,
    swing: f32,
    ends: bool,
    length: f64,
) -> Vec<Note> {
    if step <= 0.0 {
        return notes.to_vec();
    }
    let strength = f64::from(strength.clamp(0.0, 1.0));
    let swing = f64::from(swing.clamp(0.0, 1.0)) * step * 0.5;
    let grid = |tick: f64| {
        let index = (tick / step).round();
        index * step
            + if index.rem_euclid(2.0) == 1.0 {
                swing
            } else {
                0.0
            }
    };
    let toward_grid = |tick: f64| tick + (grid(tick) - tick) * strength;
    notes
        .iter()
        .map(|note| {
            let start = toward_grid(note.start);
            let mut end = note.start + note.length;
            if ends {
                end = toward_grid(end);
                if end <= start {
                    end = start + step;
                }
            }
            let start = if start >= length { 0.0 } else { start.max(0.0) };
            Note {
                start,
                length: (end - start).max(1.0),
                ..*note
            }
        })
        .collect()
}

/// Make each note end at the start of the next later note. The last notes end at `length`.
///
/// Notes that start at the same tick (a chord) end at the same tick.
pub fn legato_notes(notes: &[Note], length: f64) -> Vec<Note> {
    notes
        .iter()
        .map(|note| {
            let next = notes
                .iter()
                .map(|n| n.start)
                .filter(|&start| start > note.start + 1e-6)
                .fold(length, f64::min);
            Note {
                length: (next - note.start).max(1.0),
                ..*note
            }
        })
        .collect()
}

/// Move the notes and change their velocities by random amounts.
///
/// Each start moves by at most `timing` ticks to each side and each velocity
/// changes by at most `velocity` to each side. The same `seed` gives the same
/// result. The notes stay in the clip of `length` ticks.
pub fn humanize_notes(
    notes: &[Note],
    timing: f64,
    velocity: u8,
    seed: u64,
    length: f64,
) -> Vec<Note> {
    let mut random = Random::new(seed);
    notes
        .iter()
        .map(|note| {
            let shift = (random.next_f64() * 2.0 - 1.0) * timing;
            let start = (note.start + shift).clamp(0.0, (length - 1.0).max(0.0));
            let change = ((random.next_f64() * 2.0 - 1.0) * f64::from(velocity)).round() as i32;
            Note {
                start,
                length: note.length.min(length - start).max(1.0),
                velocity: (i32::from(note.velocity) + change).clamp(1, 127) as u8,
                ..*note
            }
        })
        .collect()
}

/// A small random number generator (xorshift64*): the same seed gives the same numbers.
#[derive(Debug, Clone, Copy)]
pub struct Random(u64);

impl Random {
    /// Make a generator. A seed of 0 is changed to 1: xorshift cannot use 0.
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    /// Give the next number from 0 (included) to 1 (excluded).
    pub fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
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

/// A MIDI event that the engine recorded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordedEvent {
    /// The transport position of the event in ticks.
    pub tick: f64,
    /// The event.
    pub event: MidiEvent,
    /// The slot (scene index) and the content position in ticks of the
    /// session clip that played during an overdub, or `None`.
    pub overdub: Option<(usize, f64)>,
    /// Tells if the track played the event with no recording on. "Capture
    /// MIDI" makes a clip of such events.
    pub captured: bool,
    /// Tells if the transport stopped: the step input of the clip editor
    /// uses such events.
    pub step: bool,
    /// Tells if the track records into a slot or waits for it. An event of
    /// the count-in has a tick before the start of the play.
    pub slot: bool,
}

/// Move the notes that a person played a little too early to the recording
/// start: at most `lead` ticks before `start`. A note keeps its length, or
/// its end if that is after the start. The last controller values before the
/// start count from the start. Events before the lead go away.
pub fn early_notes_at_start(events: &[RecordedEvent], start: f64, lead: f64) -> Vec<RecordedEvent> {
    let mut early: Vec<(f64, RecordedEvent)> = Vec::new();
    let mut result = Vec::new();
    for event in events.iter().filter(|e| e.tick >= start - lead) {
        if event.tick >= start {
            result.push(*event);
            continue;
        }
        let same = |other: &RecordedEvent| match (other.event, event.event) {
            (MidiEvent::Control { kind: a, .. }, MidiEvent::Control { kind: b, .. }) => a == b,
            (
                MidiEvent::NoteOn { pitch: a, .. } | MidiEvent::NoteOff { pitch: a, .. },
                MidiEvent::NoteOn { pitch: b, .. } | MidiEvent::NoteOff { pitch: b, .. },
            ) => a == b,
            _ => false,
        };
        let starts = matches!(event.event, MidiEvent::NoteOn { velocity, .. } if velocity > 0);
        if starts || matches!(event.event, MidiEvent::Control { .. }) {
            // The same key again: the last note counts.
            early.retain(|(_, old)| !same(old));
            early.push((
                event.tick,
                RecordedEvent {
                    tick: start,
                    ..*event
                },
            ));
        } else if let Some((on, _)) = early.iter().find(|(_, old)| same(old)) {
            let tick = start + (event.tick - on).max(1.0);
            early.push((event.tick, RecordedEvent { tick, ..*event }));
        }
    }
    result.extend(early.into_iter().map(|(_, event)| event));
    result.sort_by(|a, b| a.tick.total_cmp(&b.tick));
    result
}

/// Make the notes of a recording from its note events.
///
/// `start` and `end` are the transport positions of the recording in ticks.
/// The note starts are from `start`. A note without an end ends at `end`.
/// Events outside the range are ignored. A note end without a start is
/// ignored. A note end before its start (after a loop wrap) ends the note at `end`.
pub fn notes_from_recording(events: &[RecordedEvent], start: f64, end: f64) -> Vec<Note> {
    let mut open: Vec<(u8, f64, u8)> = Vec::new();
    let mut notes = Vec::new();
    let close = |pitch: u8, on: f64, off: f64, velocity: u8| Note {
        start: on - start,
        length: if off >= on { off - on } else { end - on },
        pitch,
        velocity,
        chance: FULL_CHANCE,
        ..Default::default()
    };
    for event in events.iter().filter(|e| e.tick >= start && e.tick < end) {
        let (pitch, velocity) = match event.event {
            MidiEvent::NoteOn { pitch, velocity } => (pitch, velocity),
            MidiEvent::NoteOff { pitch, .. } => (pitch, 0),
            MidiEvent::Control { .. } => continue,
        };
        if let Some(index) = open.iter().position(|(p, ..)| *p == pitch) {
            let (pitch, on, velocity) = open.remove(index);
            notes.push(close(pitch, on, event.tick, velocity));
        }
        if velocity > 0 {
            open.push((pitch, event.tick, velocity));
        }
    }
    for (pitch, on, velocity) in open {
        notes.push(close(pitch, on, end, velocity));
    }
    notes
}

/// Make the controller values of a recording from its events.
///
/// `start` and `end` are the transport positions of the recording in ticks.
/// The value positions are from `start`. Events outside the range are ignored.
pub fn controls_from_recording(
    events: &[RecordedEvent],
    start: f64,
    end: f64,
) -> Vec<ControlPoint> {
    events
        .iter()
        .filter(|e| e.tick >= start && e.tick < end)
        .filter_map(|e| match e.event {
            MidiEvent::Control { kind, value } => Some(ControlPoint {
                tick: e.tick - start,
                kind,
                value,
            }),
            _ => None,
        })
        .collect()
}

/// The number of pads of the drum machine.
pub const DRUM_PADS: usize = 16;

/// The kind of instrument on a MIDI track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstrumentKind {
    /// The first built-in synth: "Synth (classic)" for people. Old projects keep it.
    Synth,
    /// The built-in synth version 2 (`sounder_dsp::synth2`): "Synth" for people.
    Synth2,
    /// The built-in sampler.
    Sampler,
    /// The built-in drum machine.
    Drums,
    /// An external plugin. [`InstrumentModel::plugin`] names it.
    Plugin,
    /// A rack of parallel instrument chains. [`InstrumentModel::rack`] has the chains.
    Rack,
    /// A hardware synth: the notes go out through the MIDI output of the
    /// track, the sound comes back on two channels of the audio input.
    External,
    /// A modular patch: the user builds the instrument from modules.
    /// [`InstrumentModel::patch`] has the patch.
    Patch,
}

impl InstrumentKind {
    /// All built-in kinds, in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::Synth2,
        Self::Patch,
        Self::Sampler,
        Self::Drums,
        Self::Rack,
        Self::External,
        Self::Synth,
    ];

    /// The built-in kinds that a chain of an instrument rack can have, in the order of the menu.
    pub const CHAIN: [Self; 4] = [Self::Synth2, Self::Patch, Self::Synth, Self::Sampler];

    /// The lower-case name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Synth => "synth",
            Self::Synth2 => "synth2",
            Self::Sampler => "sampler",
            Self::Drums => "drums",
            Self::Plugin => "plugin",
            Self::Rack => "instrumentrack",
            Self::External => "external",
            Self::Patch => "patch",
        }
    }

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Synth => "Synth (classic)",
            Self::Synth2 => "Synth",
            Self::Sampler => "Sampler",
            Self::Drums => "Drum machine",
            Self::Plugin => "Plugin",
            Self::Rack => "Instrument rack",
            Self::External => "External instrument",
            Self::Patch => "Sounder Patch",
        }
    }

    /// Read a lower-case name (see [`InstrumentKind::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.label() == text)
    }
}

/// One zone of a sampler: a sample, the keys and the velocities that play it.
///
/// A sampler without zones plays sample 0 on all keys. With zones, a note
/// plays the first zone that has its key and its velocity. Zones with the
/// same keys, the same velocities and the same `group` above 0 take turns
/// (round robin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SampleZone {
    /// The index of the sample in [`InstrumentModel::samples`].
    pub sample: usize,
    /// The lowest and the highest key, from 0 to 127.
    pub keys: (u8, u8),
    /// The key that plays the sample at its original speed.
    pub root: u8,
    /// The lowest and the highest velocity, from 1 to 127.
    pub velocities: (u8, u8),
    /// The round-robin group: 0 for none.
    #[serde(default)]
    pub group: u8,
}

impl SampleZone {
    /// Tell if the zone plays a note with this key and velocity.
    pub fn plays(&self, key: u8, velocity: u8) -> bool {
        (self.keys.0..=self.keys.1).contains(&key)
            && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }
}

/// A sample of a sampler or of a drum machine pad.
#[derive(Debug, Clone)]
pub struct SamplerSample {
    /// The audio. Its sample rate is the engine rate of the import.
    pub buffer: Arc<AudioBuffer>,
    /// The source audio file, or `None`.
    pub file: Option<PathBuf>,
    /// The warp of a sampler sample: the sample follows the project tempo
    /// ("Loop follows the tempo"), or `None`.
    pub warp: Option<SampleWarp>,
    /// The warp render for the current tempo, or `None` while it is not
    /// ready. The project file does not keep it.
    pub render: Option<SampleRender>,
}

impl SamplerSample {
    /// Make a sample without warp.
    pub fn new(buffer: Arc<AudioBuffer>, file: Option<PathBuf>) -> Self {
        Self {
            buffer,
            file,
            warp: None,
            render: None,
        }
    }

    /// Give the audio that the sampler plays: the warp render if it is
    /// ready, else the sample.
    pub fn playback(&self) -> &Arc<AudioBuffer> {
        match (&self.warp, &self.render) {
            (Some(_), Some(render)) => &render.buffer,
            _ => &self.buffer,
        }
    }
}

/// The warp of a sampler sample: its original tempo and the algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SampleWarp {
    /// The original tempo of the sample in BPM.
    pub tempo: f64,
    /// The algorithm of the warp render.
    #[serde(default)]
    pub mode: WarpMode,
}

/// The warp render of a sampler sample.
#[derive(Debug, Clone)]
pub struct SampleRender {
    /// The project tempo of the render in BPM.
    pub tempo: f64,
    /// The warp of the render.
    pub warp: SampleWarp,
    /// The rendered audio. Its sample rate is the sample rate of the sample.
    pub buffer: Arc<AudioBuffer>,
}

impl SampleRender {
    /// Tell if the render fits the warp `warp` at the project tempo `tempo`.
    pub fn fits(&self, warp: &SampleWarp, tempo: f64) -> bool {
        self.warp == *warp && (self.tempo - tempo).abs() < 1e-9
    }
}

/// The instrument of a MIDI track.
#[derive(Debug, Clone)]
pub struct InstrumentModel {
    /// The kind of instrument.
    pub kind: InstrumentKind,
    /// The parameter values, in the index order of the instrument.
    pub params: Vec<f32>,
    /// The samples: one for a sampler, one for each pad of a drum machine.
    /// An entry is `None` for no sample. The list can be shorter than the
    /// number of pads: the missing entries have no sample.
    pub samples: Vec<Option<SamplerSample>>,
    /// The external plugin of an [`InstrumentKind::Plugin`] instrument, or `None`.
    pub plugin: Option<PluginRef>,
    /// The chains of an [`InstrumentKind::Rack`] instrument, or `None`.
    pub rack: Option<Box<RackModel>>,
    /// The effect chain of each drum machine pad. The list can be shorter
    /// than the number of pads: the missing pads have no chain.
    pub pad_chains: Vec<Vec<DeviceModel>>,
    /// The zones of a sampler (see [`SampleZone`]). Empty: sample 0 on all keys.
    pub zones: Vec<SampleZone>,
    /// The routes and the modulators of the Mod kit (Synth v2). Empty for
    /// the other kinds.
    pub mods: sounder_modkit::ModPatch,
    /// The user wavetables and the remap curves of the oscillators (Synth
    /// v2). Empty for the other kinds.
    pub waves: sounder_core::wave::WavePatch,
    /// The voice route and the drawn filter responses (Synth v2). Empty for
    /// the other kinds and for the fixed flow.
    pub route: sounder_core::route::RoutePatch,
    /// The modules and cables of a Sounder Patch instrument, or `None` for
    /// the other kinds (a patch instrument without one plays the default patch).
    pub patch: Option<Box<sounder_patch::Patch>>,
    /// The A/B compare: the state that does not play now, or `None` before its first use.
    pub compare: Option<crate::compare::Compare>,
}

impl InstrumentModel {
    /// Give the sample with this index (the pad of a drum machine), or `None`.
    pub fn sample(&self, index: usize) -> Option<&SamplerSample> {
        self.samples.get(index).and_then(Option::as_ref)
    }

    /// Set the sample with this index. The list grows if necessary.
    pub fn set_sample(&mut self, index: usize, sample: Option<SamplerSample>) {
        if self.samples.len() <= index {
            self.samples.resize(index + 1, None);
        }
        self.samples[index] = sample;
    }

    /// The effect chain of drum pad `pad`, or an empty list.
    pub fn pad_chain(&self, pad: usize) -> &[DeviceModel] {
        self.pad_chains.get(pad).map_or(&[], Vec::as_slice)
    }

    /// The effect chain of drum pad `pad`, for a change. The list grows if necessary.
    pub fn pad_chain_mut(&mut self, pad: usize) -> &mut Vec<DeviceModel> {
        if self.pad_chains.len() <= pad {
            self.pad_chains.resize_with(pad + 1, Vec::new);
        }
        &mut self.pad_chains[pad]
    }

    /// The device lists of the instrument: the chains of a rack and the pad chains.
    pub fn device_lists(&self) -> impl Iterator<Item = &Vec<DeviceModel>> {
        let rack = self
            .rack
            .iter()
            .flat_map(|r| r.chains.iter().map(|c| &c.devices));
        rack.chain(&self.pad_chains)
    }

    /// The device lists of the instrument, for a change.
    pub fn device_lists_mut(&mut self) -> impl Iterator<Item = &mut Vec<DeviceModel>> {
        let rack = self
            .rack
            .iter_mut()
            .flat_map(|r| r.chains.iter_mut().map(|c| &mut c.devices));
        rack.chain(&mut self.pad_chains)
    }

    /// The name for people: the plugin name or the kind name.
    pub fn name(&self) -> &str {
        match &self.plugin {
            Some(plugin) => &plugin.name,
            None => self.kind.name(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, length: f64, pitch: u8) -> Note {
        Note {
            start,
            length,
            pitch,
            velocity: 100,
            chance: FULL_CHANCE,
            ..Default::default()
        }
    }

    /// D-3: a trimmed clip plays only a part of its content, and a loop
    /// repeats from the loop start.
    #[test]
    fn an_arrangement_clip_reaches_the_content_that_it_plays() {
        let clip = |looped, offset, length| MidiArrangementClip {
            clip: Arc::new(MidiClip::new(Vec::new(), 1_000.0, looped)),
            start: 5_000.0,
            length,
            offset,
        };
        let reaches = |clip: MidiArrangementClip| [0.0, 300.0, 999.0].map(|t| clip.reaches(t));
        assert_eq!(reaches(clip(false, 0.0, 1_000.0)), [true, true, true]);
        assert_eq!(reaches(clip(false, 0.0, 300.0)), [true, false, false]);
        assert_eq!(reaches(clip(false, 300.0, 700.0)), [false, true, true]);
        assert_eq!(reaches(clip(true, 500.0, 600.0)), [true, false, true]);
        assert_eq!(reaches(clip(true, 500.0, 5_000.0)), [true, true, true]);
    }

    #[test]
    fn a_note_a_little_before_the_start_is_the_first_note() {
        let event = |tick: f64, pitch: u8, velocity: u8| RecordedEvent {
            tick,
            event: if velocity > 0 {
                MidiEvent::NoteOn { pitch, velocity }
            } else {
                MidiEvent::note_off(pitch)
            },
            overdub: None,
            captured: false,
            step: false,
            slot: true,
        };
        let events = [
            // Too early.
            event(700.0, 50, 100),
            event(760.0, 50, 0),
            // A short tap before the start keeps its length.
            event(900.0, 60, 90),
            event(960.0, 60, 0),
            // The same key two times: the last one counts.
            event(910.0, 62, 80),
            event(930.0, 62, 0),
            event(980.0, 62, 81),
            // Held over the start and over the end.
            event(1_200.0, 62, 0),
            event(1_900.0, 64, 70),
        ];
        let notes = notes_from_recording(
            &early_notes_at_start(&events, 1_000.0, 240.0),
            1_000.0,
            2_000.0,
        );
        let mut notes: Vec<_> = notes
            .iter()
            .map(|n| (n.pitch, n.velocity, n.start, n.length))
            .collect();
        notes.sort_by_key(|n| n.0);
        assert_eq!(
            notes,
            [
                (60, 90, 0.0, 60.0),
                (62, 81, 0.0, 200.0),
                (64, 70, 900.0, 100.0)
            ]
        );
    }

    #[test]
    fn clip_sorts_and_trims_notes() {
        let clip = MidiClip::new(
            vec![
                note(500.0, 100.0, 64),
                note(0.0, 100.0, 60),
                note(900.0, 500.0, 67),
                note(1_000.0, 10.0, 72),
                note(-1.0, 10.0, 50),
            ],
            1_000.0,
            true,
        );
        let starts: Vec<f64> = clip.notes().iter().map(|n| n.start).collect();
        assert_eq!(starts, [0.0, 500.0, 900.0]);
        assert_eq!(clip.notes()[2].length, 100.0);
    }

    #[test]
    fn shorter_length_hides_notes_and_longer_length_shows_them() {
        let clip = MidiClip::new(
            vec![note(0.0, 100.0, 60), note(1_920.0, 960.0, 62)],
            3_840.0,
            true,
        );
        let short = clip.with_length(1_920.0);
        assert_eq!(short.notes(), [note(0.0, 100.0, 60)]);
        assert_eq!(short.hidden_notes(), [note(1_920.0, 960.0, 62)]);
        // An edit of the notes keeps the hidden notes.
        let edited = short.with_notes(vec![note(480.0, 100.0, 64)]);
        assert_eq!(edited.hidden_notes(), short.hidden_notes());
        let long = edited.with_length(3_840.0);
        assert_eq!(
            long.notes(),
            [note(480.0, 100.0, 64), note(1_920.0, 960.0, 62)]
        );
        assert!(long.hidden_notes().is_empty());
        // The file keeps the hidden notes.
        let text = ron::to_string(&short).unwrap();
        let read: MidiClip = ron::from_str(&text).unwrap();
        assert_eq!(read, short);
    }

    #[test]
    fn quantize_moves_starts_to_grid() {
        let clip = MidiClip::new(
            vec![
                note(10.0, 200.0, 60),
                note(230.0, 100.0, 62),
                note(3_830.0, 50.0, 64),
            ],
            3_840.0,
            true,
        );
        let quantized = clip.quantized(240.0);
        let starts: Vec<f64> = quantized.notes().iter().map(|n| n.start).collect();
        // The last note moves to the clip end, so it goes to the start of the next loop.
        assert_eq!(starts, [0.0, 0.0, 240.0]);
        assert_eq!(quantized.notes()[2].length, 100.0);
    }

    #[test]
    fn recording_pairs_note_starts_and_ends() {
        let event = |tick: f64, pitch: u8, velocity: u8| RecordedEvent {
            tick,
            event: if velocity > 0 {
                MidiEvent::NoteOn { pitch, velocity }
            } else {
                MidiEvent::note_off(pitch)
            },
            overdub: None,
            captured: false,
            step: false,
            slot: false,
        };
        let events = [
            event(90.0, 50, 100),
            event(100.0, 60, 90),
            event(150.0, 64, 80),
            event(300.0, 60, 0),
            event(320.0, 70, 0),
            event(400.0, 67, 70),
        ];
        let notes = notes_from_recording(&events, 100.0, 500.0);
        assert_eq!(
            notes,
            [
                Note {
                    start: 0.0,
                    length: 200.0,
                    pitch: 60,
                    velocity: 90,
                    chance: FULL_CHANCE,
                    ..Default::default()
                },
                Note {
                    start: 50.0,
                    length: 350.0,
                    pitch: 64,
                    velocity: 80,
                    chance: FULL_CHANCE,
                    ..Default::default()
                },
                Note {
                    start: 300.0,
                    length: 100.0,
                    pitch: 67,
                    velocity: 70,
                    chance: FULL_CHANCE,
                    ..Default::default()
                },
            ]
        );
    }

    #[test]
    fn note_end_after_loop_wrap_ends_at_range_end() {
        let events = [
            RecordedEvent {
                tick: 3_000.0,
                event: MidiEvent::NoteOn {
                    pitch: 60,
                    velocity: 90,
                },
                overdub: None,
                captured: false,
                step: false,
                slot: false,
            },
            // The loop wrapped: the end comes at a lower position.
            RecordedEvent {
                tick: 100.0,
                event: MidiEvent::note_off(60),
                overdub: None,
                captured: false,
                step: false,
                slot: false,
            },
        ];
        let notes = notes_from_recording(&events, 0.0, 3_840.0);
        assert_eq!(notes.len(), 1);
        assert_eq!((notes[0].start, notes[0].length), (3_000.0, 840.0));
    }

    #[test]
    fn recording_keeps_controller_values() {
        let control = |tick: f64, value: u16| RecordedEvent {
            tick,
            event: MidiEvent::Control {
                kind: ControlKind::PitchBend,
                value,
            },
            overdub: None,
            captured: false,
            step: false,
            slot: false,
        };
        let events = [control(50.0, 1), control(150.0, 9_000), control(600.0, 3)];
        let controls = controls_from_recording(&events, 100.0, 500.0);
        assert_eq!(
            controls,
            [ControlPoint {
                tick: 50.0,
                kind: ControlKind::PitchBend,
                value: 9_000
            }]
        );
    }

    #[test]
    fn controls_stay_in_clip_and_in_range() {
        let point = |tick: f64, kind: ControlKind, value: u16| ControlPoint { tick, kind, value };
        let clip = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_000.0, true).with_controls(vec![
            point(500.0, ControlKind::Cc(1), 300),
            point(0.0, ControlKind::PitchBend, 20_000),
            point(1_000.0, ControlKind::Cc(1), 5),
        ]);
        assert_eq!(
            clip.controls(),
            [
                point(0.0, ControlKind::PitchBend, 16_383),
                point(500.0, ControlKind::Cc(1), 127)
            ]
        );
        assert_eq!(
            clip.control_kinds(),
            [ControlKind::PitchBend, ControlKind::Cc(1)]
        );
        // Note edits keep the controller values.
        assert_eq!(clip.with_notes(Vec::new()).controls().len(), 2);
        let text = ron::to_string(&clip).unwrap();
        assert_eq!(ron::from_str::<MidiClip>(&text).unwrap(), clip);
    }

    #[test]
    fn instrument_kind_labels_round_trip() {
        for kind in InstrumentKind::ALL {
            assert_eq!(InstrumentKind::parse(kind.label()), Some(kind));
        }
    }

    #[test]
    fn quantize_moves_starts_by_strength() {
        let notes = [note(100.0, 200.0, 60), note(1_000.0, 100.0, 62)];
        let full = quantize_notes(&notes, 240.0, 1.0, 0.0, false, 3_840.0);
        assert_eq!(full[0].start, 0.0);
        assert_eq!(full[0].length, 300.0, "the end stays in place");
        assert_eq!(full[1].start, 960.0);
        let half = quantize_notes(&notes, 240.0, 0.5, 0.0, false, 3_840.0);
        assert_eq!(half[0].start, 50.0);
        assert_eq!(half[1].start, 980.0);
    }

    #[test]
    fn quantize_ends_gives_at_least_one_step() {
        let notes = [note(10.0, 50.0, 60), note(230.0, 260.0, 61)];
        let out = quantize_notes(&notes, 240.0, 1.0, 0.0, true, 3_840.0);
        assert_eq!((out[0].start, out[0].length), (0.0, 240.0));
        assert_eq!((out[1].start, out[1].length), (240.0, 240.0));
    }

    #[test]
    fn swing_moves_second_steps_later() {
        let notes = [note(10.0, 50.0, 60), note(250.0, 50.0, 62)];
        let out = quantize_notes(&notes, 240.0, 1.0, 0.5, false, 3_840.0);
        assert_eq!(out[0].start, 0.0);
        assert_eq!(out[1].start, 300.0, "a quarter of a step later");
    }

    #[test]
    fn legato_ends_notes_at_next_start() {
        let notes = [
            note(0.0, 10.0, 60),
            note(0.0, 20.0, 64),
            note(480.0, 10.0, 62),
        ];
        let out = legato_notes(&notes, 960.0);
        let lengths: Vec<f64> = out.iter().map(|n| n.length).collect();
        assert_eq!(lengths, [480.0, 480.0, 480.0]);
    }

    #[test]
    fn humanize_stays_in_limits_and_repeats() {
        let notes: Vec<Note> = (0..50)
            .map(|i| note(f64::from(i) * 20.0, 10.0, 60))
            .collect();
        let a = humanize_notes(&notes, 10.0, 20, 7, 1_000.0);
        assert_eq!(a, humanize_notes(&notes, 10.0, 20, 7, 1_000.0));
        assert_ne!(a, notes);
        for (new, old) in a.iter().zip(&notes) {
            assert!((new.start - old.start).abs() <= 10.0 + 1e-9);
            assert!((i32::from(new.velocity) - 100).abs() <= 20);
            assert!(new.start >= 0.0 && new.start < 1_000.0);
        }
    }

    #[test]
    fn quantize_wraps_start_at_clip_end() {
        let notes = [note(3_830.0, 5.0, 60)];
        let out = quantize_notes(&notes, 240.0, 1.0, 0.0, false, 3_840.0);
        assert_eq!(out[0].start, 0.0);
    }

    #[test]
    fn live_groove_stays_with_edits_and_in_the_file() {
        let groove = crate::ClipGroove {
            groove: crate::song::Groove::swing("Swing", 240.0, 0.75),
            amounts: crate::song::GrooveAmounts::default(),
        };
        let clip = MidiClip::new(
            vec![note(0.0, 10.0, 60), note(240.0, 10.0, 62)],
            960.0,
            true,
        )
        .with_groove(Some(groove.clone()));
        assert_eq!(
            clip.with_notes(clip.notes().to_vec()).groove(),
            Some(&groove)
        );
        assert_eq!(clip.with_length(1_920.0).groove(), Some(&groove));
        let text = ron::to_string(&clip).unwrap();
        let back: MidiClip = ron::from_str(&text).unwrap();
        assert_eq!(back.groove(), Some(&groove));
        let played = std::sync::Arc::new(clip).played();
        assert_eq!(played.notes()[0].start, 0.0);
        // A full swing moves every second step a quarter step later.
        assert_eq!(played.notes()[1].start, 300.0);
    }

    #[test]
    fn with_notes_keeps_length_and_loop() {
        let clip = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_920.0, true);
        let other = clip.with_notes(vec![note(960.0, 100.0, 64), note(5_000.0, 1.0, 65)]);
        assert_eq!(other.length(), 1_920.0);
        assert!(other.looped);
        assert_eq!(other.notes().len(), 1, "a note after the end is removed");
    }
}
