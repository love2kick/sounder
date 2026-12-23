//! The MIDI tools of a clip: note transformations, generators, the clip
//! loop, clip operations and the project scale.
//!
//! The piano roll, the console and (later) the agents use the same calls.
//! Each call is one undo step.

use sounder_core::midi::{OffsetKind, Scale};
use sounder_model::generate::{self, Chords, Euclid, Melody};
use sounder_model::transform::{self, ArpOrder};
use sounder_model::{FULL_CHANCE, MidiClip, Note, ProjectScale};

use super::{ClipRef, Controller};

/// The scale of the tools when the project has no scale: C major.
pub const DEFAULT_SCALE: ProjectScale = ProjectScale {
    root: 0,
    scale: Scale::Major,
};

/// A change of a group of notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteTool {
    /// Move by a number of notes of the project scale.
    TransposeInScale(i32),
    /// Mirror the pitches.
    Invert,
    /// Reverse the notes in time.
    Reverse,
    /// Multiply the time (from the first start) and the lengths by a factor.
    Stretch(f64),
    /// Random changes: time in ticks, velocity, part of the length.
    Humanize {
        /// The largest time change in ticks.
        timing: f64,
        /// The largest velocity change.
        velocity: u8,
        /// The largest length change as a part of the length (0 to 1).
        length: f64,
    },
    /// Play the chord notes one after the other, ticks apart (negative: down).
    Strum(f64),
    /// Make arpeggios of the chords with steps of ticks.
    Arpeggiate(f64, ArpOrder),
    /// Cut each note into parts.
    Chop(usize),
    /// Join touching notes of the same pitch.
    Join,
    /// Velocities in a line from one value to another.
    VelocityRamp(u8, u8),
    /// Move the velocities toward their mean (under 1) or away from it (over 1).
    VelocitySpread(f64),
    /// Give all notes one length in ticks.
    SetLength(f64),
    /// Mute the notes (`true`) or play them again.
    Mute(bool),
    /// Set the chance in percent.
    Chance(u8),
    /// Set the velocity range (-127 to 127).
    VelocityRange(i8),
    /// Set the pitch, pan or decay change for the drum machine.
    Offset(OffsetKind, i8),
}

impl NoteTool {
    /// The name of the tool in the undo history.
    pub fn label(self) -> &'static str {
        match self {
            Self::TransposeInScale(_) => "Transpose in scale",
            Self::Invert => "Invert",
            Self::Reverse => "Reverse",
            Self::Stretch(_) => "Stretch",
            Self::Humanize { .. } => "Humanize",
            Self::Strum(_) => "Strum",
            Self::Arpeggiate(..) => "Arpeggiate",
            Self::Chop(_) => "Chop",
            Self::Join => "Join notes",
            Self::VelocityRamp(..) => "Velocity ramp",
            Self::VelocitySpread(_) => "Velocity spread",
            Self::SetLength(_) => "Note length",
            Self::Mute(_) => "Mute notes",
            Self::Chance(_) => "Chance",
            Self::VelocityRange(_) => "Velocity range",
            Self::Offset(OffsetKind::Pitch, _) => "Drum pitch",
            Self::Offset(OffsetKind::Pan, _) => "Drum pan",
            Self::Offset(OffsetKind::Decay, _) => "Drum decay",
        }
    }

    /// Give the notes after the tool. `seed` sets the random numbers of
    /// "Humanize" and of a random arpeggio.
    pub fn apply(self, notes: &[Note], scale: ProjectScale, seed: u64) -> Vec<Note> {
        let each = |change: &dyn Fn(Note) -> Note| notes.iter().map(|n| change(*n)).collect();
        match self {
            Self::TransposeInScale(steps) => transform::transpose_in_scale(notes, steps, scale),
            Self::Invert => transform::invert(notes),
            Self::Reverse => transform::reverse(notes),
            Self::Stretch(factor) => transform::stretch(notes, factor),
            Self::Humanize {
                timing,
                velocity,
                length,
            } => transform::humanize(notes, timing, velocity, length, seed),
            Self::Strum(ticks) => transform::strum(notes, ticks),
            Self::Arpeggiate(step, ArpOrder::Random(_)) => {
                transform::arpeggiate(notes, step, ArpOrder::Random(seed))
            }
            Self::Arpeggiate(step, order) => transform::arpeggiate(notes, step, order),
            Self::Chop(parts) => transform::chop(notes, parts),
            Self::Join => transform::join(notes),
            Self::VelocityRamp(from, to) => transform::velocity_ramp(notes, from, to),
            Self::VelocitySpread(factor) => transform::velocity_spread(notes, factor),
            Self::SetLength(length) => transform::set_length(notes, length),
            Self::Mute(muted) => each(&|n| Note { muted, ..n }),
            Self::Chance(chance) => each(&|n| Note {
                chance: chance.clamp(1, FULL_CHANCE),
                ..n
            }),
            Self::VelocityRange(range) => each(&|n| Note {
                velocity_range: range,
                ..n
            }),
            Self::Offset(kind, value) => each(&|n| Note {
                offsets: n.offsets.with(kind, value),
                ..n
            }),
        }
    }
}

