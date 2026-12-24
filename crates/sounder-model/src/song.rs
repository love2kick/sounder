//! The song data of the arrangement: locators, the tempo map and the groove pool.
//!
//! - A [`Locator`] is a named position on the timeline.
//! - [`TempoPoint`]s change the tempo. A point with `ramp` moves the tempo in
//!   a line to the next point. [`SongModel::tempo_steps`] gives the ramp as
//!   steps of [`RAMP_STEP_TICKS`], so the tempo is constant between two steps.
//! - [`SignatureChange`]s change the time signature on a bar line.
//! - A [`Groove`] moves notes in time and changes their velocity in a
//!   pattern that repeats. A commit writes the groove into the notes of a clip.

use serde::{Deserialize, Serialize};
use sounder_core::time::{TICKS_PER_QUARTER, TempoTimeline, TimeSignature};

use crate::automation::{AutomationLane, POINT_EPSILON};
use crate::midi::Note;

/// The length of one tempo step of a ramp, in ticks (a 1/32 note).
pub const RAMP_STEP_TICKS: f64 = TICKS_PER_QUARTER as f64 / 8.0;

/// A named position on the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Locator {
    /// The position in ticks.
    pub tick: f64,
    /// The name for people.
    pub name: String,
}

/// A tempo point of the tempo map.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TempoPoint {
    /// The position in ticks.
    pub tick: f64,
    /// The tempo in quarter notes per minute.
    pub tempo: f64,
    /// Tells if the tempo moves in a line to the next point.
    #[serde(default)]
    pub ramp: bool,
}

/// A time signature change.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SignatureChange {
    /// The position in ticks. The change applies at the next bar line.
    pub tick: f64,
    /// The beats in one bar.
    pub numerator: u8,
    /// The note value of one beat.
    pub denominator: u8,
}

impl SignatureChange {
    /// The time signature, or `None` for values that are not valid.
    pub fn signature(&self) -> Option<TimeSignature> {
        TimeSignature::new(self.numerator, self.denominator)
    }
}

/// A groove: a timing and velocity pattern on a grid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Groove {
    /// The name for people.
    pub name: String,
    /// The grid step in ticks.
    pub base: f64,
    /// The time shift of each step of the pattern, as a part of the grid step (-0.5 to 0.5).
    pub timing: Vec<f32>,
    /// The velocity change of each step of the pattern, in velocity steps (-127 to 127).
    pub velocity: Vec<f32>,
}

/// How strongly a groove commit acts. Each value is 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GrooveAmounts {
    /// Moves each note to its grid step first.
    pub quantize: f32,
    /// Applies the timing of the groove.
    pub timing: f32,
    /// Applies the velocity of the groove.
    pub velocity: f32,
}

impl Default for GrooveAmounts {
    fn default() -> Self {
        Self {
            quantize: 0.0,
            timing: 1.0,
            velocity: 1.0,
        }
    }
}

impl Groove {
    /// Make a swing groove: every second step of `base` is late by `swing`
    /// (0.5 is a straight beat, 0.75 a full triplet feel).
    pub fn swing(name: &str, base: f64, swing: f32) -> Self {
        Self {
            name: name.to_owned(),
            base,
            timing: vec![0.0, (swing - 0.5) * 2.0 * 0.5],
            velocity: vec![0.0, -10.0],
        }
    }

    /// The factory grooves of the pool.
    pub fn factory() -> Vec<Self> {
        let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
        let eighth = f64::from(TICKS_PER_QUARTER) / 2.0;
        vec![
            Self::swing("Swing 16 54%", sixteenth, 0.54),
            Self::swing("Swing 16 58%", sixteenth, 0.58),
            Self::swing("Swing 16 62%", sixteenth, 0.62),
            Self::swing("Swing 16 66%", sixteenth, 0.66),
            Self::swing("Swing 8 58%", eighth, 0.58),
            Self::swing("Swing 8 66%", eighth, 0.66),
            Self {
                name: "Push 16".to_owned(),
                base: sixteenth,
                timing: vec![0.0, -0.06, 0.02, -0.08],
                velocity: vec![12.0, -14.0, 4.0, -10.0],
            },
            Self {
                name: "Lazy 8".to_owned(),
                base: eighth,
                timing: vec![0.04, 0.12],
                velocity: vec![6.0, -8.0],
            },
        ]
    }

