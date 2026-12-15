//! MIDI data: notes, MIDI clips and the instrument of a MIDI track.

use std::path::PathBuf;
use std::sync::Arc;

use crate::plugin::PluginRef;
use serde::{Deserialize, Serialize};
use sounder_core::buffer::AudioBuffer;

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
}

/// A MIDI clip: notes in a range of ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "MidiClipData", into = "MidiClipData")]
pub struct MidiClip {
    notes: Vec<Note>,
    /// The clip length in ticks.
    length: f64,
    /// Tells if the content repeats.
    pub looped: bool,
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
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
        Self {
            notes,
            length,
            looped,
        }
    }

    /// The notes, sorted by start.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The clip length in ticks.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// Give a copy with other notes. The length and the loop do not change.
    pub fn with_notes(&self, notes: Vec<Note>) -> Self {
        Self::new(notes, self.length, self.looped)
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
        Self::new(notes, self.length, self.looped)
    }
}

/// The fields of a MIDI clip in a project file.
///
/// A file gives them through [`MidiClip::new`], which sorts the notes and
/// removes notes outside the clip.
#[derive(Clone, Serialize, Deserialize)]
struct MidiClipData {
    notes: Vec<Note>,
    length: f64,
    looped: bool,
}

impl From<MidiClipData> for MidiClip {
    fn from(data: MidiClipData) -> Self {
        Self::new(data.notes, data.length, data.looped)
    }
}

impl From<MidiClip> for MidiClipData {
    fn from(clip: MidiClip) -> Self {
        Self {
            notes: clip.notes,
            length: clip.length,
            looped: clip.looped,
        }
    }
}

/// Move notes toward the nearest steps of a grid.
///
/// `step` is the grid step in ticks. `strength` is the part of the way to the
/// grid step, from 0 to 1 (1 puts the notes on the grid). With `ends`, the
/// note ends also move. A note end that comes at or before its start gets one
/// step of length. A start that comes at or after `length` (the clip end)
/// goes to 0: the next loop of the clip.
pub fn quantize_notes(
    notes: &[Note],
    step: f64,
    strength: f32,
    ends: bool,
    length: f64,
) -> Vec<Note> {
    if step <= 0.0 {
        return notes.to_vec();
    }
    let strength = f64::from(strength.clamp(0.0, 1.0));
    let toward_grid = |tick: f64| tick + ((tick / step).round() * step - tick) * strength;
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

/// A note event that the engine recorded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordedEvent {
    /// The transport position of the event in ticks.
    pub tick: f64,
    /// The MIDI note number.
    pub pitch: u8,
    /// The velocity from 1 to 127, or 0 for a note end.
    pub velocity: u8,
}

/// Make the notes of a recording from its note events.
///
/// `start` and `end` are the transport positions of the recording in ticks.
/// The note starts are from `start`. A note without an end ends at `end`.
/// Events outside the range are ignored. A note end without a start is ignored.
pub fn notes_from_recording(events: &[RecordedEvent], start: f64, end: f64) -> Vec<Note> {
    let mut open: Vec<(u8, f64, u8)> = Vec::new();
    let mut notes = Vec::new();
    for event in events.iter().filter(|e| e.tick >= start && e.tick < end) {
        if let Some(index) = open.iter().position(|(pitch, ..)| *pitch == event.pitch) {
            let (pitch, on, velocity) = open.remove(index);
            notes.push(Note {
                start: on - start,
                length: event.tick - on,
                pitch,
                velocity,
            });
        }
        if event.velocity > 0 {
            open.push((event.pitch, event.tick, event.velocity));
        }
    }
    for (pitch, on, velocity) in open {
        notes.push(Note {
            start: on - start,
            length: end - on,
            pitch,
            velocity,
        });
    }
    notes
}

/// The kind of instrument on a MIDI track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstrumentKind {
    /// The built-in subtractive synth.
    Synth,
    /// The built-in sampler.
    Sampler,
    /// An external plugin. [`InstrumentModel::plugin`] names it.
    Plugin,
}

impl InstrumentKind {
    /// All built-in kinds, in the order of the menu.
    pub const ALL: [Self; 2] = [Self::Synth, Self::Sampler];

    /// The lower-case name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Synth => "synth",
            Self::Sampler => "sampler",
            Self::Plugin => "plugin",
        }
    }

    /// Read a lower-case name (see [`InstrumentKind::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.label() == text)
    }
}

/// The sample of a sampler.
#[derive(Debug, Clone)]
pub struct SamplerSample {
    /// The audio. Its sample rate is the engine rate of the import.
    pub buffer: Arc<AudioBuffer>,
    /// The source audio file, or `None`.
    pub file: Option<PathBuf>,
}

/// The instrument of a MIDI track.
#[derive(Debug, Clone)]
pub struct InstrumentModel {
    /// The kind of instrument.
    pub kind: InstrumentKind,
    /// The parameter values, in the index order of the instrument.
    pub params: Vec<f32>,
    /// The sample of a sampler, or `None`.
    pub sample: Option<SamplerSample>,
    /// The external plugin of an [`InstrumentKind::Plugin`] instrument, or `None`.
    pub plugin: Option<PluginRef>,
}

impl InstrumentModel {
    /// The name for people: the plugin name or the kind name.
    pub fn name(&self) -> &str {
        match (&self.plugin, self.kind) {
            (Some(plugin), _) => &plugin.name,
            (None, InstrumentKind::Synth) => "Synth",
            (None, InstrumentKind::Sampler) => "Sampler",
            (None, InstrumentKind::Plugin) => "Plugin",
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
        }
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
            pitch,
            velocity,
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
                    velocity: 90
                },
                Note {
                    start: 50.0,
                    length: 350.0,
                    pitch: 64,
                    velocity: 80
                },
                Note {
                    start: 300.0,
                    length: 100.0,
                    pitch: 67,
                    velocity: 70
                },
            ]
        );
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
        let full = quantize_notes(&notes, 240.0, 1.0, false, 3_840.0);
        assert_eq!(full[0].start, 0.0);
        assert_eq!(full[0].length, 300.0, "the end stays in place");
        assert_eq!(full[1].start, 960.0);
        let half = quantize_notes(&notes, 240.0, 0.5, false, 3_840.0);
        assert_eq!(half[0].start, 50.0);
        assert_eq!(half[1].start, 980.0);
    }

    #[test]
    fn quantize_ends_gives_at_least_one_step() {
        let notes = [note(10.0, 50.0, 60), note(230.0, 260.0, 61)];
        let out = quantize_notes(&notes, 240.0, 1.0, true, 3_840.0);
        assert_eq!((out[0].start, out[0].length), (0.0, 240.0));
        assert_eq!((out[1].start, out[1].length), (240.0, 240.0));
    }

    #[test]
    fn quantize_wraps_start_at_clip_end() {
        let notes = [note(3_830.0, 5.0, 60)];
        let out = quantize_notes(&notes, 240.0, 1.0, false, 3_840.0);
        assert_eq!(out[0].start, 0.0);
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