/// A generator of new notes.
#[derive(Debug, Clone, PartialEq)]
pub enum Generator {
    /// A Euclidean rhythm.
    Euclid(Euclid),
    /// A chord progression in the project scale.
    Chords(Chords),
    /// A random melody in the project scale.
    Melody(Melody),
    /// A bass line on the lowest notes of the chords of another clip.
    Bass {
        /// The clip with the chords.
        source: ClipRef,
        /// The length of one bass note in ticks.
        step: f64,
        /// The number of octaves under the chords.
        octaves: u8,
    },
}

impl Generator {
    /// The name of the generator in the undo history.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Euclid(_) => "Generate rhythm",
            Self::Chords(_) => "Generate chords",
            Self::Melody(_) => "Generate melody",
            Self::Bass { .. } => "Generate bass",
        }
    }
}

/// Put `changed` in the place of `old` in `notes`. Without `old` (`None`),
/// `changed` replaces all notes.
fn replace_group(notes: &[Note], old: Option<&[Note]>, changed: Vec<Note>) -> Vec<Note> {
    let Some(old) = old else {
        return changed;
    };
    let mut result: Vec<Note> = notes.iter().filter(|n| !old.contains(n)).copied().collect();
    result.extend(changed);
    result
}

impl Controller {
    /// The project scale, or C major if the project has no scale.
    pub fn tool_scale(&self) -> ProjectScale {
        self.project.song().scale.unwrap_or(DEFAULT_SCALE)
    }

    /// Set the project scale, or no scale (`None`). One undo step.
    pub fn set_project_scale(&mut self, scale: Option<ProjectScale>) {
        if self.project.song().scale == scale {
            return;
        }
        self.checkpoint("Project scale", None);
        self.project.song_mut().scale = scale.map(|s| ProjectScale {
            root: s.root % 12,
            ..s
        });
    }

