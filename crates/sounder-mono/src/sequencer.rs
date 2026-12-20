//! The note sequencer of Mono: a Mod kit lane in the mode
//! [`LaneMode::Notes`] plays the voice.
//!
//! The lane steps have a note (semitones from the key that plays the lane),
//! a gate length, a velocity, a slide and an accent. The step length is the
//! sync of the lane (a note value) or its free rate. A lane without
//! "retrigger" follows the song position while the transport plays, so the
//! sequence stays on the bars of the song. Else it starts at step 1 with the
//! first key.

use sounder_dsp::TransportInfo;
use sounder_modkit::{Kit, Lane, LaneMode};

/// The tolerance of the step position: a step starts at its exact frame.
const POSITION_EPSILON: f64 = 1e-9;

/// Give the first lane of `kit` in the mode [`LaneMode::Notes`].
pub fn note_lane(kit: &Kit) -> Option<&Lane> {
    kit.lanes()
        .iter()
        .find(|lane| lane.settings.mode == LaneMode::Notes)
}

/// What the sequencer does at one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeqEvent {
    /// Play a note.
    Play {
        /// The key.
        key: u8,
        /// The velocity (0 to 1).
        velocity: f32,
        /// Tells if the step has an accent.
        accent: bool,
        /// Tells if the note slides from the note before (no new envelope start).
        slide: bool,
    },
    /// End the note.
    Release,
}

/// The running state of the note sequencer.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sequencer {
    /// The position in steps from the lane start.
    position: f64,
    /// The step that plays now, `None` before the first step.
    step: Option<usize>,
    /// Tells if a note of the sequencer is held.
    held: bool,
    /// Tells if the held note slides into the next step.
    slide: bool,
    /// The gate length of the held note as a part of its step.
    gate: f64,
}

impl Sequencer {
    /// Start again at step 1 at the next frame.
    pub fn restart(&mut self) {
        *self = Self::default();
    }

    /// Tell if a note of the sequencer is held.
    pub fn is_held(&self) -> bool {
        self.held
    }

    /// Give the step that plays now, if any.
    pub fn step(&self) -> Option<usize> {
        self.step
    }

    /// Run one frame of `lane` with the base key `base` at the transport
    /// `now` and the sample `rate` in Hz. Give the event of the frame.
    pub fn next_event(
        &mut self,
        lane: &Lane,
        base: u8,
        now: &TransportInfo,
        rate: f32,
    ) -> Option<SeqEvent> {
        let settings = &lane.settings;
        let length = lane.length() as f64;
        let sync = f64::from(settings.sync);
        if !settings.retrigger && sync > 0.0 && now.playing {
            self.position = (now.beats / sync).rem_euclid(length);
        }
        // The sum of the frame steps comes a little short of a whole step.
        let position = self.position + POSITION_EPSILON;
        let index = (position as usize).min(lane.length() - 1);
        let part = position - index as f64;
        let steps_per_second = if sync > 0.0 {
            now.tempo / 60.0 / sync
        } else {
            f64::from(settings.rate)
        };
        self.position = (self.position + steps_per_second / f64::from(rate)).rem_euclid(length);

        if self.step != Some(index) {
            self.step = Some(index);
            let step = lane.step(index);
            if step.gate <= 0.0 {
                return self.held.then(|| {
                    self.held = false;
                    SeqEvent::Release
                });
            }
            let slide = self.held && self.slide;
            self.held = true;
            self.slide = step.glide;
            self.gate = f64::from(step.gate);
            let key = (i32::from(base) + i32::from(step.note)).clamp(0, 127) as u8;
            return Some(SeqEvent::Play {
                key,
                velocity: step.velocity,
                accent: step.accent,
                slide,
            });
        }
        if self.held && !self.slide && part >= self.gate {
            self.held = false;
            return Some(SeqEvent::Release);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use sounder_modkit::{LaneDef, LaneSettings, Step};

    use super::*;

    fn lane(steps: Vec<Step>, retrigger: bool) -> Lane {
        Lane::new(&LaneDef {
            settings: LaneSettings {
                length: steps.len() as u8,
                sync: 0.25,
                retrigger,
                mode: LaneMode::Notes,
                ..LaneSettings::default()
            },
            steps,
        })
    }

    /// Give the events of `frames` frames with their frame number.
    fn events(lane: &Lane, transport: TransportInfo, frames: u32) -> Vec<(u32, SeqEvent)> {
        let mut sequencer = Sequencer::default();
        (0..frames)
            .filter_map(|frame| {
                let now = transport.advanced(frame);
                sequencer
                    .next_event(lane, 48, &now, 48_000.0)
                    .map(|e| (frame, e))
            })
            .collect()
    }

    fn play(key: u8, accent: bool, slide: bool) -> SeqEvent {
        SeqEvent::Play {
            key,
            velocity: 0.8,
            accent,
            slide,
        }
    }

    #[test]
    fn steps_play_their_notes_gates_rests_and_slides() {
        // 16th notes at 120 BPM: 6000 frames a step.
        let lane = lane(
            vec![
                Step::note(0, 0.5, false, true),
                Step::note(12, 1.0, true, false),
                Step::note(7, 0.25, false, false),
                Step::new(0.0),
            ],
            true,
        );
        let transport = TransportInfo {
            beats_per_frame: 2.0 / 48_000.0,
            ..TransportInfo::default()
        };
        assert_eq!(
            events(&lane, transport, 24_000),
            [
                (0, play(48, true, false)),
                (3_000, SeqEvent::Release),
                (6_000, play(60, false, false)),
                // The slide holds the note into step 3.
                (12_000, play(55, false, true)),
                (13_500, SeqEvent::Release),
            ]
        );
    }

    #[test]
    fn a_lane_without_retrigger_follows_the_song() {
        let lane = lane(
            vec![
                Step::note(0, 0.5, false, false),
                Step::note(3, 0.5, false, false),
            ],
            false,
        );
        let transport = TransportInfo {
            playing: true,
            beats: 0.25,
            beats_per_frame: 2.0 / 48_000.0,
            ..TransportInfo::default()
        };
        // Beat 0.25 is step 2: the sequence plays the note of step 2 first.
        assert_eq!(events(&lane, transport, 1)[0], (0, play(51, false, false)));
    }
}
