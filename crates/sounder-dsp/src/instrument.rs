//! The instrument interface and the voice allocation of polyphonic instruments.
//!
//! An instrument gets note events and makes a stereo signal. The interface is
//! small on purpose: a later phase puts it into a general device interface.

use crate::envelope::Adsr;

/// A sound source that notes play.
///
/// All methods run in the audio thread: they must not allocate, lock or do I/O.
pub trait Instrument: Send {
    /// Start a note. `velocity` is from 1 to 127.
    fn note_on(&mut self, pitch: u8, velocity: u8);

    /// End a note. The release stage starts.
    fn note_off(&mut self, pitch: u8);

    /// End all notes: the release stage starts for all voices.
    fn release_all(&mut self);

    /// Change parameter `index`. An index out of range does nothing.
    fn set_param(&mut self, index: usize, value: f32);

    /// Give the next left and right sample.
    fn next_frame(&mut self) -> (f32, f32);
}

/// The note state of one voice.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NoteState {
    /// The note that the voice plays or played last.
    pub note: u8,
    /// The gain from the velocity.
    pub velocity: f32,
    /// Tells if the key is down.
    pub held: bool,
    /// The start order: a higher value is a newer note.
    pub age: u64,
    /// A note that waits for the fast release of a stolen voice: pitch, velocity, held.
    pub pending: Option<(u8, u8, bool)>,
    /// The amplitude envelope.
    pub amp: Adsr,
}

impl NoteState {
    pub(crate) fn new(amp: Adsr) -> Self {
        Self {
            note: 0,
            velocity: 0.0,
            held: false,
            age: 0,
            pending: None,
            amp,
        }
    }

    /// Tell if the voice is free for a new note.
    pub(crate) fn is_free(&self) -> bool {
        self.amp.is_idle() && self.pending.is_none()
    }
}

/// One voice of a polyphonic instrument.
pub(crate) trait Voice {
    /// The note state.
    fn state(&self) -> &NoteState;

    /// The note state, for a change.
    fn state_mut(&mut self) -> &mut NoteState;

    /// Prepare the voice for a new note that starts from silence.
    fn reset(&mut self);

    /// Tell if a new press of the same note can continue in the same voice.
    /// A sampler restarts its sample and needs a fast release first.
    const RETRIGGER_IN_PLACE: bool;
}

/// Give the gain for a velocity from 1 to 127.
pub(crate) fn velocity_gain(velocity: u8) -> f32 {
    0.15 + 0.85 * f32::from(velocity.min(127)) / 127.0
}

/// Start a note in a voice: a free voice, the voice of the same note, or a stolen voice.
///
/// A stolen voice first fades out in 3 ms. Then [`start_pending`] starts the new note.
pub(crate) fn note_on<V: Voice>(voices: &mut [V], clock: &mut u64, pitch: u8, velocity: u8) {
    *clock += 1;
    if V::RETRIGGER_IN_PLACE
        && let Some(voice) = voices.iter_mut().find(|v| {
            let state = v.state();
            state.note == pitch && !state.amp.is_idle() && state.pending.is_none()
        })
    {
        start(voice, pitch, velocity, *clock);
        return;
    }
    if let Some(voice) = voices.iter_mut().find(|v| v.state().is_free()) {
        voice.reset();
        start(voice, pitch, velocity, *clock);
        return;
    }
    // Steal: a released voice before a held voice, then the oldest.
    let Some(voice) = voices
        .iter_mut()
        .min_by_key(|v| (v.state().held, v.state().age))
    else {
        return;
    };
    let state = voice.state_mut();
    state.amp.kill();
    state.held = false;
    state.age = *clock;
    state.pending = Some((pitch, velocity, true));
}

/// End a note in all voices that hold it, also in a voice that waits for it.
pub(crate) fn note_off<V: Voice>(voices: &mut [V], pitch: u8) {
    for voice in voices {
        let state = voice.state_mut();
        if let Some((note, _, held)) = &mut state.pending
            && *note == pitch
        {
            *held = false;
        } else if state.held && state.note == pitch {
            state.held = false;
            state.amp.gate_off();
        }
    }
}

/// Start the release of all voices and drop the notes that wait.
pub(crate) fn release_all<V: Voice>(voices: &mut [V]) {
    for voice in voices {
        let state = voice.state_mut();
        state.pending = None;
        state.held = false;
        state.amp.gate_off();
    }
}

