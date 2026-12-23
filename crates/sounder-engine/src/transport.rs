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
mod tests {
    use super::*;
    use sounder_core::time::TempoTimeline;

    const SAMPLE_RATE: f64 = 48_000.0;

    fn transport(tempo: f64, numerator: u8) -> Transport {
        let signature = TimeSignature::new(numerator, 4).unwrap();
        let range = LoopRange::new(0.0, f64::from(signature.ticks_per_bar()) * 2.0).unwrap();
        Transport::new(TempoMap::new(SAMPLE_RATE, tempo), signature, range, false)
    }

    /// Run `samples` steps. Give the sample number and the beat of each beat.
    fn run(transport: &mut Transport, samples: u64) -> Vec<(u64, Beat)> {
        (0..samples)
            .filter_map(|n| transport.step().map(|beat| (n, beat)))
            .collect()
    }

    #[test]
    fn position_after_blocks_is_exact_for_each_tempo() {
        const BLOCK: u64 = 512;
        const BLOCKS: u64 = 1_000;
        for tempo in [60.0, 87.3, 120.0, 133.0, 174.5] {
            let mut t = transport(tempo, 4);
            t.play();
            run(&mut t, BLOCK * BLOCKS);
            let expected =
                TempoMap::new(SAMPLE_RATE, tempo).samples_to_ticks((BLOCK * BLOCKS) as f64);
            assert!((t.position() - expected).abs() < 1e-6, "tempo {tempo}");
        }
    }

    #[test]
    fn beats_at_120_bpm_are_exact() {
        let mut t = transport(120.0, 4);
        t.play();
        let beats = run(&mut t, 24_000 * 8);
        let samples: Vec<u64> = beats.iter().map(|(n, _)| *n).collect();
        assert_eq!(samples, (0..8).map(|k| k * 24_000).collect::<Vec<_>>());
    }

    #[test]
    fn beats_do_not_drift() {
        // 133 BPM: a beat is 21654.135... samples. Two minutes of beats.
        let mut t = transport(133.0, 4);
        t.play();
        let samples_per_beat = SAMPLE_RATE * 60.0 / 133.0;
        let beats = run(&mut t, (SAMPLE_RATE * 120.0) as u64);
        assert_eq!(beats.len(), 266);
        for (n, beat) in beats {
            let exact = beat.index as f64 * samples_per_beat;
            assert!(
                n as f64 >= exact - 1e-6 && (n as f64) < exact + 1.0,
                "beat {}",
                beat.index
            );
        }
    }

    #[test]
    fn first_beat_of_bar_has_accent() {
        let mut t = transport(120.0, 3);
        t.play();
        let accents: Vec<bool> = run(&mut t, 24_000 * 7)
            .iter()
            .map(|(_, b)| b.is_bar_start)
            .collect();
        assert_eq!(accents, [true, false, false, true, false, false, true]);
    }

    #[test]
    fn loop_wraps_without_lost_or_double_beats() {
        let mut t = transport(120.0, 4);
        t.set_loop_enabled(true);
        t.play();
        // The loop is two bars: 8 beats, 192000 samples.
        let beats = run(&mut t, 192_000 * 3);
        assert_eq!(beats.len(), 24);
        let indexes: Vec<u64> = beats.iter().map(|(_, b)| b.index).collect();
        assert_eq!(indexes[..9], [0, 1, 2, 3, 4, 5, 6, 7, 0]);
        assert_eq!(beats[8].0, 192_000);
        assert!(t.position().abs() < 1e-9);
    }

    #[test]
    fn loop_does_not_wrap_after_loop_end() {
        let mut t = transport(120.0, 4);
        t.locate(3840.0 * 3.0);
        t.set_loop_enabled(true);
        t.play();
        run(&mut t, 48_000);
        assert!(t.position() > 3840.0 * 3.0);
    }

    #[test]
    fn stop_pauses_and_second_stop_goes_to_start() {
        let mut t = transport(120.0, 4);
        t.play();
        run(&mut t, 1_000);
        t.stop();
        let paused = t.position();
        assert!(paused > 0.0);
        assert_eq!(t.step(), None);
        assert_eq!(t.position(), paused);
        t.stop();
        assert_eq!(t.position(), 0.0);
    }

    #[test]
    fn tempo_change_keeps_position() {
        let mut t = transport(120.0, 4);
        t.play();
        run(&mut t, 30_000);
        let before = t.position();
        t.set_tempo(90.0);
        assert!((t.position() - before).abs() < 1e-9);
        assert_eq!(t.tempo(), 90.0);
    }

    #[test]
    fn locate_on_beat_gives_beat_at_once() {
        let mut t = transport(120.0, 4);
        t.locate(960.0 * 5.0);
        t.play();
        let beat = t.step().unwrap();
        assert_eq!(beat.index, 5);
    }

