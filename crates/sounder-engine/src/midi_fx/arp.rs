//! The arpeggiator: plays the held notes one after the other on a grid.
//!
//! The style "Repeat" plays all held notes at each step (note repeat for drum pads). A pattern of
//! up to 16 steps gives each step its velocity (0 is a rest), a transposition and a tie: a tie
//! holds the note of the step before. A rest and a tie do not use up a note of the order.
//! "Hold" keeps the notes after the keys are up, until the next chord or the stop of the song.

use sounder_core::midi::MidiEvent;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::{ParamInfo, Unit};
use sounder_model::Random;

use super::trace::{ArpNow, HeldNotes};
use super::values::{bit, param, scaled, shifted, step, whole};
use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;

/// The index of the style, the order of the notes.
pub const STYLE: usize = 0;
/// The index of the note value of a step.
pub const RATE: usize = 1;
/// The index of the number of octaves.
pub const OCTAVES: usize = 2;
/// The index of the length of a note as a part of a step.
pub const GATE: usize = 3;
/// The index of the swing, the delay of each second step as a part of one step.
pub const SWING: usize = 4;
/// The index of the retrigger: when the order and the pattern start again.
pub const RETRIGGER: usize = 5;
/// The index of the switch that keeps the notes after the keys are up.
pub const HOLD: usize = 6;
/// The index of the number of steps of the pattern.
pub const LENGTH: usize = 7;

/// The most steps of the pattern.
pub const STEPS: usize = 16;

/// The largest number of held notes.
pub const NOTES: usize = 32;

/// The number of values.
const COUNT: usize = LENGTH + 1 + 3 * STEPS;

/// The note values of the rates in quarter notes.
pub const RATE_QUARTERS: [f64; 6] = [0.125, 0.25, 1.0 / 6.0, 0.5, 1.0 / 3.0, 1.0];

/// The section of the values of the steps.
const GROUP: &str = "Pattern";

/// Retrigger value: each new held note starts the pattern again.
const RETRIGGER_NOTE: usize = 1;

/// Retrigger value: the pattern starts again at each beat (quarter note).
const RETRIGGER_BEAT: usize = 2;

/// The style that plays the notes in the order of the key presses.
const AS_PLAYED: usize = 4;

/// The style of the note repeat: all held notes play again at each step.
const REPEAT: usize = 5;

/// The parameters. The first six are the ones of older projects.
pub static PARAMS: [ParamInfo; COUNT] = {
    let first = [
        ParamInfo::stepped(
            "Style",
            &["Up", "Down", "Up and down", "Random", "As played", "Repeat"],
            0,
        ),
        ParamInfo::stepped(
            "Rate",
            &["1/32", "1/16", "1/16 T", "1/8", "1/8 T", "1/4"],
            1,
        ),
        ParamInfo::linear("Octaves", 1.0, 4.0, 1.0, Unit::Integer),
        ParamInfo::linear("Gate", 0.05, 1.0, 0.5, Unit::Percent),
        ParamInfo::linear("Swing", 0.0, 0.75, 0.0, Unit::Percent),
        ParamInfo::stepped("Retrigger", &["Off", "Note", "Beat"], 0),
        ParamInfo::stepped("Hold", &["Off", "On"], 0),
        ParamInfo::linear("Steps", 1.0, STEPS as f32, 8.0, Unit::Integer).in_group(GROUP),
    ];
    let mut all = [first[0]; COUNT];
    let mut n = 0;
    while n < first.len() {
        all[n] = first[n];
        n += 1;
    }
    let mut n = 0;
    while n < STEPS {
        all[velocity_param(n)] =
            ParamInfo::linear(NAMES[n][0], 0.0, 1.0, 1.0, Unit::Percent).in_group(GROUP);
        all[transpose_param(n)] =
            ParamInfo::linear(NAMES[n][1], -24.0, 24.0, 0.0, Unit::Semitones).in_group(GROUP);
        all[tie_param(n)] = ParamInfo::stepped(NAMES[n][2], &["Off", "On"], 0).in_group(GROUP);
        n += 1;
    }
    all
};

/// Give the names of the values of some steps.
macro_rules! names {
    ($($n:literal)*) => {
        [$([
            concat!("Step ", $n, " velocity"),
            concat!("Step ", $n, " transpose"),
            concat!("Step ", $n, " tie"),
        ]),*]
    };
}

