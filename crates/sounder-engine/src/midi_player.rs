//! The MIDI clip player: gives note events and controller values in time with the transport.
//!
//! A note starts at the first frame at or after its tick, and ends at the
//! first frame at or after its end. A transport jump, a stop or a loop wrap
//! ends all notes that play. Thus no note hangs.
//!
//! A controller value plays at the first frame at or after its tick. After a
//! jump, the player sends the last value of each controller before the new
//! position ("chase"). When the player stops, the pitch bend, the mod wheel
//! and the sustain pedal go back to their rest values if the clip uses them.

use std::sync::Arc;

use sounder_core::midi::{CC_MODULATION, CC_SUSTAIN, ControlKind, MidiEvent, NoteOffsets};
use sounder_model::{FULL_CHANCE, MidiClip, Note, Random};

use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;

/// The largest number of notes that play at the same time in one clip.
const MAX_ACTIVE: usize = 64;

/// The tolerance in ticks for float errors in note positions.
const EPSILON: f64 = 1e-6;

/// The largest number of different controllers that a chase sends.
const MAX_CHASE: usize = 32;

/// The controllers that go back to their rest values when the player stops.
const REST_KINDS: [ControlKind; 3] = [
    ControlKind::PitchBend,
    ControlKind::Cc(CC_MODULATION),
    ControlKind::Cc(CC_SUSTAIN),
];

/// Plays one MIDI clip.
pub(crate) struct MidiPlayer {
    clip: Arc<MidiClip>,
    /// The clip start on the timeline in ticks.
    start: f64,
    /// The clip length on the timeline in ticks. Infinity repeats a looped clip until a stop.
    region: f64,
    /// The content position at the clip start in ticks.
    offset: f64,
    generation: Option<u64>,
    playing: bool,
    /// Tells if the player gives no new notes (a released session clip, or a
    /// muted arrangement clip).
    silent: bool,
    /// The index of the next note to start.
    cursor: usize,
    /// The loop pass of the last frame.
    pass: u64,
    /// The notes that play: pitch and end tick in the clip.
    active: [(u8, f64); MAX_ACTIVE],
    active_len: usize,
    /// The index of the next controller value to send.
    control_cursor: usize,
    /// Tells for each of [`REST_KINDS`] if the clip uses it.
    rest: [bool; REST_KINDS.len()],
    /// Tells if the player sent a controller value since its last stop.
    controls_sent: bool,
    /// The content position of the last frame in ticks.
    content_position: f64,
    /// The seed of the random numbers for the note chances and velocity
    /// ranges. Each note in each loop pass gets its own number, so the same
    /// play gives the same notes.
    seed: u64,
}

/// Tell if the timeline `offset` from the clip start (in ticks) is in the
/// first frame of the clip: the clip start is in the step from the last frame.
fn in_first_frame(offset: f64, samples_per_tick: f64) -> bool {
    let ticks_per_frame = if samples_per_tick > 0.0 {
        1.0 / samples_per_tick
    } else {
        0.0
    };
    offset < ticks_per_frame - EPSILON
}

impl MidiPlayer {
    /// Make a player for `clip` at `start` ticks on the timeline, for `region` ticks.
    pub(crate) fn new(clip: Arc<MidiClip>, start: f64, region: f64) -> Self {
        let rest = REST_KINDS.map(|kind| clip.controls().iter().any(|c| c.kind == kind));
        Self {
            rest,
            control_cursor: 0,
            controls_sent: false,
            content_position: 0.0,
            seed: start.to_bits() ^ 0x9e37_79b9_7f4a_7c15,
            clip,
            start,
            region,
            offset: 0.0,
            generation: None,
            playing: false,
            silent: false,
            cursor: 0,
            pass: 0,
            active: [(0, 0.0); MAX_ACTIVE],
            active_len: 0,
        }
    }

    /// Start the content at `offset` ticks: the clip start plays this content position.
    pub(crate) fn with_offset(mut self, offset: f64) -> Self {
        self.offset = offset.max(0.0);
        self
    }

    /// The clip.
    pub(crate) fn clip(&self) -> &MidiClip {
        &self.clip
    }

