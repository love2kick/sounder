//! The transport: play state, play position, tempo, time signature and loop.
//!
//! The position is an anchor tick plus a count of samples since the anchor.
//! The transport sets a new anchor only when the time changes in a different
//! way: play, locate, tempo change, time signature change, loop change or loop
//! wrap. Between two anchors, each beat time comes from the beat number and the
//! anchor directly. Thus the beat times do not drift: the transport does not
//! add up rounding errors from block to block.
//!
//! The tempo map gives tempo and time signature changes at ticks. The
//! transport sets a new anchor on the first sample at or after each change.
//! This anchor is not a jump: the generation does not change, so the clip
//! players continue. A manual tempo or time signature change is also not a
//! jump. Between two changes the tempo is constant. Without
//! changes, the transport works as with one tempo.
//!
//! The Session grid plays outside of the song: [`Transport::leave_song`] keeps
//! the tempo and the time signature of that moment, and the tempo map and
//! the loop have no effect until [`Transport::follow_song`].

use sounder_core::time::{TempoChange, TempoMap, TempoState, TimeSignature};

/// The largest number of tempo map changes. More changes are left out.
pub const MAX_TEMPO_CHANGES: usize = 8_192;

/// The tolerance in ticks for float errors in beat positions.
const BEAT_EPSILON: f64 = 1e-9;

/// A loop range in ticks. The start is in the loop, the end is not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopRange {
    start: f64,
    end: f64,
}

impl LoopRange {
    /// Make a loop range.
    ///
    /// Gives `None` if `start` is negative or if the range is shorter than one tick.
    pub fn new(start: f64, end: f64) -> Option<Self> {
        (start >= 0.0 && end - start >= 1.0).then_some(Self { start, end })
    }

    /// The start tick.
    pub fn start(&self) -> f64 {
        self.start
    }

    /// The end tick. The loop wraps at this tick.
    pub fn end(&self) -> f64 {
        self.end
    }
}

/// A beat that starts at the current sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beat {
    /// The beat number from the start of the timeline, from 0.
    pub index: u64,
    /// Tells if this beat is the first beat of a bar.
    pub is_bar_start: bool,
}

/// The transport. The audio thread owns it and moves it one sample at a time.
#[derive(Debug, Clone)]
pub struct Transport {
    /// The tempo map at the anchor: the tempo of the current part of the timeline.
    tempo_map: TempoMap,
    signature: TimeSignature,
    /// The tempo and time signature before the first change.
    start: TempoState,
    /// The tick where the bar lines of the current time signature start.
    bar_origin: f64,
    /// The changes of the tempo map. The capacity is [`MAX_TEMPO_CHANGES`].
    changes: Vec<TempoChange>,
    /// The `elapsed` value and the index of the next change, or `None`.
    next_change: Option<(u64, usize)>,
    playing: bool,
    /// The tick position at `elapsed == 0`.
    anchor_tick: f64,
    /// The number of samples since the anchor.
    elapsed: u64,
    loop_range: LoopRange,
    loop_enabled: bool,
    /// The `elapsed` value where the loop wraps, or `None` if no wrap comes.
    loop_end: Option<u64>,
    /// The `elapsed` value and the number of the next beat.
    next_beat: (u64, u64),
    /// The number of anchor changes. A change tells the clip players that the
    /// position can jump.
    generation: u64,
    /// The number of tempo changes. See [`Transport::tempo_generation`].
    tempo_generation: u64,
    /// Tells if the tempo map and the loop have effect.
    follows_song: bool,
}

impl Transport {
    /// Make a stopped transport at tick 0.
    pub fn new(
        tempo_map: TempoMap,
        signature: TimeSignature,
        loop_range: LoopRange,
        loop_enabled: bool,
    ) -> Self {
        let mut transport = Self {
            tempo_map,
            signature,
            start: TempoState::start(tempo_map.tempo(), signature),
            bar_origin: 0.0,
            changes: Vec::with_capacity(MAX_TEMPO_CHANGES),
            next_change: None,
            playing: false,
            anchor_tick: 0.0,
            elapsed: 0,
            loop_range,
            loop_enabled,
            loop_end: None,
            next_beat: (0, 0),
            generation: 0,
            tempo_generation: 0,
            follows_song: true,
        };
        transport.set_anchor(0.0);
        transport
    }

    /// Tell if the transport plays.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The play position in ticks.
    pub fn position(&self) -> f64 {
        self.anchor_tick + self.tempo_map.samples_to_ticks(self.elapsed as f64)
    }

    /// The number of anchor changes since the start.
    ///
    /// The value changes on play, locate, loop change and loop wrap. Between
    /// two changes, the position moves exactly one sample for each
    /// [`Transport::step`]. A tempo change does not change it: see
    /// [`Transport::tempo_generation`].
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The number of tempo and time signature changes since the start.
    ///
    /// The value changes on a tempo change, a time signature change and a
    /// change of the tempo map. These are not jumps: the position moves on,
    /// but the samples to a later tick change. A player that waits for its
    /// start finds the start again.
    pub fn tempo_generation(&self) -> u64 {
        self.tempo_generation
    }

