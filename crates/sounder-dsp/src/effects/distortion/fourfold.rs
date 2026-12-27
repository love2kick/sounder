//! The oversampling 4x of a band: it goes on and off without a click.
//!
//! Four times the rate has the delay and the frequency response of two times
//! the rate (see [`Quarters`](crate::oversample::Quarters)): it adds samples in between. A change
//! first fills the history of these samples for one line and then moves to
//! them in the next line. The way back goes to a part of 0, and then they
//! stop. The sound, the feedback and the dry paths go on.

use crate::oversample::{QuarterTaps, SHARE};
use crate::smoothed::Glide;

/// The state of the oversampling 4x of a band.
#[derive(Debug, Clone, Copy)]
pub(super) struct Fourfold {
    /// The samples in between run.
    on: bool,
    /// The part of the samples in between in the output.
    pub(super) share: Glide,
    pub(super) taps: QuarterTaps,
}

impl Fourfold {
    /// Make the state of the oversampling 2x.
    pub(super) fn new() -> Self {
        Self {
            on: false,
            share: Glide::at(0.0),
            taps: QuarterTaps::new(),
        }
    }

    /// Tell if the samples in between run.
    pub(super) fn is_on(&self) -> bool {
        self.on
    }

    /// Set the line of the next part for the parameter `value`. `starts` tells
    /// that nobody hears the band now. Give `true` if the samples in between
    /// start: their history must be empty.
    pub(super) fn plan(&mut self, value: f32, starts: bool) -> bool {
        let wanted = share_of(value);
        let was_on = self.on && !starts;
        // The way back ends when the output has no part of the samples in between.
        self.on = wanted > 0.0 || was_on && self.share.from > 0.0;
        if starts {
            self.share = Glide::at(wanted);
        } else {
            self.share.to = if was_on { wanted } else { 0.0 };
        }
        self.on && !was_on
    }

    /// Tell if the next line does not end at the parameter `value`.
    pub(super) fn is_changing(&self, value: f32) -> bool {
        let wanted = share_of(value);
        self.share.to != wanted || self.on != (wanted > 0.0)
    }
}

/// Give the part of the samples in between that a parameter value wants.
fn share_of(value: f32) -> f32 {
    if value >= 0.5 { SHARE } else { 0.0 }
}