    /// Give the groove of notes: the mean time shift and velocity change of
    /// each step of a pattern of `steps` grid steps of `base` ticks.
    ///
    /// Gives `None` if no note is near a grid step.
    pub fn extract(name: &str, notes: &[Note], base: f64, steps: usize) -> Option<Self> {
        let steps = steps.max(1);
        let mut timing = vec![(0.0_f64, 0_u32); steps];
        let mut velocity = vec![(0.0_f64, 0_u32); steps];
        let mean_velocity =
            notes.iter().map(|n| f64::from(n.velocity)).sum::<f64>() / notes.len().max(1) as f64;
        for note in notes {
            let step = (note.start / base).round();
            let offset = (note.start - step * base) / base;
            if offset.abs() > 0.5 {
                continue;
            }
            let index = (step.max(0.0) as usize) % steps;
            timing[index].0 += offset;
            timing[index].1 += 1;
            velocity[index].0 += f64::from(note.velocity) - mean_velocity;
            velocity[index].1 += 1;
        }
        if timing.iter().all(|t| t.1 == 0) {
            return None;
        }
        let mean = |(sum, count): (f64, u32)| {
            if count == 0 {
                0.0
            } else {
                (sum / f64::from(count)) as f32
            }
        };
        Some(Self {
            name: name.to_owned(),
            base,
            timing: timing.into_iter().map(mean).collect(),
            velocity: velocity.into_iter().map(mean).collect(),
        })
    }

    /// Write the groove into notes. The notes stay sorted by start.
    pub fn apply(&self, notes: &mut [Note], amounts: GrooveAmounts) {
        if self.base <= 0.0 || self.timing.is_empty() {
            return;
        }
        for note in notes.iter_mut() {
            let step = (note.start / self.base).round();
            let grid = step * self.base;
            let index = (step.max(0.0) as usize) % self.timing.len();
            let quantized = note.start + (grid - note.start) * f64::from(amounts.quantize);
            let shift = f64::from(self.timing[index] * amounts.timing) * self.base;
            note.start = (quantized + shift).max(0.0);
            let change = self.velocity.get(index).copied().unwrap_or(0.0) * amounts.velocity;
            note.velocity = (f32::from(note.velocity) + change)
                .round()
                .clamp(1.0, 127.0) as u8;
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    }
}

/// The song data of a project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongModel {
    /// The locators, sorted by position.
    pub locators: Vec<Locator>,
    /// The tempo points, sorted by position.
    pub tempo: Vec<TempoPoint>,
    /// The time signature changes, sorted by position.
    pub signatures: Vec<SignatureChange>,
    /// The groove pool.
    pub grooves: Vec<Groove>,
    /// The arrangement automation of the master.
    pub master_automation: Vec<AutomationLane>,
    /// Tells if the lanes of the master show as one thin strip.
    pub master_lanes_folded: bool,
    /// The scale of the project, or `None` for no scale. The clip editor
    /// and the MIDI tools use it.
    pub scale: Option<ProjectScale>,
    /// Tells if an arrangement loop recording keeps only the notes of the
    /// last pass. If not (the default), it keeps the notes of all passes.
    pub last_pass_only: bool,
    /// The number of the last "Capture MIDI" clip, for the clip names.
    pub captures: u32,
    /// The device and instrument boxes that the device panel shows collapsed.
    pub collapsed: Vec<CollapsedBox>,
}

