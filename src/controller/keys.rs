//! The keys track: the MIDI track that the computer keyboard and the MIDI
//! input devices play without the arm.
//!
//! The keys track follows the selection. It is a state of the running program,
//! not of the project file. It is not a recording state: only the arm ("●"), a
//! slot recording and the overdub of one clip record. There is one exception.
//! With no armed track, the arrangement recording and the MIDI overdub take the
//! notes of the keys track.
//!
//! The engine gets the state as [`KeysInput`]. While a track records into a
//! slot, the engine gives the live input to that track in place of the keys track.

use sounder_core::midi::Scale;
use sounder_engine::{Command, KeysInput, LaneStatus, Queued, TrackId};
use sounder_model::{ProjectScale, SlotState};

use super::{Controller, NoticeKind};

/// The overdub of one session clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ClipOverdub {
    track: TrackId,
    /// The slot (scene index).
    slot: usize,
    /// Tells if the engine reported the clip as playing or waiting. After that,
    /// a clip that does not play ends the overdub.
    seen: bool,
}

/// The keys track and the overdub of one clip.
#[derive(Debug, Default)]
pub(super) struct KeysState {
    pub(super) track: Option<TrackId>,
    /// Tells if the keys stay on their track when the selection changes.
    pinned: bool,
    /// The keys input of the arrangement recording that runs, or `None`. The
    /// selection does not move the keys during a take.
    take: Option<KeysInput>,
    overdub: Option<ClipOverdub>,
    /// The last state that went to the engine.
    sent: KeysInput,
}

impl KeysState {
    /// Forget the track and the recordings: a new project is open.
    pub(super) fn clear(&mut self) {
        self.track = None;
        self.take = None;
        self.overdub = None;
    }

    /// Forget the last sent state: a new engine starts with the default state.
    pub(super) fn engine_restarted(&mut self) {
        self.sent = KeysInput::default();
    }
}

impl Controller {
    /// The track that the computer keyboard and the MIDI inputs play without
    /// the arm, or `None`.
    pub fn keys_track(&self) -> Option<TrackId> {
        let id = match self.keys.take {
            Some(take) => take.track,
            None => self.keys.track,
        };
        id.filter(|&id| self.project.track(id).is_some_and(|t| t.is_midi()))
    }

    /// Let the computer keyboard and the MIDI inputs play a MIDI track. The
    /// arm of the tracks does not change.
    ///
    /// Pinned keys stay on their track. During an arrangement recording the
    /// keys move when the recording ends.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track.
    pub fn set_keys_track(&mut self, track: TrackId) -> Result<(), String> {
        self.require_midi_track(track)?;
        if !self.keys.pinned || self.keys_track().is_none() {
            self.keys.track = Some(track);
            self.sync_keys();
        }
        Ok(())
    }

    /// Tell if the keys stay on their track when the selection changes.
    pub fn keys_pinned(&self) -> bool {
        self.keys.pinned
    }

    /// Pin the keys to their track, or let them follow the selection again.
    pub fn set_keys_pinned(&mut self, pinned: bool) {
        self.keys.pinned = pinned;
    }

    /// The tracks that the keys play or record now: the track of a slot
    /// recording or of a clip overdub, else the keys track. Then the armed MIDI tracks.
    pub fn live_tracks(&self) -> Vec<TrackId> {
        let midi = || self.project.tracks().iter().filter(|t| t.is_midi());
        let mut live: Vec<TrackId> = midi()
            .filter(|t| self.records_slot(t.id))
            .map(|t| t.id)
            .collect();
        if live.is_empty() {
            let overdub = self.keys.overdub.map(|o| o.track);
            live.extend(overdub.or_else(|| self.keys_track()));
        }
        for track in midi().filter(|t| t.armed) {
            if !live.contains(&track.id) {
                live.push(track.id);
            }
        }
        live
    }