    /// The number of samples in one tick.
    pub fn samples_per_tick(&self) -> f64 {
        self.tempo_map.samples_per_tick()
    }

    /// The loop start in ticks if the loop is on and has effect, or `None`.
    pub fn active_loop_start(&self) -> Option<f64> {
        (self.loop_enabled && self.follows_song).then_some(self.loop_range.start)
    }

    /// Tell if the tempo map and the loop have effect.
    pub fn follows_song(&self) -> bool {
        self.follows_song
    }

    /// Play on without the tempo map and the loop. The tempo and the time
    /// signature of this moment stay. It is not a jump.
    pub fn leave_song(&mut self) {
        if self.follows_song {
            self.follows_song = false;
            self.retime(self.position());
        }
    }

    /// Use the tempo and the time signature of the song, the tempo map and
    /// the loop again, at the tick `at` or at the position (`None`). It is a jump.
    pub fn follow_song(&mut self, at: Option<f64>) {
        let at = at.unwrap_or(self.position());
        self.follows_song = true;
        self.tempo_map.set_tempo(self.start.tempo);
        self.signature = self.start.signature;
        self.set_anchor(at.max(0.0));
    }

    /// Set the tempo and the time signature of a line of the grid from `tick`
    /// on. The values of the song do not change. A new time signature counts
    /// its bars from `tick`. If the position is less than one sample after
    /// `tick`, the change is at `tick`, as a change of the tempo map. Give
    /// `true` if a value changed.
    pub fn set_line(
        &mut self,
        tempo: Option<f64>,
        signature: Option<TimeSignature>,
        tick: f64,
    ) -> bool {
        let before = (self.tempo(), self.signature);
        let mut position = self.position();
        if (0.0..self.tempo_map.ticks_per_sample()).contains(&(position - tick)) {
            position = tick;
        }
        if let Some(tempo) = tempo {
            self.tempo_map.set_tempo(tempo);
        }
        if let Some(signature) = signature.filter(|s| *s != self.signature) {
            self.signature = signature;
            self.bar_origin = tick;
        }
        let changed = (self.tempo(), self.signature) != before;
        if changed {
            self.retime(position);
        }
        changed
    }

    /// The tempo and the time signature at the song start.
    pub fn song_start(&self) -> (f64, TimeSignature) {
        (self.start.tempo, self.start.signature)
    }

    /// Give the tick and the tempo of the next change of the tempo map that the
    /// position reaches, or `None`. A change after the loop end does not come.
    pub fn next_tempo(&self) -> Option<(f64, f64)> {
        let (at, index) = self.next_change?;
        if self.loop_end.is_some_and(|end| end <= at) {
            return None;
        }
        let change = self.changes.get(index)?;
        Some((change.tick, change.state.tempo))
    }

    /// Play faster or slower for a moment. In the song it is the same as
    /// [`Transport::set_tempo`]; the grid keeps the tempo of the song.
    pub fn nudge(&mut self, tempo: f64) {
        if self.follows_song {
            self.set_tempo(tempo);
        } else {
            self.set_line(Some(tempo), None, 0.0);
        }
    }

    /// The tempo in quarter notes per minute.
    pub fn tempo(&self) -> f64 {
        self.tempo_map.tempo()
    }

    /// The time signature.
    pub fn signature(&self) -> TimeSignature {
        self.signature
    }

    /// The loop range.
    pub fn loop_range(&self) -> LoopRange {
        self.loop_range
    }

    /// Tell if the loop is on.
    pub fn is_loop_enabled(&self) -> bool {
        self.loop_enabled
    }

    /// Start to play from the current position.
    pub fn play(&mut self) {
        if !self.playing {
            self.playing = true;
            self.set_anchor(self.position());
        }
    }

    /// Stop. If the transport is already stopped, go to the start of the timeline.
    pub fn stop(&mut self) {
        if self.playing {
            self.playing = false;
        } else {
            self.set_anchor(0.0);
        }
    }

    /// Go to a tick position. A negative value goes to tick 0.
    pub fn locate(&mut self, ticks: f64) {
        self.set_anchor(ticks.max(0.0));
    }

    /// Change the tempo. The tick position does not change and it is not a
    /// jump: the generation stays, so the players continue.
    ///
    /// With a tempo map, the value is the tempo before the first change, and
    /// it applies until the next change. A position after a change keeps the
    /// tempo of its part.
    pub fn set_tempo(&mut self, tempo: f64) {
        let position = self.position();
        self.tempo_map.set_tempo(tempo);
        self.start.tempo = self.tempo_map.tempo();
        self.retime(position);
    }

    /// Change the time signature. The tick position does not change and it
    /// is not a jump.
    ///
    /// With a tempo map, the value is the signature before the first change,
    /// and it applies until the next change.
    pub fn set_signature(&mut self, signature: TimeSignature) {
        let position = self.position();
        self.signature = signature;
        self.start.signature = signature;
        self.retime(position);
    }

