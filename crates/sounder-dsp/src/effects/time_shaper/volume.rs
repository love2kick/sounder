//! The volume curve of the time shaper: a level for each place of the pattern.

use super::curve::{DrawnCurve, EPS, Piece};
use crate::effects::swap::{Swap, blend};
use crate::effects::time_coefficient;

/// The time in seconds of an edge of the curve: without it an edge clicks.
const EDGE_SECONDS: f32 = 0.001;

/// A curve with the piece of now.
#[derive(Debug, Clone, Copy)]
struct Player {
    curve: DrawnCurve,
    piece: Piece,
    /// The pattern length of the piece in quarter notes.
    length: f64,
}

impl Player {
    fn new(curve: DrawnCurve) -> Self {
        Self {
            curve,
            piece: curve.piece(0.0, 1.0, 1.0),
            // The first frame finds its piece.
            length: 0.0,
        }
    }

    #[inline]
    fn level(&mut self, q: f64, length: f64) -> f32 {
        let q = q + EPS;
        let is_in = (self.piece.start..self.piece.end).contains(&q);
        if !is_in || length != self.length {
            self.piece = self.curve.piece(q, length, 1.0);
            self.length = length;
        }
        self.piece.at(q).0 as f32
    }
}

/// The volume curve, or none. A new one fades in.
#[derive(Debug, Clone)]
pub(super) struct Volume {
    players: Swap<Option<Player>>,
    /// The curve that comes after the fade of now.
    wanted: Option<Option<DrawnCurve>>,
    level: f32,
    edge: f32,
}

impl Volume {
    /// Start with a curve at a sample rate in Hz.
    pub(super) fn new(curve: Option<DrawnCurve>, rate: f32) -> Self {
        Self {
            players: Swap::new(curve.map(Player::new), rate),
            wanted: None,
            level: 1.0,
            edge: time_coefficient(EDGE_SECONDS, rate),
        }
    }

    /// Go to another curve.
    pub(super) fn set(&mut self, curve: Option<DrawnCurve>) {
        self.wanted = Some(curve);
    }

    /// Give the level at the position `q` of a pattern of `length` quarter notes, and go one
    /// frame on. It is 1 without a curve.
    #[inline]
    pub(super) fn next(&mut self, q: f64, length: f64) -> f32 {
        if self.wanted.is_some()
            && !self.players.is_fading()
            && let Some(wanted) = self.wanted.take()
            && wanted != self.players.now.map(|player| player.curve)
        {
            self.players.go_to(wanted.map(Player::new));
        }
        let part = self.players.advance();
        let level = |player: &mut Option<Player>| match player {
            Some(player) => player.level(q, length),
            None => 1.0,
        };
        let mut wanted = level(&mut self.players.now);
        if let (Some(part), Some(next)) = (part, &mut self.players.next) {
            wanted = blend(wanted, level(next), part);
        } else if self.players.now.is_none() {
            // The fade ended near 1.
            self.level = 1.0;
            return 1.0;
        }
        self.level = wanted + self.edge * (self.level - wanted);
        self.level
    }
}