    /// Give the scale that the computer keys can play: the project scale.
    ///
    /// # Errors
    ///
    /// Gives the reason if the project has no scale, or a scale with all notes.
    pub fn keys_scale(&self) -> Result<ProjectScale, &'static str> {
        match self.project.song().scale {
            None => Err("The project has no scale. Choose one with Key in the transport bar."),
            Some(scale) if scale.scale == Scale::Chromatic => {
                Err("The chromatic scale has all notes. Choose another scale.")
            }
            Some(scale) => Ok(scale),
        }
    }

    /// Tell if the keys play the pads of a drum machine now. Each note is then a
    /// pad, also for the other tracks that the keys play.
    pub fn keys_play_pads(&self) -> bool {
        let live = self.live_tracks();
        live.into_iter().any(|id| self.pad_notes(id).is_some())
    }

    /// The track that the window shows without a selection: the keys track or
    /// the first armed track, or `None`.
    pub fn played_track(&self) -> Option<TrackId> {
        self.keys_track().or_else(|| self.armed_track())
    }

    /// Tell if a track records into a slot or waits for the start of the recording.
    fn records_slot(&self, track: TrackId) -> bool {
        self.session.get(&track).is_some_and(|lane| {
            lane.recording.is_some() || matches!(lane.queued, Some(Queued::Record(_)))
        })
    }

    // --- The overdub of one clip ---

    /// The slot (track, scene index) whose clip gets the notes of the keys, or `None`.
    pub fn clip_overdub(&self) -> Option<(TrackId, usize)> {
        self.keys.overdub.map(|o| (o.track, o.slot))
    }

    /// Record the notes of the keys into the MIDI clip of a slot, and only into
    /// this clip. The clip starts at the next grid step if it does not play. The
    /// overdub ends with [`Controller::end_clip_overdub`], or when the clip stops.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no MIDI clip or a slot recording runs.
    pub fn overdub_clip(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.stop_try();
        self.check_slot(track, scene)?;
        let midi = self
            .project
            .slot(track, scene)
            .is_some_and(|slot| slot.clip.midi().is_some());
        if !midi {
            return Err(format!(
                "Scene {} of track {track} has no MIDI clip. Record into the slot first.",
                scene + 1
            ));
        }
        if let Some(busy) = self.session.keys().find(|id| self.records_slot(**id)) {
            return Err(format!(
                "Track {busy} records into a slot. End that recording first."
            ));
        }
        self.end_clip_overdub();
        let state = self.slot_state(track, scene);
        self.keys.overdub = Some(ClipOverdub {
            track,
            slot: scene,
            seen: matches!(state, SlotState::Playing | SlotState::Queued),
        });
        self.sync_keys();
        if !matches!(state, SlotState::Playing | SlotState::Queued) {
            self.press_slot(track, scene);
        }
        Ok(())
    }

    /// Start the overdub of the clip in a slot, or end it if it runs.
    ///
    /// # Errors
    ///
    /// The same as [`Controller::overdub_clip`].
    pub fn toggle_clip_overdub(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        if self.clip_overdub() == Some((track, scene)) {
            self.end_clip_overdub();
            return Ok(());
        }
        self.overdub_clip(track, scene)
    }

    /// End the overdub of one clip. The clip continues to play.
    pub fn end_clip_overdub(&mut self) {
        if let Some(overdub) = self.keys.overdub.take() {
            self.close_overdub_notes(|track| track == overdub.track);
            self.sync_keys();
        }
    }

    /// Follow the session state of a track: a clip that stops ends its overdub.
    pub(super) fn follow_clip_overdub(&mut self, track: TrackId, lane: &LaneStatus) {
        let Some(overdub) = self.keys.overdub.as_mut().filter(|o| o.track == track) else {
            return;
        };
        let runs =
            lane.playing == Some(overdub.slot) || lane.queued == Some(Queued::Launch(overdub.slot));
        if runs {
            overdub.seen = true;
        } else if overdub.seen {
            self.end_clip_overdub();
        }
    }

    /// Move the slot of the clip overdub after a change of the scene rows
    /// (see [`super::scenes::scene_map`]). The overdub of a removed scene ends.
    pub(super) fn remap_clip_overdub(&mut self, map: &[Option<usize>]) {
        if let Some(overdub) = &mut self.keys.overdub {
            match map.get(overdub.slot).copied().flatten() {
                Some(slot) => overdub.slot = slot,
                None => self.keys.overdub = None,
            }
        }
    }

    // --- The recordings of the keys track ---

    /// Fix the keys for an arrangement recording. With no armed track the
    /// recording takes the notes of the keys track, and a notice tells it.
    pub(super) fn start_keys_take(&mut self) {
        let track = self.keys_track();
        let records = !self.project.tracks().iter().any(|t| t.armed);
        self.keys.take = Some(KeysInput {
            track,
            records,
            overdub_slot: None,
        });
        if records {
            let text = match track.and_then(|id| self.project.track(id)) {
                Some(t) => format!(
                    "No track is armed: the recording takes the notes of the keys track {} {}.",
                    t.id, t.name
                ),
                None => "No track is armed and no track has the keys: the recording takes only \
                         the session clips. Arm a track (●) to record it."
                    .to_owned(),
            };
            self.notice(NoticeKind::Info, text);
        }
        self.sync_keys();
    }

    /// Let the keys follow the selection again: the arrangement recording ended.
    pub(super) fn end_keys_take(&mut self) {
        self.keys.take = None;
        self.sync_keys();
    }

    /// Tell if a track records the arrangement take and the MIDI overdub: it
    /// is armed, or it is the keys track and no MIDI track is armed.
    pub(super) fn track_records(&self, track: TrackId) -> bool {
        let input = self.keys_input();
        self.project.track(track).is_some_and(|t| t.armed)
            || (input.records && input.track == Some(track))
    }

    /// The state of the keys for the engine.
    fn keys_input(&self) -> KeysInput {
        let track = self.keys_track();
        let armed_midi = || self.project.tracks().iter().any(|t| t.armed && t.is_midi());
        match (self.keys.overdub, self.keys.take) {
            (Some(overdub), _) => KeysInput {
                track: Some(overdub.track),
                records: false,
                overdub_slot: Some(overdub.slot),
            },
            (None, Some(take)) => KeysInput { track, ..take },
            (None, None) => KeysInput {
                track,
                records: self.overdub() && !armed_midi(),
                overdub_slot: None,
            },
        }
    }

    /// Send the state of the keys to the engine if it changed.
    pub(super) fn sync_keys(&mut self) {
        let input = self.keys_input();
        if input != self.keys.sent {
            self.keys.sent = input;
            self.send(Command::SetKeys(input));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::midi::MidiEvent;
    use sounder_engine::{InstrumentKind, RecordedEvent};
    use sounder_model::{MidiClip, SlotClip, SlotModel};

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    fn midi_track(c: &mut Controller) -> TrackId {
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
        c.add_track(NewTrack::Midi(Some(synth)), None).unwrap()
    }

    fn armed(c: &Controller) -> Vec<TrackId> {
        let tracks = c.project().tracks().iter();
        tracks.filter(|t| t.armed).map(|t| t.id).collect()
    }

    /// The keys input that the controller sent last.
    fn last_sent(c: &Controller) -> &str {
        let mut sent = c.sent.iter().rev();
        sent.find(|s| s.starts_with("SetKeys")).unwrap()
    }

    fn lane(playing: Option<usize>, queued: Option<Queued>) -> LaneStatus {
        LaneStatus {
            playing,
            queued,
            arrangement: playing.is_none(),
            recording: None,
            since: 0.0,
            changed_at: 0.0,
            ..LaneStatus::default()
        }
    }

    fn event(tick: f64, event: MidiEvent, overdub: Option<(usize, f64)>) -> RecordedEvent {
        RecordedEvent {
            tick,
            event,
            overdub,
            captured: overdub.is_none(),
            step: false,
            slot: false,
        }
    }

    const ON: MidiEvent = MidiEvent::NoteOn {
        pitch: 60,
        velocity: 90,
    };

    #[test]
    fn new_and_selected_tracks_get_the_keys_and_no_arm() {
        let mut c = offline_controller();
        let a = midi_track(&mut c);
        let b = midi_track(&mut c);
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        assert_eq!(c.keys_track(), Some(b), "an audio track does not take it");
        assert!(c.set_keys_track(audio).is_err());
        c.set_keys_track(a).unwrap();
        assert_eq!((c.keys_track(), armed(&c)), (Some(a), vec![]));
        assert!(last_sent(&c).contains("Some(TrackId(1))"));
        // Pinned keys stay. An armed track plays too.
        c.set_keys_pinned(true);
        c.set_keys_track(b).unwrap();
        c.set_armed(b, true).unwrap();
        assert_eq!(c.live_tracks(), [a, b]);
        // A track that is gone frees the pinned keys.
        c.remove_track(a).unwrap();
        assert_eq!(c.keys_track(), None);
        c.set_keys_track(b).unwrap();
        assert_eq!(c.keys_track(), Some(b));
    }

    #[test]
    fn a_take_without_an_armed_track_uses_the_keys_track_and_says_so() {
        let mut c = offline_controller();
        let a = midi_track(&mut c);
        let b = midi_track(&mut c);
        c.start_keys_take();
        assert!(c.track_records(b) && !c.track_records(a));
        assert!(c.take_notices().iter().any(|n| n.text.contains("keys")));
        // The selection does not move the keys during the take.
        c.set_keys_track(a).unwrap();
        assert_eq!(c.keys_track(), Some(b));
        c.end_keys_take();
        assert_eq!(c.keys_track(), Some(a));

        c.set_armed(b, true).unwrap();
        c.start_keys_take();
        assert!(c.track_records(b) && !c.track_records(a));
        assert!(c.take_notices().is_empty());
        c.end_keys_take();
    }

    #[test]
    fn the_midi_overdub_uses_the_keys_track_only_without_an_armed_midi_track() {
        let mut c = offline_controller();
        let a = midi_track(&mut c);
        let b = midi_track(&mut c);
        c.set_overdub(true);
        assert!(c.track_records(b));
        c.set_armed(a, true).unwrap();
        assert!(c.track_records(a) && !c.track_records(b));
        assert!(last_sent(&c).contains("records: false"));
    }

    #[test]
    fn a_clip_overdub_records_into_its_clip_and_ends_with_the_clip() {
        let mut c = offline_controller();
        let a = midi_track(&mut c);
        let b = midi_track(&mut c);
        c.add_scene("one");
        c.add_scene("two");
        assert!(c.overdub_clip(a, 1).is_err(), "an empty slot");
        let clip = SlotClip::Midi(Arc::new(MidiClip::new(Vec::new(), 1_920.0, true)));
        c.project
            .set_slot(a, 1, Some(SlotModel::new("loop", None, clip)));
        c.overdub_clip(a, 1).unwrap();
        assert_eq!(c.clip_overdub(), Some((a, 1)));
        assert_eq!((c.keys_track(), armed(&c)), (Some(b), vec![]));
        assert_eq!(c.live_tracks(), [a]);
        assert!(last_sent(&c).contains("overdub_slot: Some(1)"));
        assert!(c.sent.iter().any(|s| s == "PressSlot(TrackId(1), 1)"));

        // An old report before the launch does not end the overdub.
        c.follow_clip_overdub(a, &lane(None, None));
        c.follow_clip_overdub(a, &lane(None, Some(Queued::Launch(1))));
        c.follow_clip_overdub(a, &lane(Some(1), None));
        c.add_recorded(a, event(100.0, ON, Some((1, 100.0))));
        c.add_recorded(a, event(340.0, MidiEvent::note_off(60), Some((1, 340.0))));
        // A new scene above moves the clip.
        c.insert_scene(0).unwrap();
        assert_eq!(c.clip_overdub(), Some((a, 2)));
        assert!(last_sent(&c).contains("overdub_slot: Some(2)"));
        c.follow_clip_overdub(a, &lane(None, None));
        assert_eq!(c.clip_overdub(), None, "the clip stopped");
        assert!(last_sent(&c).contains("overdub_slot: None"));
        // A late event of the engine changes nothing.
        c.add_recorded(a, event(900.0, ON, Some((2, 900.0))));
        c.end_clip_overdub();
        c.set_overdub(true);
        c.set_overdub(false);
        let clip = c.project.slot(a, 2).unwrap().clip.midi().unwrap();
        assert_eq!(clip.notes().len(), 1);
    }
}