    /// Change notes of a MIDI clip with a tool. `group` gives the notes to
    /// change, or `None` for all notes. Give the changed notes. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn apply_note_tool(
        &mut self,
        clip: ClipRef,
        group: Option<&[Note]>,
        tool: NoteTool,
        seed: u64,
    ) -> Result<Vec<Note>, String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let targets = group.map_or_else(|| midi.notes().to_vec(), <[Note]>::to_vec);
        let changed = tool.apply(&targets, self.tool_scale(), seed);
        let notes = replace_group(midi.notes(), group, changed.clone());
        self.replace_midi_clip(clip, midi.with_notes(notes), tool.label());
        // The clip limits the notes: give the notes as the clip has them.
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        Ok(changed
            .into_iter()
            .filter_map(|n| {
                midi.notes()
                    .iter()
                    .find(|m| m.pitch == n.pitch && (m.start - n.start).abs() < 1e-6)
                    .copied()
            })
            .collect())
    }

    /// Fill the range from `start` to `end` ticks of a MIDI clip with
    /// generated notes. With `replace`, the old notes in the range go away.
    /// Give the new notes. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if a clip is not a MIDI clip or the range is empty.
    pub fn generate_notes(
        &mut self,
        clip: ClipRef,
        generator: &Generator,
        start: f64,
        end: f64,
        replace: bool,
    ) -> Result<Vec<Note>, String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let end = end.min(midi.length());
        if end - start < 1.0 {
            return Err("The range is empty.".into());
        }
        let scale = self.tool_scale();
        let new = match generator {
            Generator::Euclid(settings) => generate::euclid(*settings, start, end),
            Generator::Chords(settings) => generate::chords(settings, scale, start),
            Generator::Melody(settings) => generate::melody(*settings, scale, start, end),
            Generator::Bass {
                source,
                step,
                octaves,
            } => {
                let (_, chords) = self
                    .midi_clip(*source)
                    .ok_or("The chord clip is not a MIDI clip.")?;
                let inside: Vec<Note> = chords
                    .notes()
                    .iter()
                    .filter(|n| n.start >= start && n.start < end)
                    .copied()
                    .collect();
                generate::bass(&inside, *step, *octaves)
            }
        };
        let new: Vec<Note> = new.into_iter().filter(|n| n.start < end).collect();
        let mut notes: Vec<Note> = midi
            .notes()
            .iter()
            .filter(|n| !replace || n.start < start || n.start >= end)
            .copied()
            .collect();
        notes.extend(new.iter().copied());
        self.replace_midi_clip(clip, midi.with_notes(notes), generator.label());
        Ok(new)
    }

    /// Set the loop of a MIDI clip: from `start` to `end` ticks. The end is
    /// the clip length. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or the loop is shorter than one tick.
    pub fn set_midi_clip_loop(
        &mut self,
        clip: ClipRef,
        start: f64,
        end: f64,
    ) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        if !(start.is_finite() && end.is_finite()) || end - start < 1.0 || start < 0.0 {
            return Err("The loop end must come after the loop start.".into());
        }
        let bar = f64::from(self.settings.time_signature.ticks_per_bar());
        if end > super::MAX_CLIP_BARS * bar {
            return Err(format!(
                "A clip is at most {} bars long.",
                super::MAX_CLIP_BARS
            ));
        }
        self.resize_midi_clip(clip, midi.with_loop(start, end), "Clip loop");
        Ok(())
    }

    /// Remove the content before the loop start of a MIDI clip: the loop
    /// range becomes the whole clip. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn crop_midi_clip(&mut self, clip: ClipRef) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let start = midi.loop_start();
        let notes: Vec<Note> = midi
            .notes()
            .iter()
            .filter(|n| n.start >= start)
            .map(|n| Note {
                start: n.start - start,
                ..*n
            })
            .collect();
        let controls = midi
            .controls()
            .iter()
            .filter(|c| c.tick >= start)
            .map(|c| sounder_core::midi::ControlPoint {
                tick: c.tick - start,
                ..*c
            })
            .collect();
        let cropped =
            MidiClip::new(notes, midi.length() - start, midi.looped).with_controls(controls);
        self.resize_midi_clip(clip, cropped, "Crop clip");
        Ok(())
    }

    /// Put a copy of the loop range after the end of a MIDI clip: the loop
    /// gets twice as long. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or gets too long.
    pub fn duplicate_midi_loop(&mut self, clip: ClipRef) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let (start, end) = (midi.loop_start(), midi.length());
        let span = end - start;
        let bar = f64::from(self.settings.time_signature.ticks_per_bar());
        if end + span > super::MAX_CLIP_BARS * bar {
            return Err(format!(
                "A clip is at most {} bars long.",
                super::MAX_CLIP_BARS
            ));
        }
        let mut notes = midi.notes().to_vec();
        notes.extend(
            midi.notes()
                .iter()
                .filter(|n| n.start >= start)
                .map(|n| Note {
                    start: n.start + span,
                    ..*n
                }),
        );
        let mut controls = midi.controls().to_vec();
        controls.extend(midi.controls().iter().filter(|c| c.tick >= start).map(|c| {
            sounder_core::midi::ControlPoint {
                tick: c.tick + span,
                ..*c
            }
        }));
        // The longer clip first: then the copies are inside it. The hidden
        // notes after the end move with the end.
        let longer = midi.with_hidden_shifted(span).with_loop(start, end + span);
        let doubled = longer.with_notes(notes).with_controls(controls);
        self.resize_midi_clip(clip, doubled, "Duplicate loop");
        Ok(())
    }

    /// Insert `ticks` of silence at `at` in a MIDI clip, or delete time with
    /// a negative value. The clip length changes by the same amount. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or the new length is too short.
    pub fn shift_midi_time(&mut self, clip: ClipRef, at: f64, ticks: f64) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let length = midi.length() + ticks;
        if length < 1.0 || at < 0.0 || at > midi.length() {
            return Err("The time change does not fit in the clip.".into());
        }
        let notes = transform::shift_time(midi.notes(), at, ticks);
        let label = if ticks >= 0.0 {
            "Insert time"
        } else {
            "Delete time"
        };
        // The hidden notes after the end move with the end.
        let longer = midi
            .with_hidden_shifted(ticks)
            .with_length(length.max(midi.length()));
        let new = longer.with_notes(notes).with_length(length);
        self.resize_midi_clip(clip, new, label);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use sounder_engine::{InstrumentKind, TrackId};

    fn setup() -> (Controller, ClipRef) {
        let mut controller = offline_controller();
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
        let track: TrackId = controller
            .add_track(NewTrack::Midi(Some(synth)), None)
            .unwrap();
        controller.add_scene("one");
        controller.insert_midi_clip(track, 0, Some(1)).unwrap();
        let clip = ClipRef::Slot(track, 0);
        let notes = vec![
            Note::new(0.0, 480.0, 60, 100),
            Note::new(0.0, 480.0, 64, 100),
            Note::new(960.0, 480.0, 67, 100),
        ];
        controller.set_notes(clip, notes, "notes").unwrap();
        (controller, clip)
    }

    fn notes(controller: &Controller, clip: ClipRef) -> Vec<Note> {
        controller.midi_clip(clip).unwrap().1.notes().to_vec()
    }

    #[test]
    fn tool_on_group_changes_only_the_group_and_undo_restores() {
        let (mut controller, clip) = setup();
        let before = notes(&controller, clip);
        let group = [before[2]];
        let changed = controller
            .apply_note_tool(clip, Some(&group), NoteTool::Mute(true), 1)
            .unwrap();
        assert!(changed[0].muted);
        let after = notes(&controller, clip);
        assert_eq!(after.iter().filter(|n| n.muted).count(), 1);
        controller.undo().unwrap();
        assert_eq!(notes(&controller, clip), before);
    }

    #[test]
    fn transpose_uses_the_project_scale() {
        let (mut controller, clip) = setup();
        controller.set_project_scale(Some(ProjectScale {
            root: 9,
            scale: Scale::Minor,
        }));
        controller
            .apply_note_tool(clip, None, NoteTool::TransposeInScale(1), 1)
            .unwrap();
        let pitches: Vec<u8> = notes(&controller, clip).iter().map(|n| n.pitch).collect();
        // A minor: C → D, E → F, G → A.
        assert_eq!(pitches, [62, 65, 69]);
    }

    #[test]
    fn generator_replaces_notes_in_the_range() {
        let (mut controller, clip) = setup();
        let euclid = Generator::Euclid(Euclid {
            steps: 4,
            pulses: 2,
            rotation: 0,
            pitch: 36,
            step: 240.0,
        });
        let new = controller
            .generate_notes(clip, &euclid, 0.0, 960.0, true)
            .unwrap();
        assert_eq!(new.len(), 2);
        let all = notes(&controller, clip);
        assert_eq!(all.len(), 3, "two new notes and the note after the range");
        assert!(all.iter().any(|n| n.pitch == 67));
    }

    #[test]
    fn hidden_notes_move_with_the_clip_end() {
        let (mut controller, clip) = setup();
        // A shorter clip hides the note at 960.
        controller.set_midi_clip_length(clip, 960.0).unwrap();
        controller.duplicate_midi_loop(clip).unwrap();
        let midi = controller.midi_clip(clip).unwrap().1;
        assert_eq!(midi.length(), 1_920.0);
        assert!(midi.notes().iter().all(|n| n.pitch != 67), "still hidden");
        assert_eq!(midi.hidden_notes()[0].start, 1_920.0);

        controller.shift_midi_time(clip, 0.0, 480.0).unwrap();
        let midi = controller.midi_clip(clip).unwrap().1;
        assert_eq!(midi.hidden_notes()[0].start, 2_400.0);
        // A longer clip shows the hidden note after the copied loop.
        controller.set_midi_clip_length(clip, 3_840.0).unwrap();
        let midi = controller.midi_clip(clip).unwrap().1;
        assert!(
            midi.notes()
                .iter()
                .any(|n| n.pitch == 67 && n.start == 2_400.0)
        );
    }

    #[test]
    fn loop_crop_duplicate_and_time_shift() {
        let (mut controller, clip) = setup();
        controller.set_midi_clip_loop(clip, 960.0, 1_920.0).unwrap();
        let midi = controller.midi_clip(clip).unwrap().1;
        assert_eq!((midi.loop_start(), midi.length()), (960.0, 1_920.0));

        controller.duplicate_midi_loop(clip).unwrap();
        let midi = controller.midi_clip(clip).unwrap().1;
        assert_eq!(midi.length(), 2_880.0);
        assert_eq!(midi.loop_start(), 960.0);
        assert!(
            midi.notes()
                .iter()
                .any(|n| n.start == 1_920.0 && n.pitch == 67)
        );

        controller.crop_midi_clip(clip).unwrap();
        let midi = controller.midi_clip(clip).unwrap().1;
        assert_eq!((midi.loop_start(), midi.length()), (0.0, 1_920.0));
        assert_eq!(midi.notes()[0].start, 0.0);
        assert_eq!(midi.notes().len(), 2);

        controller.shift_midi_time(clip, 0.0, 480.0).unwrap();
        let midi = controller.midi_clip(clip).unwrap().1;
        assert_eq!(midi.length(), 2_400.0);
        assert_eq!(midi.notes()[0].start, 480.0);
        controller.shift_midi_time(clip, 0.0, -480.0).unwrap();
        assert_eq!(controller.midi_clip(clip).unwrap().1.notes()[0].start, 0.0);
        assert!(controller.set_midi_clip_loop(clip, 500.0, 400.0).is_err());
    }

    /// B9: the offsets of the drum notes stay with the notes in all edits of
    /// the song and of the clip, and an undo brings the old ones back.
    #[test]
    fn note_offsets_survive_the_edits() {
        use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
        use sounder_core::midi::{NoteOffsets, OffsetKind};

        let mut c = offline_controller();
        let drums = InstrumentChoice::Builtin(sounder_engine::InstrumentKind::Drums);
        let track = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
        let clip = c.insert_timeline_midi_clip(track, 0.0, 7_680.0).unwrap();
        let place = ClipRef::Timeline(clip);
        let notes: Vec<Note> = (0..8)
            .map(|n| Note::new(f64::from(n) * 960.0 + 13.0, 200.0, 36, 100))
            .collect();
        c.set_notes(place, notes, "Notes").unwrap();
        let offsets = NoteOffsets {
            pitch: -7,
            pan: 40,
            decay: -60,
        };
        for (kind, value) in [
            (OffsetKind::Pitch, -7),
            (OffsetKind::Pan, 40),
            (OffsetKind::Decay, -60),
        ] {
            c.apply_note_tool(place, None, NoteTool::Offset(kind, value), 1)
                .unwrap();
        }
        // Each note of the track has the offsets.
        let check = |c: &Controller, count: usize, what: &str| {
            let clips = &c.project().track(track).unwrap().clips;
            let notes: Vec<Note> = clips
                .iter()
                .filter_map(|clip| c.midi_clip(ClipRef::Timeline(clip.id)))
                .flat_map(|(_, midi)| midi.notes().to_vec())
                .collect();
            assert!(notes.len() >= count, "{what}: {} notes", notes.len());
            assert!(notes.iter().all(|n| n.offsets == offsets), "{what}");
        };
        check(&c, 8, "the tool");
        for tool in [
            NoteTool::TransposeInScale(1),
            NoteTool::Reverse,
            NoteTool::Stretch(0.5),
            NoteTool::Humanize {
                timing: 5.0,
                velocity: 5,
                length: 0.1,
            },
            NoteTool::Strum(10.0),
            NoteTool::Chop(2),
            NoteTool::Join,
            NoteTool::SetLength(120.0),
            NoteTool::VelocityRamp(40, 100),
        ] {
            c.apply_note_tool(place, None, tool, 1).unwrap();
            check(&c, 1, tool.label());
            c.undo().unwrap();
        }
        c.quantize_clip(
            place,
            sounder_model::Quantization::Sixteenth,
            1.0,
            0.5,
            true,
        )
        .unwrap();
        check(&c, 8, "quantize");
        c.copy_clip(clip).unwrap();
        c.paste_clip(track, 7_680.0).unwrap();
        check(&c, 16, "paste");
        c.duplicate_clip(clip).unwrap();
        check(&c, 8, "duplicate");
        c.stretch_clip(clip, 0.5).unwrap();
        check(&c, 8, "stretch");
        c.split_clip(clip, 1_920.0).unwrap();
        check(&c, 8, "split");
        c.add_locator(0.0, "A");
        c.add_locator(3_840.0, "B");
        c.duplicate_section(0, 0).unwrap();
        check(&c, 8, "section");
        // The file keeps them too.
        let text = {
            let (file, _) = c.document(None);
            file.to_text().unwrap()
        };
        let loaded = sounder_model::ProjectFile::from_text(&text)
            .unwrap()
            .into_project(None);
        c.project = loaded.project;
        check(&c, 8, "file");
        c.duplicate_track(track).unwrap();
        c.delete_range(&[track], 0.0, 1e9);
        c.undo().unwrap();
        check(&c, 8, "undo");
    }
}
