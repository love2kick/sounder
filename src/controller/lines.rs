//! The length of the lines of the grid (scenes) and of their clips.
//!
//! A line is as long as its longest clip, or as the user set it. The length
//! is the length of a new clip and of a recording. It cuts no clip.

use sounder_engine::TrackId;
use sounder_model::{AudioTimelineClip, LineGrid, MAX_LINE_BARS, SceneModel};

use super::{ClipRef, Controller};

/// The largest part of a bar that a loop can be away from whole bars and still
/// gets whole bars at its load. A cut or a tempo in a file name is rarely exact.
const LOOP_TOLERANCE: f64 = 0.04;

/// Check a length of a line, a new clip or a recording in bars.
pub(super) fn check_line_bars(bars: u32) -> Result<(), String> {
    if (1..=MAX_LINE_BARS).contains(&bars) {
        Ok(())
    } else {
        Err(format!("A length must be 1 to {MAX_LINE_BARS} bars."))
    }
}

/// Give the original tempo that makes a loop whole bars of `bar` ticks long, if
/// it is near them at `tempo`. If not, give `tempo`.
pub(super) fn whole_bar_tempo(clip: &AudioTimelineClip, tempo: f64, bar: f64) -> f64 {
    let bars = AudioTimelineClip {
        warp: Some(tempo),
        ..clip.clone()
    }
    .content_ticks(tempo)
        / bar;
    let whole = bars.round();
    if whole >= 1.0 && (bars - whole).abs() <= LOOP_TOLERANCE {
        tempo * whole / bars
    } else {
        tempo
    }
}

impl Controller {
    /// The ticks of one bar of a line: of its time signature, or that of the song.
    pub fn line_bar_ticks(&self, scene: usize) -> f64 {
        let own = (self.project.scenes().get(scene)).and_then(SceneModel::time_signature);
        f64::from(own.unwrap_or(self.settings.time_signature).ticks_per_bar())
    }

    /// The length in bars of the clip in a slot, or `None` for an empty slot. A
    /// sample without warp has its own speed: its length depends on the tempo of
    /// the line.
    pub fn slot_bars(&self, track: TrackId, scene: usize) -> Option<f64> {
        let slot = self.project.slot(track, scene)?;
        let settings = &self.settings;
        let (tempo, _) = (self.project).line_time(scene, settings.tempo, settings.time_signature);
        Some(slot.clip.length_ticks(tempo) / self.line_bar_ticks(scene))
    }

    /// The bars from one repeat of the clip in a slot to the next, or `None` for a clip without
    /// repeats on the grid of its line.
    pub fn slot_repeat_step(&self, track: TrackId, scene: usize) -> Option<f64> {
        let slot = self.project.slot(track, scene)?;
        slot.line?;
        let settings = &self.settings;
        let (tempo, _) = (self.project).line_time(scene, settings.tempo, settings.time_signature);
        let grid = self.line_grid(scene);
        Some(slot.repeat_plan(tempo, &grid)?.step() / grid.bar)
    }

    /// The length of a line in bars (see [`SceneModel::length_bars`]). A row
    /// without a scene has the length of an empty line.
    pub fn line_bars(&self, scene: usize) -> u32 {
        let settings = &self.settings;
        (self.project).line_bars(scene, settings.tempo, settings.time_signature)
    }

    /// The grid of the clips in a line: its length, its bar and its beat.
    pub fn line_grid(&self, scene: usize) -> LineGrid {
        let settings = &self.settings;
        (self.project)
            .line_place(scene, 0.0, settings.tempo, settings.time_signature)
            .grid
    }

    /// Set the length of a line in bars, or give it the length of its longest
    /// clip (`None`). The clips do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist or the length is out of range.
    pub fn set_scene_bars(&mut self, scene: usize, bars: Option<u32>) -> Result<(), String> {
        bars.map_or(Ok(()), check_line_bars)?;
        self.change_scene(scene, "Line length", |s| s.bars = bars)
    }

    /// Set the length of the clip in a slot in bars of its line. A MIDI clip gets longer
    /// or shorter, an audio clip gets warp and another speed. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or the length is not possible.
    pub fn set_slot_bars(&mut self, track: TrackId, scene: usize, bars: u32) -> Result<(), String> {
        check_line_bars(bars)?;
        let clip = ClipRef::Slot(track, scene);
        let ticks = f64::from(bars) * self.line_bar_ticks(scene);
        if self.slot_mut(track, scene)?.clip.midi().is_some() {
            self.set_midi_clip_length(clip, ticks)
        } else {
            let bar = f64::from(self.settings.time_signature.ticks_per_bar());
            self.set_warp_bars(clip, ticks / bar).map(|_| ())
        }
    }

