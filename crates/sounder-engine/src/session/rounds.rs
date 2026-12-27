//! The repeats of a slot clip on the grid of its line, in the audio thread.
//!
//! [`RepeatPlan`] gives the rounds: one start of the player each, with a length and the place of
//! the next one. The lane starts the player again at each round. A clip without repeats on the
//! grid has one round: it plays one time or in a loop until a stop.
//!
//! The start of a round is a new voice, and the old one fades out: no click. A round that the next
//! one or the line end cuts gets the short fade at its end, as the clip in the arrangement.

use sounder_model::{ClipParams, LineGrid, LineRepeat, RepeatPlan, Round};

use super::{GRID_EPSILON, SessionLane, SlotNode, SlotPlayer, VoiceState};
use crate::clip::TransportFrame;

/// The repeats of a slot clip and the round that plays.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rounds {
    /// The repeats on the grid of the line, or `None`.
    pub repeat: Option<LineRepeat>,
    /// Tells if the content can join its next pass: see [`sounder_model::SlotClip::can_join`].
    pub can_join: bool,
    /// The grid of the line. `RenderGraph::set_line_times` gives it.
    pub grid: LineGrid,
    /// The round that plays, from the launch.
    pub now: Round,
}

impl Rounds {
    /// Make the state of a slot that does not play.
    pub(super) fn new(repeat: Option<LineRepeat>, can_join: bool) -> Self {
        Self {
            repeat,
            can_join,
            grid: LineGrid::new(sounder_model::EMPTY_LINE_BARS, Default::default()),
            now: one_round(false),
        }
    }
}

/// The only round of a clip without repeats on the grid.
fn one_round(looped: bool) -> Round {
    Round {
        start: 0.0,
        length: f64::INFINITY,
        looped,
        next: f64::INFINITY,
    }
}

impl SlotPlayer {
    /// Start one round of the clip at `tick`. A round that is shorter than the content cuts it.
    fn launch_round(&mut self, tick: f64, round: &Round, gain: f32, samples_per_tick: f64) {
        let Self::Audio { player, base, .. } = self else {
            if let Self::Midi(player) = self {
                player.launch(tick, round.length);
            }
            return;
        };
        let mut params = ClipParams {
            start: tick,
            looped: round.looped,
            loop_length: if round.looped { round.length } else { 0.0 },
            gain: base.gain * gain,
            ..*base
        };
        let mut cut = round.looped && round.length.is_finite();
        if !round.looped {
            let rate = player.content_samples_per_tick(samples_per_tick);
            let frames = (round.length * rate).round() as u64;
            if frames < base.content_frames() {
                cut = true;
                if base.reverse {
                    params.source_start = base.source_end - frames;
                } else {
                    params.source_end = base.source_start + frames;
                }
            }
        }
        if cut {
            let fade = ClipParams::default_fade(player.sample_rate());
            params.fade_out = params.fade_out.min(fade);
        }
        player.set_params(params);
    }

    /// Fade from the sound of `old` to the new settings. New audio of the clip has its fade
    /// already.
    fn fade_from(&mut self, old: &Self) {
        if self.same_source(old)
            && let (Self::Audio { player, .. }, Self::Audio { player: old, .. }) = (self, old)
        {
            player.fade_from(old);
        }
    }

    /// Tell if both players read the same audio data, not only the same clip.
    fn same_source(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Audio { player: a, .. }, Self::Audio { player: b, .. }) => {
                a.source().same_data(b.source())
            }
            _ => true,
        }
    }
}

impl SlotNode {
    /// Give the passes of the clip in its line, or `None` for a clip without them.
    pub(super) fn plan(&self, samples_per_tick: f64) -> Option<RepeatPlan> {
        let Rounds {
            repeat,
            can_join,
            grid,
            ..
        } = self.rounds;
        let content = self.player.length(samples_per_tick).0;
        Some(RepeatPlan::new(repeat?, content, can_join, &grid))
    }