/// Start the waiting note of a stolen voice when its fast release is over.
pub(crate) fn start_pending<V: Voice>(voice: &mut V) {
    let state = voice.state();
    let Some((pitch, velocity, held)) = state.pending else {
        return;
    };
    if !state.amp.is_idle() {
        return;
    }
    let age = state.age;
    voice.state_mut().pending = None;
    voice.reset();
    start(voice, pitch, velocity, age);
    if !held {
        let state = voice.state_mut();
        state.held = false;
        state.amp.gate_off();
    }
}

fn start<V: Voice>(voice: &mut V, pitch: u8, velocity: u8, age: u64) {
    let state = voice.state_mut();
    state.note = pitch;
    state.velocity = velocity_gain(velocity);
    state.held = true;
    state.age = age;
    state.amp.gate_on();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct TestVoice {
        state: NoteState,
        resets: u32,
    }

    impl Voice for TestVoice {
        fn state(&self) -> &NoteState {
            &self.state
        }
        fn state_mut(&mut self) -> &mut NoteState {
            &mut self.state
        }
        fn reset(&mut self) {
            self.resets += 1;
        }
        const RETRIGGER_IN_PLACE: bool = true;
    }

    fn voices(count: usize) -> Vec<TestVoice> {
        let amp = Adsr::new(48_000.0, 0.001, 0.1, 0.5, 0.1);
        vec![
            TestVoice {
                state: NoteState::new(amp),
                resets: 0,
            };
            count
        ]
    }

    fn run(voices: &mut [TestVoice], samples: usize) {
        for _ in 0..samples {
            for voice in voices.iter_mut() {
                start_pending(voice);
                voice.state.amp.next_level();
            }
        }
    }

    #[test]
    fn notes_take_free_voices() {
        let mut v = voices(4);
        let mut clock = 0;
        note_on(&mut v, &mut clock, 60, 100);
        note_on(&mut v, &mut clock, 64, 100);
        let notes: Vec<u8> = v
            .iter()
            .filter(|v| v.state.held)
            .map(|v| v.state.note)
            .collect();
        assert_eq!(notes, [60, 64]);
    }

    #[test]
    fn same_note_retriggers_its_voice() {
        let mut v = voices(4);
        let mut clock = 0;
        note_on(&mut v, &mut clock, 60, 100);
        run(&mut v, 10);
        note_on(&mut v, &mut clock, 60, 100);
        assert_eq!(v.iter().filter(|v| v.state.held).count(), 1);
    }

    #[test]
    fn full_pool_steals_oldest_voice_after_fast_release() {
        let mut v = voices(2);
        let mut clock = 0;
        note_on(&mut v, &mut clock, 60, 100);
        note_on(&mut v, &mut clock, 62, 100);
        run(&mut v, 100);
        note_on(&mut v, &mut clock, 64, 100);
        assert_eq!(v[0].state.pending, Some((64, 100, true)));
        run(&mut v, 480);
        assert_eq!(v[0].state.note, 64);
        assert!(v[0].state.held);
        assert_eq!(v[1].state.note, 62);
    }

    #[test]
    fn released_voice_is_stolen_before_held_voice() {
        let mut v = voices(2);
        let mut clock = 0;
        note_on(&mut v, &mut clock, 60, 100);
        note_on(&mut v, &mut clock, 62, 100);
        run(&mut v, 100);
        note_off(&mut v, 62);
        note_on(&mut v, &mut clock, 64, 100);
        assert_eq!(v[1].state.pending.map(|p| p.0), Some(64));
    }

    #[test]
    fn note_off_before_pending_start_gives_short_note() {
        let mut v = voices(1);
        let mut clock = 0;
        note_on(&mut v, &mut clock, 60, 100);
        run(&mut v, 100);
        note_on(&mut v, &mut clock, 64, 100);
        note_off(&mut v, 64);
        run(&mut v, 480);
        assert_eq!(v[0].state.note, 64);
        assert!(!v[0].state.held);
    }

    #[test]
    fn release_all_ends_all_notes() {
        let mut v = voices(3);
        let mut clock = 0;
        for pitch in [60, 64, 67] {
            note_on(&mut v, &mut clock, pitch, 100);
        }
        release_all(&mut v);
        run(&mut v, 48_000);
        assert!(v.iter().all(|v| v.state.is_free()));
    }

    #[test]
    fn velocity_gain_grows() {
        assert!(velocity_gain(1) < velocity_gain(64));
        assert!((velocity_gain(127) - 1.0).abs() < 1e-6);
    }
}