    /// The bar that a slot recording of a track plays now (from 1) and its
    /// length in bars, or `None` for the length of a recording without one.
    /// Gives `None` if the track does not record into a slot.
    pub fn slot_record_bars(&self, track: TrackId) -> Option<(u32, Option<u32>)> {
        let ticks = self.slot_record_length(track)?;
        let lane = self.session.get(&track)?;
        let bar = self.line_bar_ticks(lane.recording?);
        let length = lane.record_length.map(|l| (l / bar).round() as u32);
        let now = (ticks / bar) as u32 + 1;
        Some((length.map_or(now, |length| now.min(length)), length))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::midi::MidiEvent;
    use sounder_core::time::TimeSignature;
    use sounder_engine::{
        FinishedRecording, InstrumentKind, LaneStatus, LaunchMode, RecordedEvent,
    };
    use sounder_model::{ClipModel, ClipParams, ClipSource, SlotClip, SlotModel, SlotState};

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    const BAR: f64 = 3_840.0;

    /// An audio track, a synth track, a drum track and two lines.
    fn setup() -> (Controller, [TrackId; 3]) {
        let mut c = offline_controller();
        let midi = |kind| NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)));
        let tracks = [
            NewTrack::Audio,
            midi(InstrumentKind::Synth),
            midi(InstrumentKind::Drums),
        ]
        .map(|track| c.add_track(track, None).unwrap());
        c.add_scene("");
        c.add_scene("");
        c.sent.clear();
        (c, tracks)
    }

    fn audio(seconds: f64) -> AudioTimelineClip {
        let frames = (seconds * 48_000.0) as usize;
        AudioTimelineClip::new(ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; frames]]))),
            sample_rate: 48_000,
            params: ClipParams {
                looped: true,
                ..ClipParams::full(frames as u64, 0.0, 48_000.0)
            },
        })
    }

    fn event(tick: f64, pitch: u8, velocity: u8) -> RecordedEvent {
        RecordedEvent {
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
        }
    }

    #[test]
    fn a_new_clip_has_the_length_of_its_line() {
        let (mut c, [sample, synth, drums]) = setup();
        assert_eq!(c.line_bars(0), 4);
        assert_eq!(c.line_bars(9), 4, "a free row");
        c.insert_midi_clip(drums, 0, None).unwrap();
        assert_eq!(c.slot_bars(drums, 0), Some(4.0));
        let slot = c.project().slot(drums, 0).unwrap();
        assert_eq!(slot.mode, LaunchMode::Toggle);
        let steps = slot.clip.midi().unwrap().steps().unwrap();
        assert_eq!(steps.count(4.0 * BAR), 64);

        // The longest clip, also a sample at the tempo of the line.
        c.set_slot_bars(drums, 0, 2).unwrap();
        assert_eq!(c.line_bars(0), 2);
        let clip = SlotModel::new("loop", None, SlotClip::Audio(audio(6.0)));
        c.project.set_slot(sample, 0, Some(clip)).unwrap();
        assert_eq!(c.line_bars(0), 3);
        c.set_scene_tempo(0, Some(60.0)).unwrap();
        assert_eq!(c.line_bars(0), 2);

        // The value of the user, as one undo step. No clip changes.
        c.set_scene_bars(0, Some(1)).unwrap();
        assert_eq!((c.line_bars(0), c.slot_bars(drums, 0)), (1, Some(2.0)));
        c.insert_midi_clip(synth, 0, None).unwrap();
        assert_eq!(c.slot_bars(synth, 0), Some(1.0));
        c.undo().unwrap();
        c.undo().unwrap();
        assert_eq!(c.line_bars(0), 2);
        assert!(c.set_scene_bars(0, Some(0)).is_err());
        assert!(c.set_scene_bars(0, Some(MAX_LINE_BARS + 1)).is_err());
        assert!(c.set_scene_bars(7, None).is_err());
        assert!(c.insert_midi_clip(synth, 0, Some(0)).is_err());

        // The bars are bars of the time signature of the line.
        c.set_scene_signature(1, TimeSignature::new(3, 4)).unwrap();
        c.insert_midi_clip(synth, 1, None).unwrap();
        let clip = c.project().slot(synth, 1).unwrap().clip.midi().cloned();
        assert_eq!(clip.unwrap().length(), 4.0 * 2_880.0);
        assert_eq!(c.line_bars(1), 4);
    }

    #[test]
    fn a_sample_gets_its_length_with_warp() {
        let (mut c, [sample, ..]) = setup();
        let clip = SlotModel::new("loop", None, SlotClip::Audio(audio(3.9)));
        c.project.set_slot(sample, 0, Some(clip)).unwrap();
        c.set_slot_bars(sample, 0, 4).unwrap();
        assert!((c.slot_bars(sample, 0).unwrap() - 4.0).abs() < 1e-3);
        assert!(c.set_slot_bars(sample, 1, 4).is_err(), "an empty slot");

        // A loop near whole bars gets whole bars. A long way from them, it keeps its tempo.
        let near = audio(4.03);
        let tempo = whole_bar_tempo(&near, 120.0, BAR);
        let warped = AudioTimelineClip {
            warp: Some(tempo),
            ..near
        };
        assert!((warped.content_ticks(120.0) - 2.0 * BAR).abs() < 1e-6);
        assert_eq!(whole_bar_tempo(&audio(5.0), 120.0, BAR), 120.0);
        assert_eq!(whole_bar_tempo(&audio(0.5), 120.0, BAR), 120.0);
    }

    /// C-3: the clip of the last notes goes into the graph before the end, and
    /// the final clip has the length of the line and its early first note.
    #[test]
    fn a_recording_with_a_length_makes_its_clip_at_the_end() {
        let (mut c, [_, synth, drums]) = setup();
        c.insert_midi_clip(drums, 0, Some(2)).unwrap();
        c.sent.clear();
        assert!(c.record_line(drums, 0, None).is_err(), "a full slot");
        assert!(c.record_line(synth, 0, Some(0)).is_err());
        c.record_line(synth, 0, None).unwrap();
        let command = c.sent.iter().find(|s| s.starts_with("RecordLine")).unwrap();
        for part in [
            "length: 7680.0",
            "line: 7680.0",
            "bar: 3840.0",
            "count_in: 1",
        ] {
            assert!(command.contains(part), "{command}");
        }

        // The first note comes a little before the start, the last one is held.
        c.add_recorded(synth, event(-100.0, 60, 100));
        c.add_recorded(synth, event(400.0, 60, 0));
        let lane = LaneStatus {
            recording: Some(0),
            record_length: Some(2.0 * BAR),
            ..LaneStatus::default()
        };
        c.session.insert(synth, lane);
        c.settings.playing = true;
        c.settings.position = BAR * 1.2;
        assert_eq!(c.slot_record_bars(synth), Some((2, Some(2))));
        c.prepare_recordings();
        assert!(c.record.prepared.is_empty(), "it is too early");
        c.settings.position = BAR * 1.8;
        c.prepare_recordings();
        assert_eq!(c.record.prepared.len(), 1);
        assert!(
            c.project().slot(synth, 0).is_none(),
            "only the graph has it"
        );
        c.add_recorded(synth, event(BAR * 1.9, 64, 90));

        let playing = LaneStatus {
            playing: Some(0),
            since: 2.0 * BAR,
            ..LaneStatus::default()
        };
        c.session.insert(synth, playing);
        assert_eq!(c.slot_state(synth, 0), SlotState::Recording);
        let end = FinishedRecording {
            slot: 0,
            start: 0.0,
            end: 2.0 * BAR,
            length: 2.0 * BAR,
        };
        c.finish_recording(synth, end);
        assert_eq!(c.slot_state(synth, 0), SlotState::Playing);
        let clip = c.project().slot(synth, 0).unwrap().clip.midi().unwrap();
        assert_eq!(clip.length(), 2.0 * BAR);
        let notes: Vec<_> = clip.notes().iter().map(|n| (n.pitch, n.start)).collect();
        // The recording quantization is 1/16.
        assert_eq!(notes, [(60, 0.0), (64, 7_200.0)]);
        assert!(clip.notes()[1].end() <= 2.0 * BAR + 1e-6, "the end cuts it");
        assert!(c.record.prepared.is_empty() && c.take_recorded_slots() == [(synth, 0)]);
        c.undo().unwrap();
        assert!(c.project().slot(synth, 0).is_none());
    }

    /// C-6: the launch of an agent and of the console does not stop a new clip.
    #[test]
    fn a_launch_command_does_not_stop_a_clip_that_plays() {
        let (mut c, [_, synth, _]) = setup();
        c.insert_midi_clip(synth, 0, None).unwrap();
        assert!(c.launch_slot(synth, 0));
        let playing = LaneStatus {
            playing: Some(0),
            ..LaneStatus::default()
        };
        c.session.insert(synth, playing);
        c.sent.clear();
        assert!(!c.launch_slot(synth, 0));
        assert!(c.sent.is_empty());
        // The trigger mode starts the clip again.
        c.set_slot_mode(synth, 0, LaunchMode::Trigger).unwrap();
        assert!(c.launch_slot(synth, 0));
    }

    #[test]
    fn a_take_without_notes_makes_no_clip_and_a_stop_keeps_the_length() {
        let (mut c, [_, synth, _]) = setup();
        c.take_notices();
        let end = FinishedRecording {
            slot: 1,
            start: 0.0,
            end: BAR,
            length: BAR * 4.0,
        };
        c.record_line(synth, 1, None).unwrap();
        c.finish_recording(synth, end);
        assert!(c.project().slot(synth, 1).is_none());
        let notices = c.take_notices();
        assert!(notices.iter().any(|n| n.text.contains("no notes came")));

        c.record_line(synth, 1, None).unwrap();
        c.add_recorded(synth, event(240.0, 60, 100));
        c.finish_recording(synth, end);
        assert_eq!(c.slot_bars(synth, 1), Some(4.0));
        let clip = c.project().slot(synth, 1).unwrap().clip.midi().unwrap();
        assert_eq!(clip.notes()[0].end(), BAR, "the stop ends the note");
    }
}
