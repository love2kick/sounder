//! The LFO of a stereo effect: one value for each side, with a wave that fades
//! to another one, and a tap for the pictures of the window.

use super::drawn_shape::DrawnShape;
use super::swap::{Swap, blend};
use super::{level_db, time_coefficient};
use crate::lfo::{Lfo, LfoShape, sync_beats};
use crate::trace::{Movement, TracePoint};
use crate::transport::TransportInfo;

/// The wave of an LFO: a fixed shape, or one that a person draws.
#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "a box would allocate on the audio thread"
)]
pub enum LfoWave {
    /// A shape of [`Lfo`].
    Fixed(LfoShape),
    /// The points of a person.
    Drawn(DrawnShape),
}

impl LfoWave {
    /// Give the value from -1 to 1 at the phase of `lfo` plus `offset` cycles.
    #[inline]
    pub fn value(&self, lfo: &Lfo, offset: f32) -> f32 {
        match self {
            Self::Fixed(shape) => lfo.value_at(*shape, offset),
            Self::Drawn(shape) => shape.at((lfo.phase() + offset).rem_euclid(1.0)),
        }
    }

    /// Tell if the values are random: they have no fixed place in the cycle.
    pub fn is_random(&self) -> bool {
        matches!(
            self,
            Self::Fixed(LfoShape::SampleHold) | Self::Fixed(LfoShape::Random)
        )
    }

    /// Tell if the value can jump.
    pub(super) fn has_edges(&self) -> bool {
        use LfoShape::{SampleHold, SawDown, SawUp, Square};
        match self {
            Self::Fixed(shape) => matches!(shape, SawUp | SawDown | Square | SampleHold),
            Self::Drawn(_) => true,
        }
    }
}

/// A smoother of one pole for both sides. The coefficient 0 is off.
#[derive(Debug, Clone, Copy, Default)]
struct Smoother {
    coefficient: f32,
    held: Option<[f32; 2]>,
}

impl Smoother {
    #[inline]
    fn next(&mut self, values: [f32; 2]) -> [f32; 2] {
        let mut out = values;
        if self.coefficient > 0.0 {
            let held = self.held.unwrap_or(values);
            for (x, held) in out.iter_mut().zip(held) {
                *x += self.coefficient * (held - *x);
            }
        }
        self.held = Some(out);
        out
    }
}

/// A wave with the smoother of its edges.
#[derive(Debug, Clone, Copy)]
struct Player {
    wave: LfoWave,
    edges: Smoother,
}

impl Player {
    #[inline]
    fn next(&mut self, lfo: &Lfo, offsets: [f32; 2]) -> [f32; 2] {
        let left = self.wave.value(lfo, offsets[0]);
        let right = if offsets[1] == offsets[0] {
            left
        } else {
            self.wave.value(lfo, offsets[1])
        };
        self.edges.next([left, right])
    }
}

/// The LFO of both sides.
#[derive(Debug, Clone)]
pub(super) struct SideLfo {
    lfo: Lfo,
    transport: TransportInfo,
    waves: Swap<Player>,
    soft: Smoother,
    rate: f32,
}

impl SideLfo {
    /// Make an LFO with a wave at a sample rate in Hz. `edges` is the time in seconds in
    /// which a jump of the wave goes to its new value, 0 for a hard jump.
    pub(super) fn new(seed: u32, wave: LfoWave, edges: f32, rate: f32) -> Self {
        Self {
            lfo: Lfo::new(0.0, seed),
            transport: TransportInfo::default(),
            waves: Swap::new(player(wave, edges, rate), rate),
            soft: Smoother::default(),
            rate,
        }
    }

    /// Set if a new wave comes in a fade.
    pub(super) fn set_soft(&mut self, is_soft: bool) {
        self.waves.set_soft(is_soft);
    }

    /// Tell if a new wave must wait for the end of a fade.
    pub(super) fn is_fading(&self) -> bool {
        self.waves.is_fading()
    }

    /// Go to a new wave. `edges` is the time of its jumps as in [`SideLfo::new`].
    pub(super) fn go_to(&mut self, wave: LfoWave, edges: f32) {
        if self.waves.now.wave != wave {
            self.waves.go_to(player(wave, edges, self.rate));
        }
    }

    /// Set the time in seconds of the smoother after the wave. 0 is off.
    pub(super) fn set_softness(&mut self, seconds: f32) {
        self.soft.coefficient = coefficient(seconds, self.rate);
    }

    /// Give the values of both sides at the phase plus `offsets` cycles, and move one frame on.
    /// `rate` is the free rate in Hz, `sync` the sync step.
    #[inline]
    pub(super) fn next(&mut self, offsets: [f32; 2], rate: f32, sync: f32) -> [f32; 2] {
        let part = self.waves.advance();
        let mut values = self.waves.now.next(&self.lfo, offsets);
        if let (Some(part), Some(next)) = (part, &mut self.waves.next) {
            let new = next.next(&self.lfo, offsets);
            values = [0, 1].map(|side| blend(values[side], new[side], part));
        }
        (self.lfo).advance(rate, sync_beats(sync), &self.transport, self.rate);
        self.transport = self.transport.advanced(1);
        self.soft.next(values)
    }

    /// Set the place in the song.
    pub(super) fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    /// The place in the cycle, from 0 to 1.
    pub(super) fn phase(&self) -> f32 {
        self.lfo.phase()
    }
}

fn player(wave: LfoWave, edges: f32, rate: f32) -> Player {
    Player {
        wave,
        edges: Smoother {
            coefficient: coefficient(edges, rate),
            held: None,
        },
    }
}

/// Give the coefficient of a smoother, 0 for no time.
fn coefficient(seconds: f32, rate: f32) -> f32 {
    if seconds > 0.0 {
        time_coefficient(seconds, rate)
    } else {
        0.0
    }
}

/// The input level for the pictures. It costs nothing while no panel shows them.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Tap {
    is_on: bool,
    peak: f32,
}

impl Tap {
    /// Turn the tap on or off.
    pub(super) fn set(&mut self, is_on: bool) {
        *self = Self { is_on, peak: 0.0 };
    }

    /// Read the input of a block.
    #[inline]
    pub(super) fn read(&mut self, frames: &[(f32, f32)]) {
        if self.is_on {
            let peak = |peak: f32, (l, r): &(f32, f32)| peak.max(l.abs()).max(r.abs());
            self.peak = frames.iter().fold(self.peak, peak);
        }
    }

    /// Give the point of a time of `seconds` seconds with the `movement` at its end.
    pub(super) fn take(&mut self, seconds: f32, movement: Movement) -> Option<TracePoint> {
        self.is_on.then(|| TracePoint {
            seconds,
            level: level_db(std::mem::take(&mut self.peak)),
            movement,
            ..TracePoint::SILENCE
        })
    }
}

#[cfg(test)]
mod tests;