/// A box of the device panel that shows only its title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CollapsedBox {
    /// A device (an effect, a rack or a plugin).
    Device(crate::device::DeviceId),
    /// The instrument of a track.
    Instrument(crate::project::TrackId),
}

/// The scale of a project: a root note and a scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectScale {
    /// The root note from 0 (C) to 11 (B).
    pub root: u8,
    /// The scale.
    pub scale: sounder_core::midi::Scale,
}

impl ProjectScale {
    /// The name for people, for example "D minor".
    pub fn name(self) -> String {
        format!(
            "{} {}",
            sounder_core::midi::NOTE_NAMES[usize::from(self.root % 12)],
            self.scale.name().to_lowercase()
        )
    }

    /// Give the note number of a scale degree (0 is the root of the scale) in
    /// the octave `octave` (3 for C3). Degrees past the scale continue in the
    /// next octaves. The number can be outside of the MIDI range.
    pub fn degree_pitch(self, octave: i32, degree: i32) -> i32 {
        let steps: Vec<i32> = (0..12)
            .filter(|s| self.scale.mask() & (1 << s) != 0)
            .collect();
        let size = steps.len() as i32;
        let base = (octave + 1) * 12 + i32::from(self.root);
        base + degree.div_euclid(size) * 12 + steps[degree.rem_euclid(size) as usize]
    }
}

impl SongModel {
    /// Put the time ranges `parts` (start and end ticks) of the locators, the
    /// tempo points and the time signature changes one after the other from
    /// tick 0. `tempo` (BPM) and `signature` are the values at the song start.
    ///
    /// Each part keeps its tempo and its meter: a point at its start sets them
    /// if the part before it ends with other values. A tempo ramp that a part
    /// cuts ends at the edge with the tempo that it has there.
    pub fn arrange(&mut self, parts: &[(f64, f64)], tempo: f64, signature: TimeSignature) {
        let map = self.timeline(48_000.0, tempo, signature);
        let (mut locators, mut points, mut changes) = (Vec::new(), Vec::new(), Vec::new());
        let (mut last_tempo, mut last_signature) = (tempo, signature);
        let mut at = 0.0;
        for &(start, end) in parts.iter().filter(|p| p.1 > p.0) {
            let inside = |tick: f64| tick >= start - POINT_EPSILON && tick < end - POINT_EPSILON;
            let moved = |tick: f64| (tick - start + at).max(at);
            locators.extend(
                self.locators
                    .iter()
                    .filter(|l| inside(l.tick))
                    .map(|l| Locator {
                        tick: moved(l.tick),
                        name: l.name.clone(),
                    }),
            );

            let first = points.len();
            points.extend(
                self.tempo
                    .iter()
                    .filter(|p| inside(p.tick))
                    .map(|p| TempoPoint {
                        tick: moved(p.tick),
                        ..*p
                    }),
            );
            let (now, ramp) = self.ramp_at(start).unwrap_or((tempo, false));
            let has_start = points
                .get(first)
                .is_some_and(|p: &TempoPoint| p.tick <= at + POINT_EPSILON);
            if !has_start && (now != last_tempo || ramp) {
                points.insert(
                    first,
                    TempoPoint {
                        tick: at,
                        tempo: now,
                        ramp,
                    },
                );
            }
            if let Some(last) = points[first..].last().copied() {
                last_tempo = last.tempo;
                if last.ramp && end.is_finite() {
                    let edge = at + end - start - 1.0;
                    last_tempo = self.ramp_at(end - 1.0).map_or(last.tempo, |r| r.0);
                    points.push(TempoPoint {
                        tick: edge,
                        tempo: last_tempo,
                        ramp: false,
                    });
                }
            }

            let first = changes.len();
            changes.extend(self.signatures.iter().filter(|c| inside(c.tick)).map(|c| {
                SignatureChange {
                    tick: moved(c.tick),
                    ..*c
                }
            }));
            let now = map.state_at(start).signature;
            let has_start = changes
                .get(first)
                .is_some_and(|c: &SignatureChange| c.tick <= at + POINT_EPSILON);
            if !has_start && now != last_signature {
                changes.insert(
                    first,
                    SignatureChange {
                        tick: at,
                        numerator: now.numerator(),
                        denominator: now.denominator(),
                    },
                );
            }
            last_signature = changes[first..]
                .last()
                .and_then(SignatureChange::signature)
                .unwrap_or(last_signature);
            at += end - start;
        }
        (self.locators, self.tempo, self.signatures) = (locators, points, changes);
        self.sort();
    }

