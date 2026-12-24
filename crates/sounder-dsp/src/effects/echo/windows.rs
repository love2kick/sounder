//! The reverse: each side reads its line backward in windows of its time.
//!
//! The windows start on the grid of the song while it plays, so a reversed
//! sound grows into a beat. Without a grid they start with the first sound.

use super::shape;
use crate::effects::FractionalDelay;
use crate::transport::TransportInfo;

/// The largest difference in frames from the grid that needs no new place.
const DRIFT: f64 = 2.0;

/// The place of the song.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Clock {
    playing: bool,
    beats: f64,
    beats_per_frame: f64,
    /// The frames since the place was told, with the lead of the transport.
    since: i64,
    lead: i64,
}

impl Clock {
    pub(super) fn set(&mut self, transport: &TransportInfo) {
        self.playing = transport.playing && transport.beats_per_frame > 0.0;
        self.beats = transport.beats - transport.bar_origin;
        self.beats_per_frame = transport.beats_per_frame;
        self.since = 0;
    }

    pub(super) fn set_lead(&mut self, frames: i64) {
        self.lead = frames;
    }

    /// Go on by some frames.
    #[inline]
    pub(super) fn go(&mut self, frames: usize) {
        self.since += frames as i64;
    }

    /// Give the frames until the next multiple of `beats`, or `None` for a song that stands.
    fn frames_to(&self, beats: f64) -> Option<f64> {
        self.playing.then(|| {
            let now = self.beats + (self.since + self.lead) as f64 * self.beats_per_frame;
            let place = now / beats;
            (1.0 - (place - place.floor())) * beats / self.beats_per_frame
        })
    }
}

/// The windows of one side.
#[derive(Debug, Clone, Copy)]
pub(super) struct Windows {
    /// The length of a window in frames, and in quarter notes for a synced time.
    length: f64,
    beats: Option<f64>,
    /// The frames until the next window starts.
    left: f64,
    /// The frames since the newest window and the one before it started.
    age: usize,
    old_age: usize,
    /// The frames of the cross-fade that are left, and its length.
    fade: usize,
    edge: usize,
}

impl Windows {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            length: f64::from(rate),
            beats: None,
            left: 0.0,
            age: 0,
            old_age: 0,
            fade: 0,
            edge: shape::edge_frames(rate),
        }
    }

    /// Set the length for a time in frames that has `beats` quarter notes.
    /// Give `true` if the length is a new one.
    pub(super) fn set_time(&mut self, time: f32, beats: Option<f64>, rate: f32) -> bool {
        let (length, parts) = shape::window(time, rate);
        // A synced time that is too long for the line is not on the grid.
        let beats = beats.filter(|_| time < shape::longest(rate) && length < f64::from(time) + 0.5);
        self.beats = beats.map(|beats| beats / f64::from(parts));
        let is_new = length != self.length;
        if is_new {
            self.length = length;
            self.left = (length - self.age as f64).max(0.0);
        }
        is_new
    }

    /// Start the first window now.
    pub(super) fn start(&mut self, clock: &Clock) {
        (self.age, self.fade, self.left) = (0, 0, self.length);
        self.align(clock);
    }

    /// Put the start of the next window on the grid. The window that runs goes on until then.
    pub(super) fn align(&mut self, clock: &Clock) {
        let Some(left) = self.beats.and_then(|beats| clock.frames_to(beats)) else {
            return;
        };
        // The middle of the cross-fade is on the grid.
        let left = left - (self.edge / 2) as f64;
        let left = if left < 0.0 { left + self.length } else { left };
        let far = (left - self.left).abs();
        if far.min((self.length - far).abs()) > DRIFT {
            self.left = left;
        }
    }

    /// Give the most frames that one call of [`Self::read`] can take: a window
    /// starts with the newest frame of the line.
    pub(super) fn reach(&self) -> usize {
        match self.fade.max((self.left - 0.5).max(0.0).ceil() as usize) {
            0 => self.edge,
            frames => frames,
        }
    }

    /// Give the next samples of side `side`.
    pub(super) fn read(&mut self, line: &FractionalDelay, side: usize, out: &mut [f32]) {
        for (ahead, out) in out.iter_mut().enumerate() {
            if self.left < 0.5 && self.fade == 0 {
                self.old_age = std::mem::take(&mut self.age);
                self.fade = self.edge;
                self.left = (self.left + self.length).max(1.0);
            }
            let read = |age: usize| line.whole(side, 2 * age + 1, ahead);
            *out = read(self.age);
            if self.fade > 0 {
                let old = read(self.old_age);
                *out += (old - *out) * (self.fade as f32 / self.edge as f32);
                self.fade -= 1;
                self.old_age += 1;
            }
            self.age += 1;
            self.left -= 1.0;
        }
    }
}
