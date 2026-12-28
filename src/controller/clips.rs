//! The properties of one clip for the clip editor: name, color, length and
//! the play position, and new empty MIDI clips on the timeline.

use std::sync::Arc;

use sounder_core::level::db_to_gain;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::TrackId;
use sounder_model::{
    AudioTimelineClip, ClipId, MIN_CLIP_TICKS, MidiArrangementClip, MidiClip, SlotClip,
    StepSettings, TimelineContent,
};

use super::undo::Step;
use super::{ClipRef, Controller};

/// The longest MIDI clip that the clip editor makes, in bars.
pub const MAX_CLIP_BARS: f64 = 1_024.0;

impl Controller {
    /// The name of a clip, or `None` if the clip does not exist.
    pub fn clip_name(&self, clip: ClipRef) -> Option<&str> {
        match clip {
            ClipRef::Timeline(id) => self.project.clip(id).map(|(_, c)| c.name.as_str()),
            ClipRef::Slot(track, scene) => self.project.slot(track, scene).map(|s| s.name.as_str()),
        }
    }

    /// The color index of a clip, or `None` for the color of its track.
    pub fn clip_color(&self, clip: ClipRef) -> Option<u8> {
        match clip {
            ClipRef::Timeline(id) => self.project.clip(id).and_then(|(_, c)| c.color),
            ClipRef::Slot(track, scene) => self.project.slot(track, scene).and_then(|s| s.color),
        }
    }