    /// Give the range from `start` to `end` ticks one tempo and one time
    /// signature, and remove its locators. `song` has the values at the song
    /// start. With `keep_after`, the song after `end` keeps its tempo and its
    /// time signature. A tempo ramp that the range cuts ends before it with
    /// the tempo that it has there.
    pub fn set_range(
        &mut self,
        (start, end): (f64, f64),
        (tempo, signature): (f64, TimeSignature),
        song: (f64, TimeSignature),
        keep_after: bool,
    ) {
        let map = self.timeline(48_000.0, song.0, song.1);
        let at = |tick: f64| {
            let (tempo, ramp) = self.ramp_at(tick).unwrap_or((song.0, false));
            (tempo, ramp, map.state_at(tick).signature)
        };
        let after = at(end);
        let (mut before, _, before_signature) = at((start - 1.0).max(0.0));
        let ramps_in = start > 0.0
            && (self.tempo.iter().rfind(|p| p.tick < start - POINT_EPSILON))
                .is_some_and(|p| p.ramp);
        let outside = |tick: f64| tick < start - POINT_EPSILON || tick >= end - POINT_EPSILON;
        self.locators.retain(|l| outside(l.tick));
        self.tempo.retain(|p| outside(p.tick));
        self.signatures.retain(|c| outside(c.tick));
        let point = |tick: f64, tempo: f64, ramp: bool| TempoPoint { tick, tempo, ramp };
        let change = |tick: f64, signature: TimeSignature| SignatureChange {
            tick,
            numerator: signature.numerator(),
            denominator: signature.denominator(),
        };
        if ramps_in {
            self.tempo.push(point(start - 1.0, before, false));
        }
        if start == 0.0 {
            // No tick before the range: the song start gives the values.
            before = song.0;
        }
        if tempo != before {
            self.tempo.push(point(start, tempo, false));
        }
        let before_signature = if start == 0.0 {
            song.1
        } else {
            before_signature
        };
        if signature != before_signature {
            self.signatures.push(change(start, signature));
        }
        if keep_after {
            let has = |tick: f64| (tick - end).abs() <= POINT_EPSILON;
            if (after.0 != tempo || after.1) && !self.tempo.iter().any(|p| has(p.tick)) {
                self.tempo.push(point(end, after.0, after.1));
            }
            if after.2 != signature && !self.signatures.iter().any(|c| has(c.tick)) {
                self.signatures.push(change(end, after.2));
            }
        }
        self.sort();
    }

    /// Give the tempo at `tick` with the exact value in a ramp, and tell if
    /// the tempo moves in a ramp there. Gives `None` before the first point.
    fn ramp_at(&self, tick: f64) -> Option<(f64, bool)> {
        let index = self
            .tempo
            .partition_point(|p| p.tick <= tick + POINT_EPSILON)
            .checked_sub(1)?;
        let point = self.tempo[index];
        Some(match self.tempo.get(index + 1).filter(|_| point.ramp) {
            Some(next) => {
                let part = (tick - point.tick) / (next.tick - point.tick);
                (
                    point.tempo + (next.tempo - point.tempo) * part.clamp(0.0, 1.0),
                    true,
                )
            }
            None => (point.tempo, false),
        })
    }