    /// Tell if both players play the same clip data.
    pub(crate) fn same_clip(&self, other: &MidiPlayer) -> bool {
        Arc::ptr_eq(&self.clip, &other.clip)
    }

    /// Tell if `other` plays other clip data at the same place: the clip was edited.
    pub(crate) fn same_place(&self, other: &MidiPlayer) -> bool {
        !self.same_clip(other)
            && self.start == other.start
            && self.region == other.region
            && self.offset == other.offset
    }

    /// Continue the play state of `old` after a graph swap. Does not allocate.
    ///
    /// Give `false` if `old` played notes that this player cannot continue:
    /// then the caller must end the notes in the instrument.
    pub(crate) fn take_state_from(&mut self, old: &MidiPlayer) -> bool {
        if !self.same_clip(old)
            || self.start != old.start
            || self.region != old.region
            || self.offset != old.offset
        {
            return old.active_len == 0;
        }
        self.generation = old.generation;
        self.playing = old.playing;
        self.silent = old.silent;
        self.cursor = old.cursor;
        self.pass = old.pass;
        self.active = old.active;
        self.active_len = old.active_len;
        self.control_cursor = old.control_cursor;
        self.controls_sent = old.controls_sent;
        self.content_position = old.content_position;
        true
    }

    /// Continue the full play state of `old`, which played an older version
    /// of this clip (an edit or an overdub). Does not allocate.
    ///
    /// The launch position and the notes that play continue. The next notes
    /// and values come from the new clip, from the position of `old`.
    pub(crate) fn take_edited_state_from(&mut self, old: &MidiPlayer) {
        self.start = old.start;
        self.region = old.region;
        self.offset = old.offset;
        self.generation = old.generation;
        self.playing = old.playing;
        self.silent = old.silent;
        self.pass = old.pass;
        self.active = old.active;
        self.active_len = old.active_len;
        self.controls_sent = old.controls_sent;
        self.content_position = old.content_position;
        // The notes and values at the last position already played.
        let position = old.content_position + EPSILON;
        self.cursor = self.clip.notes().partition_point(|n| n.start <= position);
        self.control_cursor = self.clip.controls().partition_point(|c| c.tick <= position);
    }

    /// Continue the full play state of `old`, with its launch position.
    ///
    /// A session clip uses this on a graph swap: its start is the launch
    /// position. Give `false` if the clips differ and `old` played notes.
    pub(crate) fn take_full_state_from(&mut self, old: &MidiPlayer) -> bool {
        if !self.same_clip(old) {
            return old.active_len == 0;
        }
        self.start = old.start;
        self.region = old.region;
        self.offset = old.offset;
        self.take_state_from(old)
    }

    /// Move the clip start by `shift` ticks without a jump: a player that
    /// plays continues in the transport generation `generation`.
    pub(crate) fn shift_start(&mut self, shift: f64, generation: u64) {
        self.start += shift;
        if self.generation.is_some() {
            self.generation = Some(generation);
        }
    }

    /// Start to play at `start` ticks on the timeline for `region` ticks.
    pub(crate) fn launch(&mut self, start: f64, region: f64) {
        self.start = start;
        self.region = region;
        self.offset = 0.0;
        self.silent = false;
        self.generation = None;
    }

    /// Stop: end the notes at the next frame and give no new notes.
    pub(crate) fn release(&mut self) {
        self.silent = true;
    }

