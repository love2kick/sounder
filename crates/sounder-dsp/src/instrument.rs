//! The instrument interface and the voice allocation of polyphonic instruments.
//!
//! An instrument is a [`Device`] that also gets note events and controller
//! values. Its [`Device::process`] adds the instrument signal to the input.

use sounder_core::midi::{CC_MODULATION, CC_SUSTAIN, ControlKind, MPE_BEND_RANGE, NoteOffsets};

use crate::device::Device;
use crate::envelope::Adsr;
use crate::smoothed::SmoothedValue;

/// The pitch bend range of the built-in instruments in semitones to each side.
pub const BEND_RANGE: f32 = 2.0;

/// The vibrato rate of the mod wheel in Hz.
const VIBRATO_RATE: f32 = 5.5;

/// The vibrato depth at the top of the mod wheel in semitones to each side.
const VIBRATO_DEPTH: f32 = 0.5;

/// The glide time of a pitch bend change in seconds. It removes the steps of the 14-bit values.
const BEND_GLIDE_SECONDS: f32 = 0.005;

/// A sound source that notes play.
///
/// All methods run in the audio thread: they must not allocate, lock or do I/O.
pub trait Instrument: Device {
    /// Start a note. `velocity` is from 1 to 127.
    fn note_on(&mut self, pitch: u8, velocity: u8);

    /// Start a note with pitch, pan and decay changes. The default ignores
    /// the changes: only the drum machine uses them.
    fn note_on_offsets(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        let _ = offsets;
        self.note_on(pitch, velocity);
    }

    /// Start a note that a person plays to test a sound (a click on a drum
    /// pad): it sounds also on a pad that is silent through a mute or a solo.
    /// The default is [`Instrument::note_on_offsets`].
    fn test_note_on(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        self.note_on_offsets(pitch, velocity, offsets);
    }

    /// End a note. The release stage starts.
    fn note_off(&mut self, pitch: u8);

    /// End a note with a release velocity from 0 to 127. The default ignores the velocity.
    fn note_off_velocity(&mut self, pitch: u8, velocity: u8) {
        let _ = velocity;
        self.note_off(pitch);
    }

    /// Apply one change of the Mod kit patch of the instrument (see
    /// [`sounder_modkit::ModPatch::diff`]). The default ignores it: only
    /// instruments with the kit use it.
    fn edit_mods(&mut self, edit: &sounder_modkit::ModEdit) {
        let _ = edit;
    }

    /// Give the voice route of an instrument with one (Synth v2). A graph
    /// swap moves the route of the new instance into the running instance
    /// (see [`crate::synth2::route::VoiceRoute::take_from`]). The default has none.
    fn voice_route(&mut self) -> Option<&mut crate::synth2::route::VoiceRoute> {
        None
    }

    /// End all notes: the release stage starts for all voices.
    fn release_all(&mut self);

    /// Give the next left and right sample.
    fn next_frame(&mut self) -> (f32, f32);

    /// Write the next `out.len()` frames to `out`: the same samples as one
    /// [`Instrument::next_frame`] call for each frame.
    ///
    /// The engine calls it for each slice between two events of a plain
    /// instrument (no `aux`, no audio input, not a block instrument), so an
    /// instrument can run its voice loop outside the frame loop. The default
    /// calls [`Instrument::next_frame`] for each frame.
    fn next_frames(&mut self, out: &mut [(f32, f32)]) {
        for frame in out {
            *frame = self.next_frame();
        }
    }

    /// Give the next left and right sample of the main output, and add the
    /// signals for return tracks to `aux` (one entry for each return track).
    ///
    /// Only an instrument with separate outputs (the drum machine) uses `aux`.
    /// The default gives [`Instrument::next_frame`].
    fn next_frame_aux(&mut self, aux: &mut [(f32, f32)]) -> (f32, f32) {
        let _ = aux;
        self.next_frame()
    }

    /// Tell if the instrument takes an audio input (a plugin with an input
    /// port, for a vocoder or a side-chain). Then the engine gives it the
    /// audio input of its track and does not mix that input into the output.
    /// The default is `false`.
    fn takes_audio_input(&self) -> bool {
        false
    }

    /// Give the next frame like [`Instrument::next_frame`] with one frame of
    /// the audio input. The default ignores the input.
    fn next_frame_input(&mut self, input: (f32, f32)) -> (f32, f32) {
        let _ = input;
        self.next_frame()
    }

