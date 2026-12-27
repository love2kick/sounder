//! An action that waits for its step of the launch grid.

use sounder_core::time::TimeSignature;
use sounder_model::Quantization;

use super::recording::RecordSpan;
use super::{FULL_VELOCITY, GRID_EPSILON, Queued};
use crate::clip::TransportFrame;

/// When a pending action fires.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum FireAt {
    /// At the next frame.
    Now,
    /// At the next grid step. The lane calculates it at the next frame.
    NextStep,
    /// At this tick. The value is valid for one transport generation.
    Tick(f64, u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pending {
    pub(super) action: Queued,
    pub(super) at: FireAt,
    /// The launch grid of the clip, or `None` for the global launch grid.
    pub(super) quantization: Option<Quantization>,
    /// The launch velocity from 1 to 127.
    pub(super) velocity: u8,
    /// Tells if the action belongs to all tracks: a line launch or a stop of all clips.
    pub(super) all: bool,
    /// The ticks where the action started to wait and where it fires, or
    /// `None` before the first frame.
    pub(super) wait: Option<(f64, f64)>,
    /// The length of a recording, or `None`.
    pub(super) span: Option<RecordSpan>,
    /// The length and the start of the line that plays: the action waits for
    /// its next pass and not for the launch grid.
    pub(super) pass: Option<(f64, f64)>,
}

impl Pending {
    pub(super) fn new(action: Queued, at: FireAt) -> Self {
        Self {
            action,
            at,
            quantization: None,
            velocity: FULL_VELOCITY,
            all: false,
            wait: None,
            span: None,
            pass: None,
        }
    }

    /// Give the launch grid of the action. `grid` is the global launch grid.
    pub(super) fn grid(&self, grid: Option<f64>, signature: TimeSignature) -> Option<f64> {
        self.quantization
            .map_or(grid, |quantization| quantization.ticks(signature))
    }

    /// Give the tick where the action fires. After a jump of the transport it
    /// is the next grid step after the position.
    pub(super) fn tick(
        &self,
        transport: &TransportFrame,
        (grid, origin): (Option<f64>, f64),
        signature: TimeSignature,
    ) -> f64 {
        match self.at {
            FireAt::Now => transport.position,
            FireAt::Tick(tick, generation) if generation == transport.generation => tick,
            FireAt::NextStep | FireAt::Tick(..) if let Some((length, start)) = self.pass => {
                next_step(transport.position, Some(length), start)
            }
            FireAt::NextStep | FireAt::Tick(..) => {
                next_step(transport.position, self.grid(grid, signature), origin)
            }
        }
    }

    /// Tell if the action gives all tracks to the grid.
    pub(super) fn takes_all(&self) -> bool {
        self.all || matches!(self.action, Queued::Launch(_) | Queued::Record(_))
    }
}

/// Give the first grid step at or after `position`. No grid gives `position`.
pub(crate) fn next_step(position: f64, grid: Option<f64>, origin: f64) -> f64 {
    match grid {
        Some(step) => origin + ((position - origin - GRID_EPSILON) / step).ceil().max(0.0) * step,
        None => position,
    }
}
