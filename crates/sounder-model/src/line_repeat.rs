//! How often a slot clip plays in its line, and where each pass starts.
//!
//! A clip with a [`LineRepeat`] starts again with each pass of its line, and its repeats stay on
//! the grid of the line. The step from one pass of the clip to the next is:
//!
//! 1. The length of the clip, if it is whole beats.
//! 2. If not, the smallest number of beats that divides the bar and holds the clip.
//! 3. If the clip is longer than a bar, the next whole bar.
//!
//! The rest of the step is silent. Thus each repeat is at the same place in its bar, and a clip
//! without whole beats never moves against the other clips. The line end cuts the last pass.
//!
//! The engine, [`SlotModel::timeline_clips`] and the window use the same [`RepeatPlan`].

use serde::{Deserialize, Serialize};
use sounder_core::time::TimeSignature;

use crate::clip::ClipParams;
use crate::session::{SlotClip, SlotModel};

/// The most repeats of a clip in its line that the user can set.
pub const MAX_CLIP_REPEATS: u32 = 64;

/// The ticks that all passes of a clip in a line can be away from the grid and still join
/// without a cut: the frames of a sample are rarely exact ticks.
const JOIN_TOLERANCE: f64 = 1.0;

/// The part of a bar that a clip can be longer than a step: the end of a sample is rarely exact.
const LONG_TOLERANCE: f64 = 0.02;

/// The part of a beat that a clip can be away from whole beats and still counts as whole beats.
const BEAT_TOLERANCE: f64 = 0.02;

/// The ticks that a position can be before a pass and still is in it: the sums are not exact.
const EPSILON: f64 = 1e-4;

/// The repeats of a slot clip on the grid of its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineRepeat {
    /// The clip repeats to the end of the line.
    Fill,
    /// The clip plays this many times from the start of the line. Then it is silent to the line end.
    Times(u32),
}

/// How often a slot clip plays: the choice of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipRepeat {
    /// One time after a launch. It is silent then, also when its line plays on.
    Once,
    /// A number of times in each pass of the line.
    Times(u32),
    /// To the end of the line, in each pass of the line.
    Fill,
    /// Again and again with its own length, until a stop. The line has no effect.
    Loop,
}

/// The times of a line that give the grid of its clips, in ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineGrid {
    /// The length of one pass of the line.
    pub length: f64,
    /// The length of a bar.
    pub bar: f64,
    /// The length of a beat.
    pub beat: f64,
}

impl LineGrid {
    /// Make the grid of a line of `bars` bars.
    pub fn new(bars: u32, signature: TimeSignature) -> Self {
        let bar = f64::from(signature.ticks_per_bar());
        Self {
            length: f64::from(bars) * bar,
            bar,
            beat: f64::from(signature.ticks_per_beat()),
        }
    }

    /// Give the step from one pass of a clip of `content` ticks to the next (see the module text).
    pub fn step(&self, content: f64) -> f64 {
        let beats = content / self.beat;
        if beats.round() >= 1.0 && (beats - beats.round()).abs() <= BEAT_TOLERANCE {
            return beats.round() * self.beat;
        }
        let least = content - LONG_TOLERANCE * self.bar;
        let in_bar = (self.bar / self.beat).round().max(1.0) as u32;
        let part = (1..=in_bar).filter(|n| in_bar.is_multiple_of(*n));
        part.map(|n| f64::from(n) * self.beat)
            .find(|step| *step >= least)
            .unwrap_or_else(|| (least / self.bar).ceil() * self.bar)
    }
}

/// One start of a clip: the player plays it from here with no other start. The ticks count from
/// the launch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Round {
    /// The start.
    pub start: f64,
    /// The length that sounds. It can be infinite.
    pub length: f64,
    /// Tells if the content repeats in this length.
    pub looped: bool,
    /// The start of the next round. It is infinite if none comes.
    pub next: f64,
}

/// The passes of a clip in its line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepeatPlan {
    /// The length of the content in ticks.
    content: f64,
    /// The ticks from one pass to the next.
    step: f64,
    /// The passes in one period.
    passes: u32,
    /// The time after which the passes start again: the line, or the step of a longer clip.
    period: f64,
    /// Tells if the content joins its next pass without a gap or a cut.
    joins: bool,
    /// Tells if one round plays until a stop.
    endless: bool,
}

impl RepeatPlan {
    /// Make the plan of a clip of `content` ticks. `can_join` tells if the end of the content can
    /// go on at its start: it has no long fade there.
    pub fn new(repeat: LineRepeat, content: f64, can_join: bool, line: &LineGrid) -> Self {
        let content = content.max(EPSILON);
        let step = line.step(content);
        let period = if step > line.length + EPSILON {
            step
        } else {
            line.length
        };
        let room = ((period - EPSILON) / step).ceil().max(1.0) as u32;
        let passes = match repeat {
            LineRepeat::Fill => room,
            LineRepeat::Times(times) => times.clamp(1, room),
        };
        let away = (content - step).abs() * f64::from(room);
        let joins = can_join && away < JOIN_TOLERANCE;
        let whole = (f64::from(room) * step - period).abs() < EPSILON;
        Self {
            content,
            step,
            passes,
            period,
            joins,
            endless: joins && whole && repeat == LineRepeat::Fill,
        }
    }

    /// The ticks from one pass of the clip to the next.
    pub fn step(&self) -> f64 {
        self.step
    }

    /// The passes in one pass of the line. The line end can cut the last one.
    pub fn passes(&self) -> u32 {
        self.passes
    }

    /// Tell if one round plays until a stop: the clip is a loop that fits into its line.
    pub fn is_endless(&self) -> bool {
        self.endless
    }