    /// Give a clip a new name. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist or the name is empty.
    pub fn rename_clip(&mut self, clip: ClipRef, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A clip name cannot be empty.".to_owned());
        }
        self.require_clip(clip)?;
        self.checkpoint("Rename clip", None);
        self.change_clip_fields(clip, |clip_name, _| *clip_name = name.to_owned());
        Ok(())
    }

    /// Give a clip a color index, or the color of its track (`None`). One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn set_clip_color(&mut self, clip: ClipRef, color: Option<u8>) -> Result<(), String> {
        self.require_clip(clip)?;
        self.checkpoint("Clip color", None);
        self.change_clip_fields(clip, |_, clip_color| *clip_color = color);
        Ok(())
    }

    /// Set the gain of the audio clip of a slot in dB (from -70 to 24). One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_gain(&mut self, track: TrackId, scene: usize, db: f32) -> Result<(), String> {
        let gain = db_to_gain(db.clamp(-70.0, 24.0));
        let is_audio = self
            .project
            .slot(track, scene)
            .is_some_and(|slot| matches!(slot.clip, SlotClip::Audio(_)));
        if !is_audio {
            return Err("The slot has no audio clip.".into());
        }
        self.edit(Step::graph("Clip gain"), |project| {
            if let Some(slot) = project.slot_mut(track, scene)
                && let SlotClip::Audio(audio) = &mut slot.clip
            {
                audio.clip.params.gain = gain;
            }
        });
        Ok(())
    }

    /// Put `slot` into a slot without an undo step, for the tests of other modules.
    #[cfg(test)]
    pub(crate) fn set_slot_for_test(
        &mut self,
        track: TrackId,
        scene: usize,
        slot: sounder_model::SlotModel,
    ) {
        self.project.set_slot(track, scene, Some(slot)).unwrap();
        self.rebuild_graph();
    }

    /// Add an audio track with `clip` on its timeline without an undo step,
    /// for the tests of other modules. Give the clip ID.
    #[cfg(test)]
    pub(crate) fn add_audio_clip_for_test(
        &mut self,
        clip: sounder_model::ClipModel,
    ) -> sounder_model::ClipId {
        let track = self.project.add_audio_track("audio", None, clip);
        self.rebuild_graph();
        self.project.track(track).expect("the new track").clips[0].id
    }

    /// Set the length of a MIDI clip in ticks. One undo step.
    ///
    /// The notes after the new end stay hidden in the clip. A longer length
    /// shows them again. A timeline clip that does not loop gets the new
    /// length on the timeline too. A looped timeline clip keeps its length on
    /// the timeline and repeats the new content.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or the length is not
    /// from [`MIN_CLIP_TICKS`] ticks to [`MAX_CLIP_BARS`] bars.
    pub fn set_midi_clip_length(&mut self, clip: ClipRef, length: f64) -> Result<(), String> {
        let bar = f64::from(self.settings.time_signature.ticks_per_bar());
        if !length.is_finite() || length < MIN_CLIP_TICKS || length > MAX_CLIP_BARS * bar {
            return Err(format!(
                "A clip length must be from {MIN_CLIP_TICKS} ticks to {MAX_CLIP_BARS} bars."
            ));
        }
        let (_, old) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        self.resize_midi_clip(clip, old.with_length(length), "Clip length");
        Ok(())
    }

    /// Put a new version of a MIDI clip in its place, also when its length
    /// changes. One undo step named `label`.
    ///
    /// A timeline clip that does not loop gets the new length on the
    /// timeline too. A looped timeline clip keeps its length on the timeline
    /// and repeats the new content.
    pub(super) fn resize_midi_clip(&mut self, clip: ClipRef, new: MidiClip, label: &str) {
        let length = new.length();
        let new = Arc::new(new);
        self.checkpoint(label, None);
        match clip {
            ClipRef::Timeline(id) => {
                self.project.change_clip(id, |timeline| {
                    if let TimelineContent::Midi(midi) = &mut timeline.content {
                        if !new.looped {
                            midi.length = (length - midi.offset).max(MIN_CLIP_TICKS);
                        }
                        midi.clip = Arc::clone(&new);
                    }
                });
                self.rebuild_graph();
            }
            ClipRef::Slot(track, scene) => {
                if let Some(slot) = self.project.slot_mut(track, scene) {
                    slot.clip = SlotClip::Midi(new);
                }
                self.rebuild_graph_with_edits(&[(track, scene)]);
            }
        }
    }

    /// Make an empty MIDI clip on the timeline of a MIDI track at `at` ticks.
    /// The clip is `length` ticks long, at least one 1/16 note. A clip on a
    /// drum track gets step view settings of 1/16 steps. One undo step. Give
    /// the clip ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track.
    pub fn insert_timeline_midi_clip(
        &mut self,
        track: TrackId,
        at: f64,
        length: f64,
    ) -> Result<ClipId, String> {
        self.require_midi_track(track)?;
        let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
        let length = length.max(sixteenth);
        let mut clip = MidiClip::new(Vec::new(), length, false);
        if self.pad_notes(track).is_some() {
            clip = clip.with_steps(Vec::new(), length, StepSettings::new(sixteenth));
        }
        self.checkpoint("Insert MIDI clip", None);
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::new(clip),
            start: at.max(0.0),
            length,
            offset: 0.0,
        });
        let id = self
            .project
            .add_clip(track, "MIDI clip", None, content)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        self.rebuild_graph();
        Ok(id)
    }

    /// The MIDI clip that a track plays now: a clip of the Session view or of
    /// the arrangement, or `None`.
    pub fn playing_midi_clip(&self, track: TrackId) -> Option<ClipRef> {
        let model = self.project.track(track)?;
        let position = self.play_position();
        let slot = self.lane_status(track).and_then(|lane| lane.playing);
        let slot = slot.map(|scene| ClipRef::Slot(track, scene));
        let timeline = model.clips.iter().find(|clip| {
            matches!(&clip.content, TimelineContent::Midi(midi)
                if (midi.start..midi.start + midi.length).contains(&position))
        });
        let timeline = timeline.map(|clip| ClipRef::Timeline(clip.id));
        let mut plays = slot.into_iter().chain(timeline);
        plays.find(|&clip| self.clip_play_position(clip).is_some())
    }

    /// The play position in the content of a clip in ticks, or `None` if the
    /// clip does not play now.
    ///
    /// A slot clip plays while the transport runs and its track plays the
    /// slot. A timeline clip plays while the play head is inside it and its
    /// track plays the arrangement. For a timeline audio clip the position is
    /// on the beat axis of its source, as in the warp view.
    pub fn clip_play_position(&self, clip: ClipRef) -> Option<f64> {
        if !self.settings.playing {
            return None;
        }
        let position = self.play_position();
        match clip {
            ClipRef::Slot(track, scene) => {
                let lane = self.lane_status(track)?;
                if lane.arrangement || lane.playing != Some(scene) {
                    return None;
                }
                let slot = self.project.slot(track, scene)?;
                let elapsed = position - lane.since;
                if let Some(plan) = slot.repeat_plan(self.play_tempo(), &self.line_grid(scene)) {
                    return plan.position(elapsed);
                }
                let (length, loop_start) = match &slot.clip {
                    SlotClip::Midi(midi) => (midi.length(), midi.loop_start()),
                    SlotClip::Audio(audio) => (audio.content_ticks(self.play_tempo()), 0.0),
                };
                content_tick(elapsed, length, loop_start, slot.clip.looped())
            }
            ClipRef::Timeline(id) => {
                let (track, timeline) = self.project.clip(id)?;
                if self
                    .lane_status(track)
                    .is_some_and(|lane| !lane.arrangement)
                {
                    return None;
                }
                let midi = match &timeline.content {
                    TimelineContent::Midi(midi) => midi,
                    TimelineContent::Audio(audio) => {
                        let inside = position - timeline.start();
                        if !(0.0..timeline.length(self.settings.tempo)).contains(&inside) {
                            return None;
                        }
                        return audio_content_tick(audio, inside, self.settings.tempo);
                    }
                };
                let inside = position - midi.start;
                if !(0.0..midi.length).contains(&inside) {
                    return None;
                }
                content_tick(
                    inside + midi.offset,
                    midi.clip.length(),
                    midi.clip.loop_start(),
                    midi.clip.looped,
                )
            }
        }
    }

    /// Check that a clip exists.
    fn require_clip(&self, clip: ClipRef) -> Result<(), String> {
        let exists = match clip {
            ClipRef::Timeline(id) => self.project.clip(id).is_some(),
            ClipRef::Slot(track, scene) => self.project.slot(track, scene).is_some(),
        };
        if exists {
            Ok(())
        } else {
            Err("The clip does not exist.".to_owned())
        }
    }

    /// Change the name and the color of a clip that exists.
    fn change_clip_fields(
        &mut self,
        clip: ClipRef,
        change: impl FnOnce(&mut String, &mut Option<u8>),
    ) {
        match clip {
            ClipRef::Timeline(id) => {
                self.project
                    .change_clip(id, |c| change(&mut c.name, &mut c.color));
            }
            ClipRef::Slot(track, scene) => {
                if let Some(slot) = self.project.slot_mut(track, scene) {
                    change(&mut slot.name, &mut slot.color);
                }
            }
        }
    }
}