    /// Move over `frames` frames without a call for each frame, and give `true`,
    /// if the instrument makes exact silence in all of them (no voice plays).
    ///
    /// The state is then the same, bit for bit, as after the calls of
    /// [`Instrument::next_frame`]. Else the instrument gives `false` and
    /// changes nothing. The default is `false`.
    fn skip_silence_frames(&mut self, frames: usize) -> bool {
        let _ = frames;
        false
    }

    /// Add the output of the frames since the last call to `out`, one entry
    /// for each frame. Only an instrument that processes in blocks (a rack)
    /// uses it: its [`Instrument::next_frame`] gives silence and keeps the
    /// frames. The default adds nothing.
    fn render_block(&mut self, out: &mut [(f32, f32)]) {
        let _ = out;
    }

    /// Give the instrument as [`std::any::Any`], so the engine can find its
    /// own instrument types on a graph swap. The default is `None`.
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }

    /// Change a controller value: pitch bend, a control change or a pressure.
    /// See [`ControlKind`] for the value ranges. The default ignores it.
    fn control(&mut self, kind: ControlKind, value: u16) {
        let _ = (kind, value);
    }

    /// Tell if the instrument can skip blocks while it makes no sound: no
    /// free-running part (a mono LFO, a clock) changes its sound later. The
    /// default is `true`.
    fn can_sleep(&self) -> bool {
        true
    }

    /// The number of voices that make sound now. The default is 0: the
    /// instrument does not tell it (for example a plugin).
    fn active_voices(&self) -> usize {
        0
    }

    /// Give the drum pads that started a hit since the last call: bit `n` is
    /// pad `n` (from 0). Only the drum machine tells it: the default is 0.
    fn take_pad_hits(&mut self) -> u16 {
        0
    }
}

/// The controller state of a built-in instrument: pitch bend, mod wheel and sustain pedal.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Expression {
    bend: SmoothedValue,
    /// The pitch bend range in semitones to each side.
    bend_range: f32,
    /// The pitch bend position from -1 to 1, without the glide.
    bend_position: f32,
    modulation: f32,
    phase: f32,
    increment: f32,
    /// Tells if the sustain pedal is down.
    pub sustain: bool,
    /// The pitch bend of each note (MPE) in semitones.
    note_bend: [f32; 128],
}

impl Expression {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            bend: SmoothedValue::new(
                0.0,
                SmoothedValue::ramp_samples_for(BEND_GLIDE_SECONDS, sample_rate),
            ),
            bend_range: BEND_RANGE,
            bend_position: 0.0,
            modulation: 0.0,
            phase: 0.0,
            increment: VIBRATO_RATE / sample_rate,
            sustain: false,
            note_bend: [0.0; 128],
        }
    }

    /// Set the pitch bend range in semitones to each side. The next bend value uses it.
    pub(crate) fn set_bend_range(&mut self, semitones: f32) {
        self.bend_range = semitones;
    }

    /// The mod wheel position from 0 to 1.
    pub(crate) fn modulation(&self) -> f32 {
        self.modulation
    }

    /// The pitch bend of the note `pitch` (MPE) in semitones: 0 without MPE.
    pub(crate) fn note_bend(&self, pitch: u8) -> f32 {
        self.note_bend[usize::from(pitch & 0x7f)]
    }

    /// The pitch bend position from -1 to 1.
    pub(crate) fn bend(&self) -> f32 {
        self.bend_position
    }

    /// Use a controller value. Give `true` if the sustain pedal went up: then
    /// the caller ends the sustained notes.
    pub(crate) fn control(&mut self, kind: ControlKind, value: u16) -> bool {
        match kind {
            ControlKind::PitchBend => {
                self.bend_position = kind.normalized(value) * 2.0 - 1.0;
                self.bend.set_target(self.bend_position * self.bend_range);
            }
            ControlKind::Cc(CC_MODULATION) => self.modulation = kind.normalized(value),
            ControlKind::NoteBend(pitch) => {
                self.note_bend[usize::from(pitch & 0x7f)] =
                    (kind.normalized(value) * 2.0 - 1.0) * MPE_BEND_RANGE;
            }
            ControlKind::Cc(CC_SUSTAIN) => {
                let down = value >= 64;
                let released = self.sustain && !down;
                self.sustain = down;
                return released;
            }
            _ => {}
        }
        false
    }

    /// Give the pitch change of the next frame in semitones: the bend and the vibrato.
    pub(crate) fn next_semitones(&mut self) -> f32 {
        let bend = self.bend.next_value();
        if self.modulation <= 0.0 {
            return bend;
        }
        self.phase = (self.phase + self.increment).fract();
        bend + (self.phase * std::f32::consts::TAU).sin() * self.modulation * VIBRATO_DEPTH
    }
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
    /// Tells if the key is up but the sustain pedal holds the note.
    pub sustained: bool,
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
            sustained: false,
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
    // Steal: a released voice before a held or sustained voice, then the oldest.
    let Some(voice) = voices
        .iter_mut()
        .min_by_key(|v| (v.state().held || v.state().sustained, v.state().age))
    else {
        return;
    };
    let state = voice.state_mut();
    state.amp.kill();
    state.held = false;
    state.sustained = false;
    state.age = *clock;
    state.pending = Some((pitch, velocity, true));
}