    /// Set a new anchor at `tick` with the tempo map state at `tick`, without
    /// a jump: the generation stays and the tempo generation changes.
    fn retime(&mut self, tick: f64) {
        let generation = self.generation;
        self.set_anchor(tick);
        self.generation = generation;
        self.tempo_generation += 1;
    }

    /// Use the changes of a tempo map. Does not allocate: changes after
    /// [`MAX_TEMPO_CHANGES`] are left out. The changes are sorted by tick.
    ///
    /// The tick position does not change. Without a change, nothing happens,
    /// so a graph swap does not move the anchor.
    pub fn set_changes(&mut self, changes: &[TempoChange]) {
        let changes = &changes[..changes.len().min(MAX_TEMPO_CHANGES)];
        if self.changes == changes {
            return;
        }
        self.changes.clear();
        self.changes.extend_from_slice(changes);
        self.anchor_song();
    }

    /// Set a new anchor after a change of the tempo map or the loop. The
    /// grid plays on without a jump: they have no effect on it.
    fn anchor_song(&mut self) {
        if self.follows_song {
            self.set_anchor(self.position());
        }
    }

    /// Tell if the tempo map has changes.
    pub fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// The tick where the bar lines of the current time signature start.
    pub fn bar_origin(&self) -> f64 {
        self.bar_origin
    }

    /// Change the loop range.
    pub fn set_loop_range(&mut self, range: LoopRange) {
        self.loop_range = range;
        self.anchor_song();
    }

    /// Turn the loop on or off.
    ///
    /// If the position is after the loop end, the transport plays on and does not wrap.
    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.loop_enabled = enabled;
        self.anchor_song();
    }

    /// Move one sample forward.
    ///
    /// Gives the beat that starts at the current sample, before the move.
    /// A stopped transport does not move and gives `None`.
    pub fn step(&mut self) -> Option<Beat> {
        if !self.playing {
            return None;
        }

        let beat = (self.next_beat.0 <= self.elapsed).then(|| {
            let index = self.next_beat.1;
            self.next_beat = (self.beat_sample(index + 1), index + 1);
            Beat {
                index,
                is_bar_start: index.is_multiple_of(u64::from(self.signature.numerator())),
            }
        });

        self.elapsed += 1;
        if self.loop_end.is_some_and(|end| self.elapsed >= end) {
            self.set_anchor(self.loop_range.start);
        } else if let Some((at, index)) = self.next_change
            && self.elapsed >= at
        {
            // The position moves on without a jump: the players continue,
            // so the generation stays.
            self.retime(self.changes[index].tick);
        }
        beat
    }

    /// Set a new anchor at `tick` with the tempo map state at `tick`, and
    /// calculate the next beat, the next change and the loop end again.
    fn set_anchor(&mut self, tick: f64) {
        self.anchor_tick = tick;
        self.elapsed = 0;
        self.generation += 1;

        // Outside of the song no change comes: the index after the last one.
        let next = if self.follows_song {
            self.changes.partition_point(|c| c.tick <= tick)
        } else {
            self.changes.len()
        };
        if !self.follows_song {
            // The tempo, the time signature and the bar lines stay.
        } else if !self.changes.is_empty() {
            let state = next
                .checked_sub(1)
                .map_or(self.start, |i| self.changes[i].state);
            self.tempo_map.set_tempo(state.tempo);
            self.signature = state.signature;
            self.bar_origin = state.bar_origin;
        } else {
            self.bar_origin = 0.0;
        }

        let samples_per_tick = self.tempo_map.samples_per_tick();
        self.next_change = self.changes.get(next).map(|c| {
            (
                ((c.tick - tick) * samples_per_tick).ceil().max(1.0) as u64,
                next,
            )
        });
        let range = self.loop_range;
        self.loop_end = (self.loop_enabled && self.follows_song && tick < range.end)
            .then(|| ((range.end - tick) * samples_per_tick).ceil() as u64);

        // A beat plays at the first sample at or after its tick. Thus the anchor
        // sample plays the beats in the tick range (tick - one sample, tick].
        // The next beat is the first beat after the start of that range.
        let ticks_per_beat = f64::from(self.signature.ticks_per_beat());
        let range_start = tick - self.bar_origin - self.tempo_map.ticks_per_sample() + BEAT_EPSILON;
        let index = ((range_start / ticks_per_beat).floor() + 1.0).max(0.0) as u64;
        self.next_beat = (self.beat_sample(index), index);
    }

    /// Give the `elapsed` value of beat `index` (from the bar origin): the
    /// first sample at or after the beat.
    ///
    /// A beat before the anchor gives 0.
    fn beat_sample(&self, index: u64) -> u64 {
        let beat_tick = self.bar_origin + index as f64 * f64::from(self.signature.ticks_per_beat());
        let samples = (beat_tick - self.anchor_tick) * self.tempo_map.samples_per_tick();
        samples.ceil().max(0.0) as u64
    }
}

#[cfg(test)]
mod tests;