    /// Start the clip with its launch at `since`, `elapsed` ticks after it.
    pub(super) fn launch_clip(&mut self, since: f64, elapsed: f64, samples_per_tick: f64) {
        match self.plan(samples_per_tick) {
            Some(plan) => self.start_round(since, plan.round_at(elapsed), samples_per_tick),
            None => {
                self.rounds.now = one_round(self.player.length(samples_per_tick).1);
                self.player.launch(since, self.gain);
            }
        }
    }

    fn start_round(&mut self, since: f64, round: Round, samples_per_tick: f64) {
        self.rounds.now = round;
        (self.player).launch_round(since + round.start, &round, self.gain, samples_per_tick);
    }

    /// Give the position in the content `elapsed` ticks after the launch, or `None` in the silence
    /// between two rounds.
    pub(super) fn position(&self, elapsed: f64, samples_per_tick: f64) -> Option<f64> {
        if self.rounds.repeat.is_none() {
            let elapsed = elapsed - self.rounds.now.start;
            return Some(self.player.phase(elapsed, samples_per_tick));
        }
        let content = self.player.length(samples_per_tick).0;
        self.rounds.now.position(elapsed, content)
    }

    /// Follow a change of the repeats or of the line while the clip plays, after the player took
    /// the state of `old`. A clip that goes on at the same place does not start again. A clip that
    /// repeats no more plays its pass to the end.
    pub(super) fn follow_rounds(
        &mut self,
        old: &Self,
        since: f64,
        elapsed: f64,
        samples_per_tick: f64,
    ) {
        self.rounds.now = old.rounds.now;
        let looped = self.player.length(samples_per_tick).1;
        let was_looped = old.player.length(samples_per_tick).1;
        let on_grid = self.rounds.repeat.is_some();
        if old.state != VoiceState::Playing
            || !(on_grid || old.rounds.repeat.is_some() || looped != was_looped)
        {
            return;
        }
        let now = old.rounds.now;
        if let Some(plan) = self.plan(samples_per_tick) {
            let round = plan.round_at(elapsed);
            let same = (round.start, round.length, round.looped)
                == (now.start, now.length, now.looped)
                && self.player.same_source(&old.player);
            if same {
                self.rounds.now = round;
            } else {
                self.start_round(since, round, samples_per_tick);
                self.player.fade_from(&old.player);
            }
            return;
        }
        let mut round = one_round(looped);
        if !looped {
            let content = self.player.length(samples_per_tick).0;
            round.start = now.start;
            if now.looped && content > 0.0 {
                round.start += ((elapsed - now.start) / content).floor().max(0.0) * content;
            }
        }
        self.rounds.now = round;
        self.player.launch(since + round.start, self.gain);
        self.player.fade_from(&old.player);
    }
}

impl SessionLane {
    /// Set for each slot if its clip starts again at each pass of its line in the order mode, and
    /// the grid of the line. Slots without a value do not change.
    pub(crate) fn set_lines(&mut self, lines: impl Iterator<Item = (bool, LineGrid)>) {
        for (slot, (restarts, grid)) in self.slots.iter_mut().zip(lines) {
            if let Some(node) = slot {
                node.restarts = restarts;
                node.rounds.grid = grid;
            }
        }
    }

    /// Start the next round of the clip that plays when it is due. After a jump, start the round
    /// of the new position.
    pub(super) fn update_rounds(&mut self, transport: &TransportFrame) {
        let since = self.since;
        let Some(node) = (self.playing).and_then(|slot| self.slots.get_mut(slot)?.as_mut()) else {
            return;
        };
        let elapsed = transport.position - since;
        let Round { start, next, .. } = node.rounds.now;
        let over = elapsed + GRID_EPSILON - next;
        if node.rounds.repeat.is_none()
            || node.state != VoiceState::Playing
            || (over < 0.0 && elapsed + GRID_EPSILON >= start)
        {
            return;
        }
        let rate = transport.samples_per_tick;
        let Some(plan) = node.plan(rate) else {
            return;
        };
        // The next frame after the end of a round, or a jump.
        let round = if (0.0..2.0 / rate).contains(&over) {
            plan.round_from(next)
        } else {
            plan.round_at(elapsed)
        };
        if round != node.rounds.now {
            node.start_round(since, round, rate);
        }
    }
}