/// The names of the velocity, the transposition and the tie of each step.
const NAMES: [[&str; 3]; STEPS] = names!(1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16);

/// Give the index of the velocity of step `n` (from 0): a part of the velocity of the key.
/// 0 is a rest.
pub const fn velocity_param(n: usize) -> usize {
    LENGTH + 1 + n
}

/// Give the index of the transposition of step `n` (from 0) in semitones.
pub const fn transpose_param(n: usize) -> usize {
    LENGTH + 1 + STEPS + n
}

/// Give the index of the tie of step `n` (from 0).
pub const fn tie_param(n: usize) -> usize {
    LENGTH + 1 + 2 * STEPS + n
}

/// Give the number of steps of the pattern for the values of the device.
pub fn length(values: &[f32]) -> usize {
    whole(values, &PARAMS, LENGTH) as usize
}

/// Tell if the style plays its notes by chance: nobody knows the next one.
pub fn is_random(values: &[f32]) -> bool {
    step(values, &PARAMS, STYLE) == 3
}

/// One step of the pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Step {
    /// The part of the velocity of the key. 0 is a rest.
    velocity: f32,
    /// The transposition in semitones.
    transpose: i32,
    /// Tells if the step holds the note of the step before.
    is_tie: bool,
}

impl Step {
    /// Read step `n` of the pattern from the values.
    fn of(values: &[f32], n: usize) -> Self {
        Self {
            velocity: param(values, &PARAMS, velocity_param(n)),
            transpose: whole(values, &PARAMS, transpose_param(n)),
            is_tie: step(values, &PARAMS, tie_param(n)) == 1,
        }
    }

    fn is_rest(self) -> bool {
        self.velocity <= 0.0
    }
}

/// What one step of the pattern plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedStep {
    /// The notes that play: pitch and velocity.
    pub notes: HeldNotes,
    /// Tells if the notes are the ones of the step before, which go on.
    pub is_tie: bool,
}

/// Give what the first `count` steps play for the values of the device and the held notes
/// (pitch and velocity) in the order of the key presses, after `order` notes of the order. The
/// device itself gives the notes. With a random style, they are an example.
pub fn plan(values: &[f32], held: &[(u8, u8)], order: usize, count: usize) -> Vec<PlannedStep> {
    let mut arp = Arpeggiator::new(Random::new(7));
    arp.step = order;
    for (pitch, velocity) in held {
        arp.hold(*pitch, *velocity);
    }
    let mut now = PlannedStep {
        notes: HeldNotes::default(),
        is_tie: false,
    };
    (0..count)
        .map(|_| {
            let mut out = NoteBuffer::default();
            now.is_tie = arp.held_len > 0 && arp.play_step(values, &mut out);
            if !now.is_tie {
                now.notes = HeldNotes::default();
                for event in out.events() {
                    if let MidiEvent::NoteOn { pitch, velocity } = *event {
                        now.notes.push((pitch, velocity));
                    }
                }
            }
            now
        })
        .collect()
}

/// The state of the arpeggiator.
#[derive(Debug, Clone, Copy)]
pub(super) struct Arpeggiator {
    /// The held notes in the order of the key presses: pitch and velocity.
    held: [(u8, u8); NOTES],
    held_len: usize,
    /// The held notes sorted by pitch.
    sorted: [(u8, u8); NOTES],
    /// The keys that are down: with "Hold", more notes can play.
    down: u128,
    /// Tells if "Hold" was on in the last frame.
    holds: bool,
    /// Tells if the transport played in the last frame.
    was_playing: bool,
    /// The number of notes that the order gave.
    step: usize,
    /// The number of steps of the pattern that started.
    place: usize,
    /// The value of `step` at the first step of this pass of the pattern.
    pass_order: usize,
    /// The notes that play.
    sounding: [u8; NOTES],
    sounding_len: usize,
    /// The frames until their end. Infinite before a tie: the next step decides.
    left: f64,
    /// The grid step of the last note while the transport plays.
    grid_index: Option<i64>,
    /// The beat of the last pattern start while the transport plays (retrigger "Beat").
    beat_index: Option<i64>,
    /// Tells if the next step while the transport is stopped is a second (swung) step.
    odd: bool,
    /// The frames until the next note while the transport is stopped.
    countdown: f64,
    random: Random,
}