    /// Sort the locators, tempo points and signature changes by position.
    pub fn sort(&mut self) {
        self.locators.sort_by(|a, b| a.tick.total_cmp(&b.tick));
        self.tempo.sort_by(|a, b| a.tick.total_cmp(&b.tick));
        self.signatures.sort_by(|a, b| a.tick.total_cmp(&b.tick));
    }

    /// Give the tempo map as (tick, tempo) steps. A ramp becomes steps of
    /// [`RAMP_STEP_TICKS`]: each step has the tempo of the ramp at its middle.
    pub fn tempo_steps(&self) -> Vec<(f64, f64)> {
        let mut steps = Vec::new();
        for (index, point) in self.tempo.iter().enumerate() {
            steps.push((point.tick, point.tempo));
            let Some(next) = self.tempo.get(index + 1).filter(|_| point.ramp) else {
                continue;
            };
            let span = next.tick - point.tick;
            let mut tick = point.tick + RAMP_STEP_TICKS;
            while tick < next.tick - 1e-6 {
                let part = (tick + RAMP_STEP_TICKS / 2.0 - point.tick) / span;
                steps.push((
                    tick,
                    point.tempo + (next.tempo - point.tempo) * part.min(1.0),
                ));
                tick += RAMP_STEP_TICKS;
            }
            // The first step of the ramp also has the middle value.
            if let Some(first) = steps.iter_mut().rev().find(|s| s.0 == point.tick) {
                let part = (RAMP_STEP_TICKS / 2.0 / span).min(1.0);
                first.1 = point.tempo + (next.tempo - point.tempo) * part;
            }
        }
        steps
    }

    /// Give the signature changes with valid values.
    pub fn signature_steps(&self) -> Vec<(f64, TimeSignature)> {
        self.signatures
            .iter()
            .filter_map(|change| Some((change.tick, change.signature()?)))
            .collect()
    }

    /// Give the tempo timeline of the song with the start tempo and signature.
    pub fn timeline(
        &self,
        sample_rate: f64,
        tempo: f64,
        signature: TimeSignature,
    ) -> TempoTimeline {
        TempoTimeline::new(
            sample_rate,
            tempo,
            signature,
            &self.tempo_steps(),
            &self.signature_steps(),
        )
    }

    /// Tell if the song has tempo or time signature changes.
    pub fn has_tempo_changes(&self) -> bool {
        !self.tempo.is_empty() || !self.signatures.is_empty()
    }

    /// Give the next locator after `tick`, or `None`.
    pub fn next_locator(&self, tick: f64) -> Option<&Locator> {
        self.locators.iter().find(|l| l.tick > tick + 1.0)
    }