    /// Tell if the passes start again after `length` ticks, the length of a line.
    pub fn fits(&self, length: f64) -> bool {
        (self.period - length).abs() < JOIN_TOLERANCE
    }

    /// Give the round that plays, or that played last, `elapsed` ticks after the launch.
    pub fn round_at(&self, elapsed: f64) -> Round {
        if self.endless {
            return Round {
                start: 0.0,
                length: f64::INFINITY,
                looped: true,
                next: f64::INFINITY,
            };
        }
        let elapsed = elapsed.max(0.0) + EPSILON;
        let first = (elapsed / self.period).floor() * self.period;
        let end = first + self.period;
        if self.joins && self.passes > 1 {
            return Round {
                start: first,
                length: (f64::from(self.passes) * self.step).min(self.period),
                looped: true,
                next: end,
            };
        }
        let last = f64::from(self.passes - 1);
        let pass = ((elapsed - first) / self.step).floor().min(last);
        let start = first + pass * self.step;
        Round {
            start,
            length: self.content.min(self.step).min(end - start),
            looped: false,
            next: if pass < last { start + self.step } else { end },
        }
    }

    /// Give the round that starts at `elapsed`: the next one after a change of the plan. It ends
    /// at the next place of the grid.
    pub fn round_from(&self, elapsed: f64) -> Round {
        let round = self.round_at(elapsed);
        if round.start >= elapsed - EPSILON || round.length.is_infinite() {
            return round;
        }
        Round {
            start: elapsed,
            length: round.length.min(round.next - elapsed),
            ..round
        }
    }

    /// Give the rounds in one pass of a line of `length` ticks. The line end cuts the last one.
    pub fn rounds(&self, length: f64) -> impl Iterator<Item = Round> {
        let cut = move |round: Round| Round {
            length: round.length.min(length - round.start),
            ..round
        };
        let next = |round: &Round| round.next.is_finite().then(|| self.round_at(round.next));
        std::iter::successors(Some(self.round_at(0.0)), next)
            .take_while(move |round| round.start < length - EPSILON)
            .map(cut)
    }

    /// Give the position in the content `elapsed` ticks after the launch, or `None` in the silence
    /// between two passes.
    pub fn position(&self, elapsed: f64) -> Option<f64> {
        self.round_at(elapsed).position(elapsed, self.content)
    }
}

impl Round {
    /// Give the position in a content of `content` ticks, or `None` outside the round.
    pub fn position(&self, elapsed: f64, content: f64) -> Option<f64> {
        let inside = (elapsed - self.start).max(0.0);
        if elapsed < 0.0 || inside >= self.length {
            None
        } else if self.looped && content > 0.0 {
            Some(inside % content)
        } else {
            Some(inside)
        }
    }
}

impl SlotModel {
    /// How often the clip plays.
    pub fn repeat(&self) -> ClipRepeat {
        match self.line {
            Some(LineRepeat::Fill) => ClipRepeat::Fill,
            Some(LineRepeat::Times(times)) => ClipRepeat::Times(times),
            None if self.clip.looped() => ClipRepeat::Loop,
            None => ClipRepeat::Once,
        }
    }

    /// Set how often the clip plays. A number of times goes to the limits 1 and
    /// [`MAX_CLIP_REPEATS`].
    pub fn set_repeat(&mut self, repeat: ClipRepeat) {
        let (line, looped) = match repeat {
            ClipRepeat::Once => (None, false),
            ClipRepeat::Loop => (None, true),
            ClipRepeat::Fill => (Some(LineRepeat::Fill), true),
            ClipRepeat::Times(times) => {
                let times = times.clamp(1, MAX_CLIP_REPEATS);
                (Some(LineRepeat::Times(times)), times > 1)
            }
        };
        self.line = line;
        if self.clip.looped() != looped {
            self.clip.set_looped(looped);
        }
    }

    /// Tell if the clip plays until a stop: it does not end by itself.
    pub fn plays_on(&self) -> bool {
        self.repeat() != ClipRepeat::Once
    }

    /// Give the passes of the clip in a line at `tempo` (BPM), or `None` for a clip that plays
    /// once or in a loop of its own.
    pub fn repeat_plan(&self, tempo: f64, line: &LineGrid) -> Option<RepeatPlan> {
        let repeat = self.line?;
        let content = self.clip.length_ticks(tempo);
        Some(RepeatPlan::new(repeat, content, self.clip.can_join(), line))
    }

    /// Tell if the clip goes on at the next pass of a line: a loop that is at its start there, or
    /// repeats that start again there. If not, it must start again with the line.
    pub fn goes_into(&self, line: &LineGrid, tempo: f64) -> bool {
        match self.repeat_plan(tempo, line) {
            Some(plan) => plan.fits(line.length),
            None => self.clip.loops_into(line.length, tempo),
        }
    }
}

impl SlotClip {
    /// Tell if the end of the content can go on at its start: an audio clip without a long fade,
    /// or a MIDI clip whose loop is the full clip.
    pub fn can_join(&self) -> bool {
        match self {
            Self::Midi(clip) => clip.loop_start() == 0.0,
            Self::Audio(audio) => ClipParams::can_join(&audio.clip.params, audio.clip.sample_rate),
        }
    }
}

impl ClipParams {
    /// Tell if the clip has no fade that is longer than the default fade: a loop without a cut
    /// plays no fade at its seam.
    pub fn can_join(&self, sample_rate: u32) -> bool {
        self.fade_in.max(self.fade_out) <= Self::default_fade(sample_rate as f32)
    }
}

#[cfg(test)]
mod tests;