    #[test]
    fn locate_between_beats_gives_next_beat() {
        let mut t = transport(120.0, 4);
        t.locate(960.0 * 5.0 + 480.0);
        t.play();
        let beats = run(&mut t, 24_000);
        assert_eq!(beats.len(), 1);
        assert_eq!(
            beats[0],
            (
                12_000,
                Beat {
                    index: 6,
                    is_bar_start: false
                }
            )
        );
    }

    #[test]
    fn play_after_pause_does_not_repeat_beat() {
        let mut t = transport(120.0, 4);
        t.play();
        assert!(t.step().is_some());
        t.stop();
        t.play();
        let beats = run(&mut t, 23_999);
        assert!(beats.is_empty());
    }

    fn timeline(tempos: &[(f64, f64)], signatures: &[(f64, TimeSignature)]) -> Vec<TempoChange> {
        sounder_core::time::TempoTimeline::new(
            SAMPLE_RATE,
            120.0,
            TimeSignature::default(),
            tempos,
            signatures,
        )
        .changes()
        .to_vec()
    }

    #[test]
    fn tempo_change_applies_on_its_sample() {
        let mut t = transport(120.0, 4);
        t.set_changes(&timeline(&[(3_840.0, 90.0)], &[]));
        t.play();
        // One bar at 120 BPM is 96000 samples. Then a beat at 90 BPM is 32000 samples.
        let beats = run(&mut t, 96_000 + 32_000 * 2);
        let samples: Vec<u64> = beats.iter().map(|(n, _)| *n).collect();
        assert_eq!(samples[..5], [0, 24_000, 48_000, 72_000, 96_000]);
        // A beat plays on the first sample at or after its exact time (float error: +1).
        assert!((128_000..=128_001).contains(&samples[5]), "{samples:?}");
        assert_eq!(t.tempo(), 90.0);
        assert!((t.position() - (3_840.0 + 1_920.0)).abs() < 1e-6);
    }

    #[test]
    fn tempo_change_in_play_is_not_a_jump() {
        let mut t = transport(120.0, 4);
        t.set_changes(&timeline(&[(3_840.0, 90.0)], &[]));
        t.play();
        let generation = t.generation();
        run(&mut t, 100_000);
        assert_eq!(t.tempo(), 90.0);
        assert_eq!(t.generation(), generation);
    }

    #[test]
    fn locate_takes_the_tempo_of_the_map() {
        let mut t = transport(120.0, 4);
        t.set_changes(&timeline(&[(3_840.0, 90.0)], &[]));
        t.locate(5_000.0);
        assert_eq!(t.tempo(), 90.0);
        t.locate(100.0);
        assert_eq!(t.tempo(), 120.0);
    }

    #[test]
    fn signature_change_moves_the_bar_accents() {
        let mut t = transport(120.0, 4);
        let three = TimeSignature::new(3, 4).unwrap();
        t.set_changes(&timeline(&[], &[(3_840.0, three)]));
        t.play();
        let accents: Vec<bool> = run(&mut t, 24_000 * 10)
            .iter()
            .map(|(_, b)| b.is_bar_start)
            .collect();
        assert_eq!(
            accents,
            [
                true, false, false, false, true, false, false, true, false, false
            ]
        );
        assert_eq!(t.signature(), three);
    }

    #[test]
    fn same_changes_do_not_move_the_anchor() {
        let mut t = transport(120.0, 4);
        let changes = timeline(&[(3_840.0, 90.0)], &[]);
        t.set_changes(&changes);
        let generation = t.generation();
        t.set_changes(&changes);
        assert_eq!(t.generation(), generation);
    }

    #[test]
    fn invalid_loop_ranges() {
        assert!(LoopRange::new(-1.0, 100.0).is_none());
        assert!(LoopRange::new(100.0, 100.5).is_none());
        assert!(LoopRange::new(0.0, 1.0).is_some());
    }

    #[test]
    fn set_tempo_after_a_map_change_keeps_the_part_tempo() {
        let mut t = Transport::new(
            TempoMap::new(48_000.0, 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, 3_840.0).unwrap(),
            false,
        );
        // 90 BPM from bar 2.
        let map = TempoTimeline::new(
            48_000.0,
            120.0,
            TimeSignature::default(),
            &[(3_840.0, 90.0)],
            &[],
        );
        t.set_changes(map.changes());
        t.locate(4_000.0);
        assert_eq!(t.tempo(), 90.0);
        // A new start tempo applies before bar 2 only.
        t.set_tempo(125.0);
        assert_eq!(t.tempo(), 90.0);
        t.locate(0.0);
        assert_eq!(t.tempo(), 125.0);
    }

    #[test]
    fn tempo_and_signature_changes_keep_the_generation() {
        let mut t = Transport::new(
            TempoMap::new(48_000.0, 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, 3_840.0).unwrap(),
            false,
        );
        t.play();
        let generation = t.generation();
        let tempo_generation = t.tempo_generation();
        t.set_tempo(140.0);
        t.set_signature(TimeSignature::new(3, 4).unwrap());
        assert_eq!(t.generation(), generation);
        assert_eq!(t.tempo_generation(), tempo_generation + 2);
    }
}