    /// Give the last locator before `tick`, or `None`.
    pub fn previous_locator(&self, tick: f64) -> Option<&Locator> {
        self.locators.iter().rev().find(|l| l.tick < tick - 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, velocity: u8) -> Note {
        Note {
            start,
            length: 100.0,
            pitch: 60,
            velocity,
            chance: crate::FULL_CHANCE,
            ..Default::default()
        }
    }

    const BAR: f64 = 3840.0;

    fn change(bar: f64, numerator: u8, denominator: u8) -> SignatureChange {
        SignatureChange {
            tick: bar * BAR,
            numerator,
            denominator,
        }
    }

    #[test]
    fn a_cut_keeps_the_signature_of_the_music_after_it() {
        // 4/4, then 3/4 from bar 5 (tick 15360) and 6/8 from bar 9. Delete
        // bars 4 to 5: the music after the cut stays in 3/4, and the 6/8
        // change moves back with the time.
        let mut song = SongModel {
            signatures: vec![change(4.0, 3, 4), change(8.0, 6, 8)],
            ..SongModel::default()
        };
        let four = TimeSignature::default();
        let without = |start: f64, end: f64| [(0.0, start * BAR), (end * BAR, f64::INFINITY)];
        song.arrange(&without(3.0, 4.5), 120.0, four);
        assert_eq!(song.signatures, [change(3.0, 3, 4), change(6.5, 6, 8)]);
        // A change at the cut wins over the change of the range.
        let mut song = SongModel {
            signatures: vec![change(2.0, 7, 8), change(3.0, 5, 4)],
            ..SongModel::default()
        };
        song.arrange(&without(2.0, 3.0), 120.0, four);
        assert_eq!(song.signatures, [change(2.0, 5, 4)]);
    }

    #[test]
    fn a_range_gets_its_time_and_the_song_around_it_keeps_its_own() {
        let four = TimeSignature::default();
        let three = TimeSignature::new(3, 4).unwrap();
        let point = |bar: f64, tempo: f64, ramp: bool| TempoPoint {
            tick: bar * BAR,
            tempo,
            ramp,
        };
        let locator = |bar: f64| Locator {
            tick: bar * BAR,
            name: format!("bar {bar}"),
        };
        // A ramp from 100 to 200 BPM in bars 0 to 10, then 6/8 from bar 5.
        let song = SongModel {
            locators: vec![locator(0.0), locator(4.0), locator(6.0)],
            tempo: vec![point(0.0, 100.0, true), point(10.0, 200.0, false)],
            signatures: vec![change(5.0, 6, 8)],
            ..SongModel::default()
        };
        let mut cut = song.clone();
        cut.set_range((2.0 * BAR, 6.0 * BAR), (90.0, three), (120.0, four), true);
        assert_eq!(cut.locators, [locator(0.0), locator(6.0)]);
        let end = cut.tempo[1];
        assert_eq!((end.tick, end.ramp), (2.0 * BAR - 1.0, false));
        assert!((end.tempo - 120.0).abs() < 0.01, "{end:?}");
        let rest = [
            point(2.0, 90.0, false),
            point(6.0, 160.0, true),
            point(10.0, 200.0, false),
        ];
        assert_eq!(cut.tempo[2..], rest);
        assert_eq!(cut.signatures, [change(2.0, 3, 4), change(6.0, 6, 8)]);

        // At the end of the song, nothing after the range needs a point.
        let mut end = song.clone();
        end.set_range(
            (12.0 * BAR, 14.0 * BAR),
            (120.0, four),
            (120.0, four),
            false,
        );
        assert_eq!(end.tempo[2..], [point(12.0, 120.0, false)]);
        assert_eq!(end.signatures[1..], [change(12.0, 4, 4)]);

        // The values of the song need no point, also from tick 0.
        let mut plain = SongModel::default();
        plain.set_range((0.0, BAR), (120.0, four), (120.0, four), true);
        plain.set_range((BAR, 2.0 * BAR), (90.0, four), (120.0, four), true);
        plain.set_range((2.0 * BAR, 3.0 * BAR), (120.0, four), (120.0, four), false);
        assert_eq!(
            plain.tempo,
            [point(1.0, 90.0, false), point(2.0, 120.0, false)]
        );
        assert!(plain.signatures.is_empty() && plain.locators.is_empty());
    }

    #[test]
    fn swapped_parts_keep_their_tempo_meter_and_locators() {
        let point = |bar: f64, tempo: f64, ramp: bool| TempoPoint {
            tick: bar * BAR,
            tempo,
            ramp,
        };
        let locator = |bar: f64, name: &str| Locator {
            tick: bar * BAR,
            name: name.into(),
        };
        // A in bars 2 and 3 at 120 with a ramp over its end, B from bar 4 in 3/4.
        let mut song = SongModel {
            locators: vec![locator(1.0, "A"), locator(3.0, "B")],
            tempo: vec![point(2.0, 100.0, true), point(4.0, 140.0, false)],
            signatures: vec![change(3.0, 3, 4)],
            ..SongModel::default()
        };
        let parts = [(0.0, BAR), (3.0 * BAR, 5.25 * BAR), (BAR, 3.0 * BAR)];
        song.arrange(&parts, 120.0, TimeSignature::default());
        assert_eq!(song.locators, [locator(1.0, "B"), locator(3.25, "A")]);
        // B starts in the middle of the ramp, at 120 BPM. A starts at 120, its
        // ramp ends one tick before the song end with the tempo of there.
        let last = song.tempo.pop().unwrap();
        assert_eq!(
            song.tempo,
            [
                point(1.0, 120.0, true),
                point(2.0, 140.0, false),
                point(3.25, 120.0, false),
                point(4.25, 100.0, true),
            ]
        );
        assert_eq!((last.tick, last.ramp), (5.25 * BAR - 1.0, false));
        assert!((last.tempo - 120.0).abs() < 0.01, "{last:?}");
        assert_eq!(song.signatures, [change(1.0, 3, 4), change(3.25, 4, 4)]);
    }

    #[test]
    fn ramp_becomes_steps_with_middle_values() {
        let song = SongModel {
            tempo: vec![
                TempoPoint {
                    tick: 0.0,
                    tempo: 100.0,
                    ramp: true,
                },
                TempoPoint {
                    tick: 480.0,
                    tempo: 140.0,
                    ramp: false,
                },
            ],
            ..SongModel::default()
        };
        let steps = song.tempo_steps();
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[0], (0.0, 105.0));
        assert_eq!(steps[3], (360.0, 135.0));
        assert_eq!(steps[4], (480.0, 140.0));
    }