/// End a note in all voices that hold it, also in a voice that waits for it.
///
/// With `sustain` (the pedal is down), the note continues until [`release_sustained`].
pub(crate) fn note_off<V: Voice>(voices: &mut [V], pitch: u8, sustain: bool) {
    for voice in voices {
        let state = voice.state_mut();
        if let Some((note, _, held)) = &mut state.pending
            && *note == pitch
        {
            *held = false;
            state.sustained = sustain;
        } else if state.held && state.note == pitch {
            state.held = false;
            if sustain {
                state.sustained = true;
            } else {
                state.amp.gate_off();
            }
        }
    }
}

/// End the notes that the sustain pedal holds. Give a bit for each voice that ends (bit 0 is voice 0).
pub(crate) fn release_sustained<V: Voice>(voices: &mut [V]) -> u64 {
    let mut ended = 0;
    for (index, voice) in voices.iter_mut().enumerate() {
        let state = voice.state_mut();
        if state.sustained {
            state.sustained = false;
            if state.pending.is_none() {
                state.amp.gate_off();
            }
            ended |= 1 << index;
        }
    }
    ended
}

/// Start the release of all voices and drop the notes that wait.
pub(crate) fn release_all<V: Voice>(voices: &mut [V]) {
    for voice in voices {
        let state = voice.state_mut();
        state.pending = None;
        state.held = false;
        state.sustained = false;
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
    let (age, sustained) = (state.age, state.sustained);
    voice.state_mut().pending = None;
    voice.reset();
    start(voice, pitch, velocity, age);
    if !held {
        let state = voice.state_mut();
        state.held = false;
        state.sustained = sustained;
        if !sustained {
            state.amp.gate_off();
        }
    }
}

fn start<V: Voice>(voice: &mut V, pitch: u8, velocity: u8, age: u64) {
    let state = voice.state_mut();
    state.note = pitch;
    state.velocity = velocity_gain(velocity);
    state.held = true;
    state.sustained = false;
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
        note_off(&mut v, 62, false);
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
        note_off(&mut v, 64, false);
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
    fn sustain_holds_notes_until_pedal_release() {
        let mut v = voices(2);
        let mut clock = 0;
        note_on(&mut v, &mut clock, 60, 100);
        note_off(&mut v, 60, true);
        run(&mut v, 4_800);
        assert!(v[0].state.sustained && !v[0].state.held);
        assert!(!v[0].state.amp.is_idle(), "the pedal holds the note");
        assert_eq!(release_sustained(&mut v), 1);
        run(&mut v, 48_000);
        assert!(v[0].state.is_free());
    }

    #[test]
    fn expression_gives_bend_and_pedal_release() {
        let mut expression = Expression::new(48_000.0);
        expression.control(ControlKind::PitchBend, sounder_core::midi::BEND_MAX);
        let mut last = 0.0;
        for _ in 0..1_000 {
            last = expression.next_semitones();
        }
        assert!((last - BEND_RANGE).abs() < 1e-3);
        assert!(!expression.control(ControlKind::Cc(CC_SUSTAIN), 127));
        assert!(expression.sustain);
        assert!(expression.control(ControlKind::Cc(CC_SUSTAIN), 0));
        expression.control(ControlKind::PitchBend, sounder_core::midi::BEND_CENTER);
        for _ in 0..1_000 {
            expression.next_semitones();
        }
        expression.control(ControlKind::Cc(CC_MODULATION), 127);
        let peak = (0..48_000)
            .map(|_| expression.next_semitones().abs())
            .fold(0.0, f32::max);
        assert!((peak - VIBRATO_DEPTH).abs() < 0.01, "{peak}");
    }

    #[test]
    fn velocity_gain_grows() {
        assert!(velocity_gain(1) < velocity_gain(64));
        assert!((velocity_gain(127) - 1.0).abs() < 1e-6);
    }
}