/// Give the position of a timeline audio clip on the beat axis of its source
/// (tick 0 is the first source frame) from `inside` ticks since the clip
/// start. A reversed clip gives `None`: its position runs backwards.
fn audio_content_tick(audio: &AudioTimelineClip, inside: f64, tempo: f64) -> Option<f64> {
    let params = &audio.clip.params;
    if params.reverse {
        return None;
    }
    let tick = |frame: u64| audio.tick_of(frame as f64, tempo);
    let first = tick(params.source_start);
    let content = tick(params.source_end) - first;
    let offset = if params.looped {
        tick(params.source_start + params.loop_offset) - first
    } else {
        0.0
    };
    content_tick(inside + offset, content, 0.0, params.looped).map(|t| first + t)
}

/// Give the position in the content of a clip from the time since its
/// start: the position repeats in a looped clip. Give `None` before the start
/// and after the end of a clip that does not loop.
fn content_tick(elapsed: f64, length: f64, loop_start: f64, looped: bool) -> Option<f64> {
    if elapsed < 0.0 || length <= 0.0 {
        return None;
    }
    if looped {
        let span = (length - loop_start).max(1.0);
        Some(if elapsed < length {
            elapsed
        } else {
            loop_start + (elapsed - length) % span
        })
    } else {
        (elapsed < length).then_some(elapsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use sounder_engine::InstrumentKind;
    use sounder_model::{FULL_CHANCE, Note};

    fn note(start: f64, pitch: u8) -> Note {
        Note {
            start,
            length: 240.0,
            pitch,
            velocity: 100,
            chance: FULL_CHANCE,
            ..Default::default()
        }
    }

    #[test]
    fn content_tick_repeats_in_a_loop_and_ends_without_one() {
        assert_eq!(content_tick(4_000.0, 3_840.0, 0.0, true), Some(160.0));
        assert_eq!(content_tick(4_000.0, 3_840.0, 0.0, false), None);
        assert_eq!(content_tick(100.0, 3_840.0, 0.0, false), Some(100.0));
        assert_eq!(content_tick(-1.0, 3_840.0, 0.0, true), None);
        // A loop from 1920: the second pass starts at 1920.
        assert_eq!(content_tick(4_000.0, 3_840.0, 1_920.0, true), Some(2_080.0));
    }

    #[test]
    fn clip_length_hides_notes_and_undo_gives_them_back() {
        let mut controller = offline_controller();
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
        let track = controller
            .add_track(NewTrack::Midi(Some(synth)), None)
            .unwrap();
        controller.add_scene("one");
        controller.insert_midi_clip(track, 0, Some(1)).unwrap();
        let clip = ClipRef::Slot(track, 0);
        controller
            .set_notes(clip, vec![note(0.0, 60), note(1_920.0, 62)], "Add")
            .unwrap();
        controller.set_midi_clip_length(clip, 1_920.0).unwrap();
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert_eq!(midi.notes().len(), 1);
        assert_eq!(midi.hidden_notes().len(), 1);
        controller.set_midi_clip_length(clip, 7_680.0).unwrap();
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert_eq!(midi.notes().len(), 2);
        assert_eq!(midi.length(), 7_680.0);
        controller.undo().unwrap();
        controller.undo().unwrap();
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert_eq!(midi.length(), 3_840.0);
        assert!(controller.set_midi_clip_length(clip, 0.0).is_err());
    }

    #[test]
    fn audio_content_tick_follows_the_source_and_the_loop() {
        use sounder_model::{ClipModel, ClipParams, ClipSource};
        // 48 000 frames at 48 kHz and 120 BPM: one second, two quarter notes.
        let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 48_000]]);
        let mut clip = AudioTimelineClip::new(ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: ClipParams::full(48_000, 0.0, 48_000.0),
        });
        let quarter = f64::from(TICKS_PER_QUARTER);
        assert_eq!(audio_content_tick(&clip, 100.0, 120.0), Some(100.0));
        assert_eq!(audio_content_tick(&clip, 2.5 * quarter, 120.0), None);
        clip.clip.params.looped = true;
        clip.clip.params.loop_length = 4.0 * quarter;
        let tick = audio_content_tick(&clip, 2.5 * quarter, 120.0).unwrap();
        assert!((tick - 0.5 * quarter).abs() < 1e-6);
        clip.clip.params.reverse = true;
        assert_eq!(audio_content_tick(&clip, 100.0, 120.0), None);
    }

    #[test]
    fn slot_gain_needs_an_audio_clip_and_undoes() {
        use sounder_model::{ClipModel, ClipParams, ClipSource, SlotModel};
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        controller.add_scene("1");
        assert!(controller.set_slot_gain(track, 0, -6.0).is_err());
        let buffer = sounder_core::buffer::AudioBuffer::new(44_100, vec![vec![0.0; 100]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 44_100,
            params: ClipParams::full(100, 0.0, 44_100.0),
        };
        let slot = SlotModel::new("loop", None, SlotClip::Audio(clip.into()));
        controller.project.set_slot(track, 0, Some(slot)).unwrap();
        let gain = |c: &Controller| match &c.project().slot(track, 0).unwrap().clip {
            SlotClip::Audio(audio) => audio.clip.params.gain,
            SlotClip::Midi(_) => 0.0,
        };
        controller.set_slot_gain(track, 0, -6.0).unwrap();
        assert!((gain(&controller) - 0.501).abs() < 0.001);
        controller.undo().unwrap();
        assert_eq!(gain(&controller), 1.0);
    }

    #[test]
    fn rename_color_and_timeline_insert() {
        let mut controller = offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let id = controller
            .insert_timeline_midi_clip(track, 7_680.0, 1_920.0)
            .unwrap();
        let clip = ClipRef::Timeline(id);
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert!(midi.steps().is_some(), "a drum clip gets steps");
        assert_eq!(controller.clip_name(clip), Some("MIDI clip"));
        controller.rename_clip(clip, " Beat ").unwrap();
        controller.set_clip_color(clip, Some(3)).unwrap();
        assert_eq!(controller.clip_name(clip), Some("Beat"));
        assert_eq!(controller.clip_color(clip), Some(3));
        assert!(controller.rename_clip(clip, "  ").is_err());
        controller.undo().unwrap();
        assert_eq!(controller.clip_color(clip), None);
        // A timeline clip that does not loop gets the new length on the timeline.
        controller.set_midi_clip_length(clip, 1_920.0).unwrap();
        let length = match &controller.project().clip(id).unwrap().1.content {
            TimelineContent::Midi(midi) => midi.length,
            TimelineContent::Audio(_) => 0.0,
        };
        assert_eq!(length, 1_920.0);
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        assert!(
            controller
                .insert_timeline_midi_clip(audio, 0.0, 1_920.0)
                .is_err()
        );
    }
}
