//! The coefficients of the band filters: the bands of the modulator, and the bands of the carrier,
//! which the formant shift moves.
//!
//! While a frequency moves, one group of eight bands gets new coefficients in each frame, so the
//! work is the same in each frame. After the movement each group gets its exact values.

use super::params::band_center;
use crate::approx;
use crate::filter::damping;
use crate::filter::lanes::{LANES, LaneCoefficients, Lanes, warped, warped_fast};

/// The number of groups of eight bands.
pub(super) const GROUPS: usize = super::params::MAX_BANDS / LANES;

/// The values that place the bands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Places {
    pub(super) count: usize,
    pub(super) low: f32,
    pub(super) high: f32,
    pub(super) width: f32,
    /// The shift of the carrier bands in semitones.
    pub(super) formant: f32,
}

impl Places {
    fn groups(&self) -> usize {
        self.count / LANES
    }

    /// Give the damping: a narrow band for "Width" 0, about one band spacing for 1.
    fn damping(&self) -> f32 {
        damping(0.6 * (1.0 - self.width) + 0.05)
    }

    /// Tell if only the width is not the one of `other`.
    fn has_frequencies_of(&self, other: &Self) -> bool {
        let width = self.width;
        Self { width, ..*other } == *self
    }
}

/// The filters of the bands of one sound.
#[derive(Debug, Clone, Copy)]
struct Filters {
    /// The warped cutoffs.
    g: [Lanes; GROUPS],
    c: [LaneCoefficients; GROUPS],
}

impl Filters {
    fn set(&mut self, group: usize, g: Lanes, k: f32) {
        self.g[group] = g;
        self.c[group] = LaneCoefficients::new(&g, k);
    }
}

/// The filters of all bands and the values that they have.
#[derive(Debug, Clone)]
pub(super) struct Tuning {
    rate: f32,
    places: Places,
    modulator: Filters,
    carrier: Filters,
    /// The group that gets its new coefficients next: first the ones of the modulator.
    next: usize,
    /// The groups that wait for their exact coefficients.
    waiting: usize,
}

impl Tuning {
    pub(super) fn new(places: Places, rate: f32) -> Self {
        let start = Filters {
            g: [[0.0; LANES]; GROUPS],
            c: [LaneCoefficients::new(&[0.0; LANES], 1.0); GROUPS],
        };
        let mut tuning = Self {
            rate,
            places,
            modulator: start,
            carrier: start,
            next: 0,
            waiting: 0,
        };
        // An older device plays more bands before it places them.
        let g = warped(&[1_000.0; LANES], rate);
        for group in 0..GROUPS {
            tuning.modulator.set(group, g, 1.0);
            tuning.carrier.set(group, g, 1.0);
        }
        tuning.set(places);
        tuning
    }

    /// The filters of the modulator and of the carrier of a group of bands.
    #[inline(always)]
    pub(super) fn group(&self, group: usize) -> [&LaneCoefficients; 2] {
        [&self.modulator.c[group], &self.carrier.c[group]]
    }

    /// Tell if the filters have the values `places`.
    #[inline]
    pub(super) fn is_at(&self, places: &Places) -> bool {
        self.waiting == 0 && self.places == *places
    }

    /// Tell if groups of bands still wait for their exact coefficients.
    #[inline]
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting > 0
    }

    /// Give all bands their exact coefficients in this frame.
    pub(super) fn set(&mut self, places: Places) {
        self.places = places;
        self.waiting = 0;
        for group in 0..places.groups() {
            self.set_group(group, true);
            if places.formant == 0.0 {
                // Without a shift the carrier has the filters of the modulator.
                self.carrier.g[group] = self.modulator.g[group];
                self.carrier.c[group] = self.modulator.c[group];
            } else {
                self.set_group(group + places.groups(), true);
            }
        }
    }

    /// Go to new places. The number of bands is the same one.
    pub(super) fn follow(&mut self, places: Places) {
        let is_moving = self.places != places;
        if is_moving && self.waiting == 0 && self.places.has_frequencies_of(&places) {
            // The width alone: the coefficients come from the warped cutoffs, without a `tan`.
            self.places = places;
            let k = places.damping();
            for group in 0..places.groups() {
                for filters in [&mut self.modulator, &mut self.carrier] {
                    filters.c[group] = LaneCoefficients::new(&filters.g[group], k);
                }
            }
            return;
        }
        self.places = places;
        let groups = 2 * places.groups();
        self.next %= groups;
        self.waiting = if is_moving { groups } else { self.waiting - 1 };
        self.set_group(self.next, !is_moving);
        self.next = (self.next + 1) % groups;
    }

    /// Calculate the coefficients of one group: of the modulator, then of the carrier.
    fn set_group(&mut self, number: usize, is_exact: bool) {
        let places = self.places;
        let (group, is_carrier) = (number % places.groups(), number >= places.groups());
        let first = group * LANES;
        let shift = if is_carrier {
            places.formant / 12.0
        } else {
            0.0
        };
        let g = if is_exact {
            let (octaves, factor) = ((places.high / places.low).log2(), shift.exp2());
            let hz = |n| band_center(places.low, octaves, places.count, first + n) * factor;
            warped(&std::array::from_fn(hz), self.rate)
        } else {
            let octaves = approx::log2(places.high / places.low) / (places.count - 1) as f32;
            let hz = std::array::from_fn(|n| {
                places.low * approx::exp2((first + n) as i32 as f32 * octaves + shift)
            });
            warped_fast(&hz, self.rate)
        };
        let filters = if is_carrier {
            &mut self.carrier
        } else {
            &mut self.modulator
        };
        filters.set(group, g, places.damping());
    }
}
