//! Note repeat: the held live notes of a track play again at each grid step.
//!
//! Only the live input repeats (the MIDI input, the computer keyboard and
//! the drum pads of the window). The notes of the clips go past it, so a
//! drum pattern plays as written while the user repeats a pad over it.

use sounder_core::midi::MidiEvent;

use crate::clip::TransportFrame;
use crate::midi::{NoteBuffer, NoteTag};

/// The largest number of held notes that repeat.
const HELD_NOTES: usize = 16;

/// The note repeat of one track.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoteRepeat {
    /// The step length in ticks. 0 turns the repeat off.
    rate: f64,
    /// The held notes: pitch, velocity and tag.
    held: [(u8, u8, NoteTag); HELD_NOTES],
    held_len: usize,
    /// The grid step of the last note, or `None` before the first step.
    index: Option<i64>,
    /// The frames until the next repeat while the transport is stopped, or
    /// `None` before the first frame after a press.
    countdown: Option<f64>,
}

impl Default for NoteRepeat {
    fn default() -> Self {
        Self {
            rate: 0.0,
            held: [(0, 0, NoteTag::default()); HELD_NOTES],
            held_len: 0,
            index: None,
            countdown: None,
        }
    }
}

impl NoteRepeat {
    /// Set the step length in ticks. 0 or less turns the repeat off.
    pub(crate) fn set_rate(&mut self, rate: f64) {
        self.rate = rate.max(0.0);
        if self.rate == 0.0 {
            self.held_len = 0;
            self.index = None;
        }
    }

    /// Give a live event to the track: it plays at once, and a held note
    /// repeats with the tag of `out` while the repeat is on.
    pub(crate) fn live(&mut self, event: MidiEvent, out: &mut NoteBuffer) {
        out.push(event);
        if self.rate == 0.0 {
            return;
        }
        match event {
            MidiEvent::NoteOn { pitch, velocity } if velocity > 0 => {
                self.release(pitch);
                if self.held_len < HELD_NOTES {
                    self.held[self.held_len] = (pitch, velocity, out.tag());
                    self.held_len += 1;
                }
            }
            MidiEvent::NoteOn { pitch, .. } | MidiEvent::NoteOff { pitch, .. } => {
                self.release(pitch)
            }
            MidiEvent::Control { .. } => {}
        }
    }

    /// Remove a held note.
    fn release(&mut self, pitch: u8) {
        if let Some(index) = self.held[..self.held_len]
            .iter()
            .position(|&(p, ..)| p == pitch)
        {
            self.held.copy_within(index + 1..self.held_len, index);
            self.held_len -= 1;
        }
        if self.held_len == 0 {
            self.index = None;
            self.countdown = None;
        }
    }

    /// Tell if the repeat has nothing to do: no held note and no step to end.
    pub(crate) fn is_idle(&self) -> bool {
        self.held_len == 0 && self.index.is_none() && self.countdown.is_none()
    }

    /// Play the held notes again at each grid step while the transport plays,
    /// or each step length from the press while it is stopped. Call it once for
    /// each frame, after the live events of the frame.
    pub(crate) fn process(&mut self, transport: &TransportFrame, out: &mut NoteBuffer) {
        if self.held_len == 0 {
            self.index = None;
            self.countdown = None;
            return;
        }
        if !transport.playing {
            self.index = None;
            let step = (self.rate * transport.samples_per_tick).max(1.0);
            // The first frame after a press does not repeat: the press played it.
            let left = self.countdown.map_or(step, |left| left - 1.0);
            if left <= 0.0 {
                self.repeat_held(out);
                self.countdown = Some(step);
            } else {
                self.countdown = Some(left);
            }
            return;
        }
        self.countdown = None;
        let index = (transport.position / self.rate).floor() as i64;
        // The first step after a key press does not repeat: the press played it.
        if self.index.is_some_and(|last| last != index) {
            self.repeat_held(out);
        }
        self.index = Some(index);
    }

    /// End and start each held note again.
    fn repeat_held(&self, out: &mut NoteBuffer) {
        for &(pitch, velocity, tag) in &self.held[..self.held_len] {
            out.set_tag(tag);
            out.note_off(pitch);
            out.note_on(pitch, velocity);
        }
        out.set_tag(NoteTag::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sixteenth note at 960 ticks for each quarter note.
    const STEP: f64 = 240.0;

    fn frame(position: f64, playing: bool) -> TransportFrame {
        TransportFrame {
            playing,
            position,
            generation: 0,
            samples_per_tick: 1.0,
            loop_start: None,
            read_ahead: 0.0,
            tempo_generation: 0,
        }
    }

    fn note_ons(buffer: &NoteBuffer) -> Vec<u8> {
        buffer
            .events()
            .iter()
            .filter_map(|e| match *e {
                MidiEvent::NoteOn { pitch, .. } => Some(pitch),
                _ => None,
            })
            .collect()
    }

    /// Run the repeat from tick `from` to `to` in steps of 10 ticks and count the note starts.
    fn starts(repeat: &mut NoteRepeat, from: f64, to: f64, playing: bool) -> usize {
        let mut count = 0;
        let mut position = from;
        while position < to {
            let mut out = NoteBuffer::default();
            repeat.process(&frame(position, playing), &mut out);
            count += note_ons(&out).len();
            position += 10.0;
        }
        count
    }

    #[test]
    fn held_note_repeats_at_each_step_while_playing() {
        let mut repeat = NoteRepeat::default();
        repeat.set_rate(STEP);
        let mut out = NoteBuffer::default();
        repeat.live(
            MidiEvent::NoteOn {
                pitch: 36,
                velocity: 90,
            },
            &mut out,
        );
        assert_eq!(note_ons(&out), [36]);
        // The press at tick 0 played step 0. Steps 1 to 3 repeat.
        assert_eq!(starts(&mut repeat, 0.0, 4.0 * STEP, true), 3);
        let mut out = NoteBuffer::default();
        repeat.live(MidiEvent::note_off(36), &mut out);
        assert_eq!(starts(&mut repeat, 4.0 * STEP, 8.0 * STEP, true), 0);
    }

    #[test]
    fn repeat_runs_while_stopped_and_not_when_off() {
        let mut repeat = NoteRepeat::default();
        repeat.set_rate(STEP);
        let on = MidiEvent::NoteOn {
            pitch: 38,
            velocity: 100,
        };
        repeat.live(on, &mut NoteBuffer::default());
        // Stopped: one step is 240 frames (one tick is one frame here), one call is one frame.
        let mut count = 0;
        for _ in 0..1_000 {
            let mut out = NoteBuffer::default();
            repeat.process(&frame(0.0, false), &mut out);
            count += note_ons(&out).len();
        }
        assert_eq!(count, 4);
        repeat.set_rate(0.0);
        repeat.live(on, &mut NoteBuffer::default());
        assert_eq!(starts(&mut repeat, 0.0, 4.0 * STEP, true), 0);
    }

    #[test]
    fn two_pads_repeat_together() {
        let mut repeat = NoteRepeat::default();
        repeat.set_rate(STEP);
        for pitch in [36, 42] {
            repeat.live(
                MidiEvent::NoteOn {
                    pitch,
                    velocity: 100,
                },
                &mut NoteBuffer::default(),
            );
        }
        assert_eq!(starts(&mut repeat, 0.0, 2.0 * STEP, true), 2);
    }
}