    #[test]
    fn swing_moves_every_second_step() {
        let groove = Groove::swing("s", 240.0, 0.66);
        let mut notes = vec![note(0.0, 100), note(240.0, 100), note(480.0, 100)];
        groove.apply(&mut notes, GrooveAmounts::default());
        assert_eq!(notes[0].start, 0.0);
        assert!((notes[1].start - (240.0 + 0.16 * 240.0)).abs() < 1e-3);
        assert_eq!(notes[2].start, 480.0);
        assert_eq!(notes[1].velocity, 90);
    }

    #[test]
    fn extract_finds_the_shift_of_late_notes() {
        let notes = vec![
            note(0.0, 110),
            note(260.0, 90),
            note(480.0, 110),
            note(740.0, 90),
        ];
        let groove = Groove::extract("x", &notes, 240.0, 2).unwrap();
        assert_eq!(groove.timing[0], 0.0);
        assert!((groove.timing[1] - 20.0 / 240.0).abs() < 1e-6);
        assert_eq!(groove.velocity, [10.0, -10.0]);
        // Applying the groove to straight notes gives the played notes back.
        let mut straight = vec![note(0.0, 100), note(240.0, 100)];
        groove.apply(&mut straight, GrooveAmounts::default());
        assert!((straight[1].start - 260.0).abs() < 1e-3);
        assert!(Groove::extract("y", &[], 240.0, 2).is_none());
    }

    #[test]
    fn quantize_amount_moves_to_grid_first() {
        let groove = Groove {
            name: "none".to_owned(),
            base: 240.0,
            timing: vec![0.0],
            velocity: vec![0.0],
        };
        let mut notes = vec![note(250.0, 100)];
        groove.apply(
            &mut notes,
            GrooveAmounts {
                quantize: 0.5,
                ..GrooveAmounts::default()
            },
        );
        assert_eq!(notes[0].start, 245.0);
    }

    #[test]
    fn locators_next_and_previous() {
        let song = SongModel {
            locators: vec![
                Locator {
                    tick: 0.0,
                    name: "A".into(),
                },
                Locator {
                    tick: 3840.0,
                    name: "B".into(),
                },
            ],
            ..SongModel::default()
        };
        assert_eq!(song.next_locator(0.0).unwrap().name, "B");
        assert_eq!(song.previous_locator(3840.0).unwrap().name, "A");
        assert!(song.next_locator(3840.0).is_none());
    }
}