    /// Give no notes (`false`) or play again (`true`). Notes end when the player goes silent.
    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        if enabled == self.silent {
            self.silent = !enabled;
            self.generation = None;
        }
    }

    /// Tell if no note plays.
    pub(crate) fn is_quiet(&self) -> bool {
        self.active_len == 0
    }

    /// Tell if a play from position `from` to position `to` (ticks on the
    /// timeline) reaches the clip: the player can give notes in that range.
    pub(crate) fn reaches(&self, from: f64, to: f64) -> bool {
        if self.silent {
            return false;
        }
        let end = if self.clip.looped {
            self.region
        } else {
            (self.clip.length() - self.offset).min(self.region)
        };
        to - self.start >= -EPSILON && from - self.start < end
    }

    /// Tell if a clip that is not looped has played to its end.
    pub(crate) fn has_ended(&self, position: f64) -> bool {
        !self.clip.looped
            && position - self.start >= (self.clip.length() - self.offset).min(self.region)
    }

    /// Give the note events of the current frame to `out`.
    pub(crate) fn next_frame(&mut self, transport: &TransportFrame, out: &mut NoteBuffer) {
        if self.silent || !transport.playing {
            self.end_all(out);
            self.playing = transport.playing;
            self.generation = None;
            return;
        }
        let offset = transport.position - self.start;
        let length = self.clip.length();
        let end = if self.clip.looped {
            self.region
        } else {
            (length - self.offset).min(self.region)
        };
        if offset < -EPSILON || offset >= end {
            self.end_all(out);
            self.generation = None;
            return;
        }
        // The clip start is in the last frame when the clip starts inside
        // the frame step: the play enters the clip, it does not jump into it.
        let enters = in_first_frame(offset, transport.samples_per_tick);
        // The position in the content: the clip start plays the content at `self.offset`.
        let offset = offset.max(0.0) + self.offset;
        let (pass, position) = self.clip.loop_position(offset);
        // The first content position of this pass: a pass after the first plays the loop range.
        let pass_start = if pass > 0 {
            self.clip.loop_start()
        } else {
            0.0
        };

        if self.generation != Some(transport.generation) || !self.playing {
            // A jump: end the notes and continue at the new position without
            // the notes that started before it. The notes in the read-ahead
            // window are not heard yet: they start now, a bit late, instead
            // of not at all (for example a note at the play start).
            self.end_all(out);
            self.generation = Some(transport.generation);
            self.playing = true;
            self.pass = pass;
            // A play that enters the clip keeps the notes at its start: the
            // clip start is rarely on a frame (D89).
            let first = if enters {
                self.offset.min(position)
            } else {
                (position - transport.read_ahead).max(pass_start)
            };
            self.cursor = self
                .clip
                .notes()
                .partition_point(|n| n.start < first - EPSILON);
            self.control_cursor = self
                .clip
                .controls()
                .partition_point(|c| c.tick < first - EPSILON);
            self.chase(out);
        } else if pass != self.pass {
            // The loop wraps: the notes end at the loop end.
            self.end_notes(out);
            self.pass = pass;
            self.cursor = self
                .clip
                .notes()
                .partition_point(|n| n.start < pass_start - EPSILON);
            self.control_cursor = self
                .clip
                .controls()
                .partition_point(|c| c.tick < pass_start - EPSILON);
            if pass_start > 0.0 {
                self.chase(out);
            }
        }
        self.content_position = position;

        let controls = self.clip.controls();
        while let Some(control) = controls.get(self.control_cursor) {
            if control.tick > position + EPSILON {
                break;
            }
            self.control_cursor += 1;
            out.push(MidiEvent::Control {
                kind: control.kind,
                value: control.value,
            });
            self.controls_sent = true;
        }

        let mut index = 0;
        while index < self.active_len {
            let (pitch, end) = self.active[index];
            if position + EPSILON >= end {
                out.note_off(pitch);
                self.active_len -= 1;
                self.active[index] = self.active[self.active_len];
            } else {
                index += 1;
            }
        }

        let notes = self.clip.notes();
        while let Some(note) = notes.get(self.cursor) {
            if note.start > position + EPSILON {
                break;
            }
            let index = self.cursor;
            self.cursor += 1;
            if note.muted
                || (note.chance < FULL_CHANCE
                    && self.roll(index, 0) * f64::from(FULL_CHANCE) >= f64::from(note.chance))
            {
                continue;
            }
            if let Some(index) = self.active[..self.active_len]
                .iter()
                .position(|(pitch, _)| *pitch == note.pitch)
            {
                // The same note again: end the old one first.
                out.note_off(note.pitch);
                self.active_len -= 1;
                self.active[index] = self.active[self.active_len];
            }
            if self.active_len < MAX_ACTIVE {
                out.set_offsets(note.offsets);
                out.note_on(note.pitch, self.velocity(note, index));
                out.set_offsets(NoteOffsets::default());
                self.active[self.active_len] = (note.pitch, note.start + note.length);
                self.active_len += 1;
            }
        }
    }

    /// Give a random number from 0 to 1 for the note `index` in the current
    /// pass. `salt` gives other numbers for other uses of the same note.
    fn roll(&self, index: usize, salt: u64) -> f64 {
        let key = (index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ self.pass.wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
            ^ salt.wrapping_mul(0x1656_67b1_9e37_79f9);
        Random::new(self.seed ^ key).next_f64()
    }

    /// Give the velocity of one play of a note: a random value in its velocity range.
    fn velocity(&self, note: &Note, index: usize) -> u8 {
        if note.velocity_range == 0 {
            note.velocity
        } else {
            note.play_velocity(self.roll(index, 1))
        }
    }

    /// End the notes, and put the pitch bend, the mod wheel and the sustain back to rest.
    fn end_all(&mut self, out: &mut NoteBuffer) {
        self.end_notes(out);
        if self.controls_sent {
            self.controls_sent = false;
            for (kind, used) in REST_KINDS.into_iter().zip(self.rest) {
                if used {
                    out.push(MidiEvent::Control {
                        kind,
                        value: kind.rest(),
                    });
                }
            }
        }
    }

    fn end_notes(&mut self, out: &mut NoteBuffer) {
        for &(pitch, _) in &self.active[..self.active_len] {
            out.note_off(pitch);
        }
        self.active_len = 0;
    }

    /// Send the last value before the control cursor of each controller.
    fn chase(&mut self, out: &mut NoteBuffer) {
        let mut sent = [ControlKind::PitchBend; MAX_CHASE];
        let mut count = 0;
        for control in self.clip.controls()[..self.control_cursor].iter().rev() {
            if count == MAX_CHASE {
                break;
            }
            if sent[..count].contains(&control.kind) {
                continue;
            }
            sent[count] = control.kind;
            count += 1;
            out.push(MidiEvent::Control {
                kind: control.kind,
                value: control.value,
            });
            self.controls_sent = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::time::{TempoMap, TimeSignature};
    use sounder_model::Note;

    use sounder_core::midi::ControlPoint;

    use super::*;
    use crate::transport::{LoopRange, Transport};

    /// At 48 kHz and 120 BPM, one tick is 25 samples.
    fn transport() -> Transport {
        Transport::new(
            TempoMap::new(48_000.0, 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, 3_840.0).unwrap(),
            false,
        )
    }

    fn frame_of(transport: &Transport) -> TransportFrame {
        TransportFrame {
            playing: transport.is_playing(),
            position: transport.position(),
            generation: transport.generation(),
            samples_per_tick: transport.samples_per_tick(),
            loop_start: transport.active_loop_start(),
            read_ahead: 0.0,
            tempo_generation: transport.tempo_generation(),
        }
    }

    /// Run for `samples` samples. Give each event with its sample number.
    fn run(
        player: &mut MidiPlayer,
        transport: &mut Transport,
        samples: usize,
    ) -> Vec<(usize, MidiEvent)> {
        let mut events = Vec::new();
        for n in 0..samples {
            let mut buffer = NoteBuffer::default();
            player.next_frame(&frame_of(transport), &mut buffer);
            events.extend(buffer.events().iter().map(|e| (n, *e)));
            transport.step();
        }
        events
    }

    fn on(pitch: u8, velocity: u8) -> MidiEvent {
        MidiEvent::NoteOn { pitch, velocity }
    }

    fn off(pitch: u8) -> MidiEvent {
        MidiEvent::note_off(pitch)
    }

    fn bend(value: u16) -> MidiEvent {
        MidiEvent::Control {
            kind: ControlKind::PitchBend,
            value,
        }
    }

    fn clip(notes: &[(f64, f64, u8)], length: f64, looped: bool) -> Arc<MidiClip> {
        let notes = notes
            .iter()
            .map(|&(start, length, pitch)| Note {
                start,
                length,
                pitch,
                velocity: 100,
                chance: sounder_model::FULL_CHANCE,
                ..Default::default()
            })
            .collect();
        Arc::new(MidiClip::new(notes, length, looped))
    }

    #[test]
    fn notes_hold_over_a_tempo_change() {
        // One long note from tick 0 to tick 960.
        let mut player = MidiPlayer::new(clip(&[(0.0, 960.0, 60)], 960.0, false), 0.0, 960.0);
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 1_000);
        assert_eq!(events, [(0, on(60, 100))]);
        // A drag of the tempo field: many small changes while the note plays.
        for tempo in [124.0, 128.0, 132.0, 140.0] {
            t.set_tempo(tempo);
            assert!(run(&mut player, &mut t, 100).is_empty(), "{tempo}");
        }
    }

    #[test]
    fn notes_start_and_end_on_their_samples() {
        let mut player = MidiPlayer::new(
            clip(&[(0.0, 10.0, 60), (20.0, 4.0, 64)], 960.0, false),
            40.0,
            f64::INFINITY,
        );
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 2_000);
        // The clip starts at tick 40: sample 1000.
        assert_eq!(
            events,
            [
                (1_000, on(60, 100)),
                (1_250, off(60)),
                (1_500, on(64, 100)),
                (1_600, off(64))
            ]
        );
    }

    #[test]
    fn a_clip_that_starts_between_two_frames_plays_its_first_note() {
        // D89: at 25 samples a tick, tick 40.01 is between samples 1000 and
        // 1001. The note at the clip start plays at the first frame after it:
        // it must not count as a note before a jump.
        for start in [40.01, 40.5, 40.99] {
            let mut player =
                MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), start, f64::INFINITY);
            let mut t = transport();
            t.play();
            let events = run(&mut player, &mut t, 1_600);
            let frame = (start * 25.0_f64).ceil() as usize;
            assert_eq!(events.first(), Some(&(frame, on(60, 100))), "start {start}");
        }
    }

    #[test]
    fn a_launch_between_two_frames_plays_the_first_note() {
        let mut player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 0.0, 0.0);
        let mut t = transport();
        t.play();
        player.launch(40.3, f64::INFINITY);
        let events = run(&mut player, &mut t, 1_600);
        assert_eq!(events.first(), Some(&(1_008, on(60, 100))));
    }

    #[test]
    fn read_ahead_keeps_note_at_play_start() {
        // The graph reads 4 ticks ahead (100 samples of latency): the note at
        // tick 0 is in the read-ahead window at the play start, so it plays.
        let mut player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 0.0, 960.0);
        let mut t = transport();
        t.play();
        let mut buffer = NoteBuffer::default();
        let ahead = TransportFrame {
            position: t.position() + 4.0,
            read_ahead: 4.0,
            ..frame_of(&t)
        };
        player.next_frame(&ahead, &mut buffer);
        assert_eq!(buffer.events(), [on(60, 100)]);

        // Without the read-ahead window, a jump to tick 4 skips the note.
        let mut player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 0.0, 960.0);
        let mut buffer = NoteBuffer::default();
        let jump = TransportFrame {
            position: 4.0,
            ..frame_of(&t)
        };
        player.next_frame(&jump, &mut buffer);
        assert!(buffer.events().is_empty());
    }

    #[test]
    fn offset_skips_content_before_it() {
        // The clip starts at tick 0 and plays its content from tick 20: note 64 at once.
        let mut player = MidiPlayer::new(
            clip(
                &[(0.0, 10.0, 60), (20.0, 4.0, 64), (60.0, 4.0, 67)],
                960.0,
                false,
            ),
            0.0,
            f64::INFINITY,
        )
        .with_offset(20.0);
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 2_000);
        assert_eq!(
            events,
            [
                (0, on(64, 100)),
                (100, off(64)),
                (1_000, on(67, 100)),
                (1_100, off(67))
            ]
        );
    }

    #[test]
    fn looped_clip_repeats_and_ends_notes_at_loop_end() {
        let mut player = MidiPlayer::new(
            clip(&[(0.0, 10.0, 60), (30.0, 20.0, 62)], 40.0, true),
            0.0,
            100.0,
        );
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 3_000);
        let starts: Vec<usize> = events
            .iter()
            .filter(|(_, e)| *e == on(60, 100))
            .map(|(n, _)| *n)
            .collect();
        // Content of 40 ticks (1000 samples), region of 100 ticks: starts at 0, 1000, 2000.
        assert_eq!(starts, [0, 1_000, 2_000]);
        // The note 62 at tick 30 is longer than the loop: it ends at the loop end.
        assert!(events.contains(&(1_000, off(62))));
        assert!(events.contains(&(2_000, off(62))));
        // The third pass ends at tick 100 (sample 2500), before the note 62 at tick 110.
        let is_62 = |e: &MidiEvent| *e == on(62, 100) || *e == off(62);
        assert_eq!(events.iter().filter(|(_, e)| is_62(e)).count(), 4);
        assert!(player.is_quiet());
    }

    #[test]
    fn stop_and_jump_end_notes() {
        let mut player =
            MidiPlayer::new(clip(&[(0.0, 960.0, 60)], 960.0, false), 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 100);
        t.stop();
        let events = run(&mut player, &mut t, 10);
        assert_eq!(events, [(0, off(60))]);
        t.play();
        let events = run(&mut player, &mut t, 10);
        // The note started before the new position: it does not start again.
        assert!(events.is_empty());
        t.locate(0.0);
        let events = run(&mut player, &mut t, 10);
        assert_eq!(events, [(0, on(60, 100))]);
    }

    #[test]
    fn release_ends_notes_and_silences() {
        let mut player = MidiPlayer::new(
            clip(&[(0.0, 960.0, 60), (10.0, 10.0, 64)], 960.0, true),
            0.0,
            f64::INFINITY,
        );
        let mut t = transport();
        t.play();
        run(&mut player, &mut t, 10);
        player.release();
        let events = run(&mut player, &mut t, 1_000);
        assert_eq!(events, [(0, off(60))]);
        assert!(player.is_quiet());
    }

    #[test]
    fn one_shot_ends_after_content() {
        let player = MidiPlayer::new(clip(&[(0.0, 10.0, 60)], 960.0, false), 100.0, f64::INFINITY);
        assert!(!player.has_ended(500.0));
        assert!(player.has_ended(1_060.0));
    }

    #[test]
    fn note_chance_skips_some_passes() {
        let note = Note {
            start: 0.0,
            length: 2.0,
            pitch: 60,
            velocity: 100,
            chance: 50,
            ..Default::default()
        };
        let clip = Arc::new(MidiClip::new(vec![note], 4.0, true));
        let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        // 200 passes of 4 ticks (100 samples each).
        let events = run(&mut player, &mut t, 20_000);
        let starts = events.iter().filter(|(_, e)| *e == on(60, 100)).count();
        let ends = events.iter().filter(|(_, e)| *e == off(60)).count();
        assert!((60..=140).contains(&starts), "{starts}");
        assert!(ends + 1 >= starts, "each played note ends");
    }

    #[test]
    fn chance_is_the_same_for_the_same_play() {
        let note = Note {
            length: 2.0,
            chance: 50,
            ..Note::new(0.0, 2.0, 60, 100)
        };
        let clip = Arc::new(MidiClip::new(vec![note], 4.0, true));
        let play = || {
            let mut player = MidiPlayer::new(Arc::clone(&clip), 0.0, f64::INFINITY);
            let mut t = transport();
            t.play();
            run(&mut player, &mut t, 5_000)
        };
        assert_eq!(play(), play(), "a render gives the same notes each time");
    }

    #[test]
    fn muted_notes_do_not_play() {
        let muted = Note {
            muted: true,
            ..Note::new(0.0, 4.0, 60, 100)
        };
        let clip = Arc::new(MidiClip::new(
            vec![muted, Note::new(8.0, 4.0, 62, 90)],
            960.0,
            false,
        ));
        let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 1_000);
        assert_eq!(events, [(200, on(62, 90)), (300, off(62))]);
    }

    #[test]
    fn velocity_range_gives_velocities_in_the_range() {
        let note = Note {
            velocity_range: -40,
            ..Note::new(0.0, 2.0, 60, 100)
        };
        let clip = Arc::new(MidiClip::new(vec![note], 4.0, true));
        let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        let velocities: Vec<u8> = run(&mut player, &mut t, 10_000)
            .into_iter()
            .filter_map(|(_, e)| match e {
                MidiEvent::NoteOn { velocity, .. } => Some(velocity),
                _ => None,
            })
            .collect();
        assert_eq!(velocities.len(), 100);
        assert!(velocities.iter().all(|v| (60..=100).contains(v)));
        assert!(velocities.iter().any(|v| *v < 80), "the range is used");
    }

    #[test]
    fn looped_clip_repeats_from_loop_start() {
        // Notes at 0 and 4, clip of 8 ticks, loop from 4: 60 plays one time,
        // then 64 repeats each 4 ticks (100 samples).
        let base = MidiClip::new(
            vec![Note::new(0.0, 2.0, 60, 100), Note::new(4.0, 2.0, 64, 100)],
            8.0,
            true,
        );
        let clip = Arc::new(base.with_loop(4.0, 8.0));
        assert_eq!(clip.loop_start(), 4.0);
        let mut player = MidiPlayer::new(clip, 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        let starts: Vec<(usize, MidiEvent)> = run(&mut player, &mut t, 500)
            .into_iter()
            .filter(|(_, e)| matches!(e, MidiEvent::NoteOn { .. }))
            .collect();
        assert_eq!(
            starts,
            [
                (0, on(60, 100)),
                (100, on(64, 100)),
                (200, on(64, 100)),
                (300, on(64, 100)),
                (400, on(64, 100))
            ]
        );
    }

    #[test]
    fn same_pitch_again_ends_old_note_first() {
        let mut player = MidiPlayer::new(
            clip(&[(0.0, 100.0, 60), (10.0, 10.0, 60)], 960.0, false),
            0.0,
            f64::INFINITY,
        );
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 300);
        assert_eq!(
            events[..3],
            [(0, on(60, 100)), (250, off(60)), (250, on(60, 100))]
        );
    }

    #[test]
    fn controls_play_chase_and_rest() {
        let point = |tick: f64, value: u16| ControlPoint {
            tick,
            kind: ControlKind::PitchBend,
            value,
        };
        let data = Arc::new(
            MidiClip::new(Vec::new(), 960.0, false)
                .with_controls(vec![point(10.0, 9_000), point(20.0, 10_000)]),
        );
        let mut player = MidiPlayer::new(Arc::clone(&data), 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        let events = run(&mut player, &mut t, 600);
        assert_eq!(events, [(250, bend(9_000)), (500, bend(10_000))]);
        // A stop puts the bend back to the center.
        t.stop();
        assert_eq!(run(&mut player, &mut t, 10), [(0, bend(8_192))]);
        // A jump between the values sends the last value before the position.
        t.locate(15.0);
        t.play();
        assert_eq!(run(&mut player, &mut t, 10), [(0, bend(9_000))]);
    }

    #[test]
    fn edited_clip_continues_from_old_position() {
        let mut old = MidiPlayer::new(
            clip(&[(0.0, 100.0, 60), (10.0, 10.0, 62)], 960.0, true),
            0.0,
            f64::INFINITY,
        );
        let mut t = transport();
        t.play();
        run(&mut old, &mut t, 300);
        let mut new = MidiPlayer::new(
            clip(
                &[(0.0, 100.0, 60), (5.0, 10.0, 64), (20.0, 10.0, 65)],
                960.0,
                true,
            ),
            100.0,
            f64::INFINITY,
        );
        new.take_edited_state_from(&old);
        let events = run(&mut new, &mut t, 2_500);
        // Note 64 at tick 5 is in the past: only note 65 starts. The notes
        // of the old clip continue and end at their old ends.
        assert_eq!(
            events,
            [
                (200, off(62)),
                (200, on(65, 100)),
                (450, off(65)),
                (2_200, off(60))
            ]
        );
    }

    #[test]
    fn state_moves_to_player_with_same_clip() {
        let data = clip(&[(0.0, 960.0, 60)], 960.0, false);
        let mut old = MidiPlayer::new(Arc::clone(&data), 0.0, f64::INFINITY);
        let mut t = transport();
        t.play();
        run(&mut old, &mut t, 10);
        let mut new = MidiPlayer::new(Arc::clone(&data), 0.0, f64::INFINITY);
        assert!(new.take_state_from(&old));
        assert!(!new.is_quiet());
        let mut other = MidiPlayer::new(clip(&[], 960.0, false), 0.0, f64::INFINITY);
        assert!(!other.take_state_from(&old), "the notes of `old` must end");
    }
}