impl Arpeggiator {
    pub(super) fn new(random: Random) -> Self {
        Self {
            held: [(0, 0); NOTES],
            held_len: 0,
            sorted: [(0, 0); NOTES],
            down: 0,
            holds: false,
            was_playing: false,
            step: 0,
            place: 0,
            pass_order: 0,
            sounding: [0; NOTES],
            sounding_len: 0,
            left: 0.0,
            grid_index: None,
            beat_index: None,
            odd: false,
            countdown: 0.0,
            random,
        }
    }

    pub(super) fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        frame: &TransportFrame,
    ) {
        let first = self.take_input(input, out, params, frame);
        if self.held_len == 0 {
            self.end_sounding(out);
            self.restart();
            return;
        }
        let rate = step(params, &PARAMS, RATE);
        let step_ticks = RATE_QUARTERS[rate] * f64::from(TICKS_PER_QUARTER);
        let swing = f64::from(param(params, &PARAMS, SWING));
        let due = if frame.playing {
            self.is_grid_step(params, frame, step_ticks, swing)
        } else {
            self.grid_index = None;
            self.countdown -= 1.0;
            self.countdown <= 0.0
        };
        if self.sounding_len > 0 {
            self.left -= 1.0;
            if self.left <= 0.0 {
                self.end_sounding(out);
            }
        }
        if !(first || due) {
            return;
        }
        let step_frames = step_ticks * frame.samples_per_tick;
        // Stopped transport: a first step is longer and a second step shorter by the swing.
        self.countdown = if self.odd {
            step_frames * (1.0 - swing)
        } else {
            step_frames * (1.0 + swing)
        };
        self.odd = !self.odd;
        self.play_step(params, out);
        let next = Step::of(params, self.place % length(params));
        self.left = if next.is_tie && !next.is_rest() {
            f64::INFINITY
        } else {
            (step_frames * f64::from(param(params, &PARAMS, GATE))).max(1.0)
        };
    }

    /// Take the events of a frame and the changes of "Hold". Tell if a first note starts.
    #[inline]
    fn take_input(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        frame: &TransportFrame,
    ) -> bool {
        let holds = step(params, &PARAMS, HOLD) == 1;
        let stops = self.was_playing && !frame.playing;
        if self.holds && (stops || !holds) {
            self.release_held();
        }
        (self.holds, self.was_playing) = (holds, frame.playing);
        if input.is_empty() {
            return false;
        }
        let mut first = false;
        for event in input.events() {
            match *event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    if holds && self.down == 0 && self.held_len > 0 {
                        // A new chord takes the place of the notes that play on.
                        self.held_len = 0;
                        self.end_sounding(out);
                        self.restart();
                    }
                    first |= self.held_len == 0;
                    if step(params, &PARAMS, RETRIGGER) == RETRIGGER_NOTE {
                        (self.step, self.place) = (0, 0);
                    }
                    self.down |= bit(pitch);
                    self.hold(pitch, velocity);
                }
                MidiEvent::NoteOff { pitch, .. } => {
                    self.down &= !bit(pitch);
                    if !holds {
                        self.release(pitch);
                    }
                }
                MidiEvent::Control { .. } => out.push(*event),
            }
        }
        first
    }

    /// Tell if a step of the grid starts in this frame.
    #[inline]
    fn is_grid_step(
        &mut self,
        params: &[f32],
        frame: &TransportFrame,
        step_ticks: f64,
        swing: f64,
    ) -> bool {
        let steps = frame.position / step_ticks;
        let mut index = steps.floor() as i64;
        // A second step waits for the swing delay. Until then the first step stays current.
        if index.rem_euclid(2) == 1 && steps - steps.floor() < swing {
            index -= 1;
        }
        if self.grid_index == Some(index) {
            return false;
        }
        self.grid_index = Some(index);
        if step(params, &PARAMS, RETRIGGER) == RETRIGGER_BEAT {
            let beat = (frame.position / f64::from(TICKS_PER_QUARTER)).floor() as i64;
            if self.beat_index != Some(beat) {
                (self.step, self.place) = (0, 0);
            }
            self.beat_index = Some(beat);
        }
        true
    }

    /// Play the next step of the pattern. Tell if it is a tie: then the notes go on.
    fn play_step(&mut self, params: &[f32], out: &mut NoteBuffer) -> bool {
        let place = self.place % length(params);
        if place == 0 {
            self.pass_order = self.step;
        }
        let step = Step::of(params, place);
        self.place = self.place.wrapping_add(1);
        // A tie without a note before it plays a note.
        if step.is_tie && !step.is_rest() && self.sounding_len > 0 {
            return true;
        }
        self.end_sounding(out);
        if step.is_rest() {
            return false;
        }
        if whole(params, &PARAMS, STYLE) as usize == REPEAT {
            for index in 0..self.held_len {
                self.start(self.held[index], step, out);
            }
        } else {
            let note = self.next_note(params);
            self.start(note, step, out);
        }
        false
    }

    /// Start a note with the velocity and the transposition of a step.
    fn start(&mut self, (pitch, velocity): (u8, u8), step: Step, out: &mut NoteBuffer) {
        let pitch = shifted(pitch, step.transpose).unwrap_or(pitch);
        out.note_on(pitch, scaled(velocity, step.velocity));
        self.sounding[self.sounding_len] = pitch;
        self.sounding_len += 1;
    }

    /// End the notes that play.
    fn end_sounding(&mut self, out: &mut NoteBuffer) {
        for &pitch in &self.sounding[..self.sounding_len] {
            out.note_off(pitch);
        }
        self.sounding_len = 0;
    }

    /// Give the next note of the order.
    fn next_note(&mut self, params: &[f32]) -> (u8, u8) {
        let style = step(params, &PARAMS, STYLE);
        let octaves = whole(params, &PARAMS, OCTAVES) as usize;
        let count = self.held_len;
        let total = count * octaves;
        let index = match style {
            1 => total - 1 - self.step % total,
            2 if total > 1 => {
                let period = 2 * total - 2;
                let at = self.step % period;
                if at < total { at } else { period - at }
            }
            3 => (self.random.next_f64() * total as f64) as usize % total,
            _ => self.step % total,
        };
        self.step = self.step.wrapping_add(1);
        let notes = if style == AS_PLAYED {
            &self.held
        } else {
            &self.sorted
        };
        let (pitch, velocity) = notes[index % count];
        let octave = (index / count) as i32 * 12;
        (shifted(pitch, octave).unwrap_or(pitch), velocity)
    }

    fn hold(&mut self, pitch: u8, velocity: u8) {
        self.release(pitch);
        if self.held_len == NOTES {
            return;
        }
        self.held[self.held_len] = (pitch, velocity);
        self.held_len += 1;
        self.sort();
    }

    fn release(&mut self, pitch: u8) {
        let mut held = self.held[..self.held_len].iter();
        if let Some(index) = held.position(|(p, _)| *p == pitch) {
            self.held.copy_within(index + 1..self.held_len, index);
            self.held_len -= 1;
            self.sort();
        }
    }

    /// Release the notes whose keys are up ("Hold" kept them).
    fn release_held(&mut self) {
        for index in (0..self.held_len).rev() {
            let (pitch, _) = self.held[index];
            if self.down & bit(pitch) == 0 {
                self.release(pitch);
            }
        }
    }

    fn sort(&mut self) {
        self.sorted = self.held;
        self.sorted[..self.held_len].sort_unstable_by_key(|(pitch, _)| *pitch);
    }

    /// Go back to the first step, as before the first note.
    fn restart(&mut self) {
        (self.step, self.place) = (0, 0);
        self.grid_index = None;
        self.beat_index = None;
        self.odd = false;
        self.countdown = 0.0;
    }

    /// End all notes, and forget the keys.
    pub(super) fn flush(&mut self, out: &mut NoteBuffer) {
        self.end_sounding(out);
        self.restart();
        self.held_len = 0;
        self.down = 0;
    }

    /// Tell if the arpeggiator has notes to play or to end.
    pub(super) fn is_playing(&self) -> bool {
        self.held_len > 0 || self.sounding_len > 0
    }

    /// What plays now, for the pictures of the window. `None` without a note.
    pub(super) fn now(&self, params: &[f32]) -> Option<ArpNow> {
        let last = self.place.checked_sub(1).filter(|_| self.held_len > 0)?;
        let mut notes = HeldNotes::default();
        for note in &self.held[..self.held_len] {
            notes.push(*note);
        }
        Some(ArpNow {
            step: last % length(params),
            order: self.pass_order,
            notes,
        })
    }
}
