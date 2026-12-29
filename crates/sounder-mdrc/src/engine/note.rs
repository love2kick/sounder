//! The note of one oscillator: its key, its gate, its timers, its glide and its vibrato.

use sounder_synths::Glide;

/// The start of a note on an oscillator.
#[derive(Clone, Copy, Debug)]
pub(super) struct Start {
    pub(super) key: u8,
    /// The velocity, 0 to 1.
    pub(super) velocity: f32,
    /// The oscillator whose settings the note uses.
    pub(super) source: usize,
    /// The place in the unison, -1 to 1. 0 is the middle.
    pub(super) spread: f32,
    /// The level for one chip of the unison.
    pub(super) share: f32,
    /// The envelope starts again.
    pub(super) retrigger: bool,
    /// The pitch glides from the note before. Otherwise it jumps.
    pub(super) glides: bool,
    /// The frame tables start with this note.
    pub(super) starts_tables: bool,
}

/// The note of one oscillator. Without a note the gate is closed and no timer runs.
#[derive(Clone, Copy, Debug)]
pub(super) struct Note {
    /// The last start.
    start: Start,
    gate: bool,
    /// The envelope must start again at the next write of the registers.
    fresh: bool,
    /// The hard restart: the envelope closes fast, and this start comes after `wait` frames.
    next: Option<Start>,
    wait: u32,
    /// The frames until the end of the note, 0 for no end.
    ending: u32,
    /// The delay of the note by the hard restart in frames. The end has the same delay.
    delay: u32,
    glide: Glide,
    /// The seconds since the start of the envelope.
    age: f32,
    /// The phase of the vibrato, 0 to 1.
    phase: f32,
}

impl Note {
    /// Make an oscillator without a note that uses its own settings.
    pub(super) fn new(source: usize) -> Self {
        let start = Start {
            key: 60,
            velocity: 1.0,
            source,
            spread: 0.0,
            share: 1.0,
            retrigger: true,
            glides: false,
            starts_tables: false,
        };
        Self {
            start,
            gate: false,
            fresh: false,
            next: None,
            wait: 0,
            ending: 0,
            delay: 0,
            glide: Glide::new(f32::from(start.key)),
            age: 0.0,
            phase: 0.0,
        }
    }

    /// The last start.
    pub(super) fn start(&self) -> Start {
        self.start
    }

    /// The gate of the envelope.
    pub(super) fn gate(&self) -> bool {
        self.gate
    }

    /// Tell if the envelope closes fast for the next note.
    pub(super) fn is_waiting(&self) -> bool {
        self.next.is_some()
    }

    /// Tell if no note plays, waits or has its end before it.
    pub(super) fn is_idle(&self) -> bool {
        !self.gate && self.next.is_none()
    }

    /// The pitch as a key number with the glide.
    pub(super) fn pitch(&self) -> f32 {
        self.glide.current()
    }

    /// Give the vibrato, -1 to 1: a triangle that starts at 0 after the delay.
    pub(super) fn vibrato(&self) -> f32 {
        let phase = self.phase;
        if phase < 0.25 {
            4.0 * phase
        } else if phase < 0.75 {
            2.0 - 4.0 * phase
        } else {
            4.0 * phase - 4.0
        }
    }

    /// Tell one time if the envelope must start again.
    pub(super) fn take_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Close the envelope fast and start the note after `delay` frames, at least 1.
    pub(super) fn wait_for(&mut self, start: Start, delay: u32) {
        self.gate = false;
        self.next = Some(start);
        self.wait = delay;
        self.delay = delay;
        self.ending = 0;
    }

    /// Give a waiting note another key. Give `false` if no note waits.
    pub(super) fn change_waiting(&mut self, key: u8) -> bool {
        let Some(next) = &mut self.next else {
            return false;
        };
        next.key = key;
        self.ending = 0;
        true
    }

    /// Start a note now. `glide` is the glide time in seconds, and `rate` is the number of
    /// [`move_on`](Self::move_on) calls in one second.
    pub(super) fn play(&mut self, start: Start, glide: f32, rate: f32) {
        let key = f32::from(start.key);
        if start.glides {
            self.glide.set_target(key, glide, rate);
        } else {
            self.glide.jump(key);
        }
        if start.retrigger {
            self.start = start;
            self.fresh = true;
            self.age = 0.0;
            self.phase = 0.0;
        } else {
            // A legato note keeps the velocity of the envelope that runs.
            self.start.key = start.key;
        }
        self.gate = true;
    }

    /// Start a note without a hard restart now.
    pub(super) fn play_at_once(&mut self, start: Start, glide: f32, rate: f32) {
        self.next = None;
        self.wait = 0;
        self.ending = 0;
        if start.retrigger {
            self.delay = 0;
        }
        self.play(start, glide, rate);
    }

    /// End the note. A note with a hard restart ends as late as it started, so it keeps its length.
    pub(super) fn release(&mut self) {
        if self.is_idle() {
            return;
        }
        if self.delay > 0 {
            // A note without a length still starts first.
            self.ending = self.delay.max(self.wait + 1);
        } else {
            self.gate = false;
        }
    }

    /// The frames until the next timer ends, or `None` without a timer.
    pub(super) fn next_timer(&self) -> Option<u32> {
        [self.wait, self.ending]
            .into_iter()
            .filter(|left| *left > 0)
            .min()
    }

    /// Move the timers by `frames`, at most [`next_timer`](Self::next_timer). Give the start that
    /// comes now.
    pub(super) fn run_timers(&mut self, frames: u32) -> Option<Start> {
        if self.ending > 0 {
            self.ending -= frames;
            if self.ending == 0 {
                self.gate = false;
            }
        }
        if self.wait == 0 {
            return None;
        }
        self.wait -= frames;
        if self.wait > 0 {
            return None;
        }
        self.next.take()
    }

    /// Move the glide and the vibrato by one control block of `seconds`.
    pub(super) fn move_on(&mut self, seconds: f32, vibrato_rate: f32, vibrato_delay: f32) {
        self.glide.next_note();
        self.age += seconds;
        if self.age > vibrato_delay {
            self.phase = (self.phase + seconds * vibrato_rate).fract();
        }
    }
}
