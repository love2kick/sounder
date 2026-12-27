//! Eight state variable filters side by side: the processor calculates four of them with each
//! instruction. Each lane gives the same samples as a [`super::Svf`].

use super::{SvfCoefficients, warped_cutoff};
use crate::approx;

/// The number of filters side by side.
pub(crate) const LANES: usize = 8;

/// One value for each filter.
pub(crate) type Lanes = [f32; LANES];

/// The coefficients of eight filters.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LaneCoefficients {
    k: Lanes,
    a1: Lanes,
    a2: Lanes,
    a3: Lanes,
}

impl LaneCoefficients {
    /// Make the coefficients for the warped cutoffs `g` (see [`warped`]) and one damping `k`.
    #[inline]
    pub(crate) fn new(g: &Lanes, k: f32) -> Self {
        let mut lanes = Self {
            k: [k; LANES],
            a1: [0.0; LANES],
            a2: [0.0; LANES],
            a3: [0.0; LANES],
        };
        for (n, g) in g.iter().enumerate() {
            let one = SvfCoefficients::from_g(*g, k);
            lanes.a1[n] = one.a1;
            lanes.a2[n] = one.a2;
            lanes.a3[n] = one.a3;
        }
        lanes
    }
}

/// Give the warped cutoffs for eight cutoffs in Hz: an exact `tan` for each.
pub(crate) fn warped(hz: &Lanes, rate: f32) -> Lanes {
    hz.map(|hz| warped_cutoff(hz, rate))
}

/// Give the warped cutoffs like [`warped`] with a fast `tan`, for cutoffs that move.
#[inline]
pub(crate) fn warped_fast(hz: &Lanes, rate: f32) -> Lanes {
    hz.map(|hz| approx::tan_pi(hz / rate))
}

/// The states of eight filters.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct SvfLanes {
    ic1: Lanes,
    ic2: Lanes,
}

impl SvfLanes {
    /// Filter one sample in each lane. Give the band-pass outputs with a gain of 1 at the center.
    #[inline(always)]
    pub(crate) fn band(&mut self, input: &Lanes, c: &LaneCoefficients) -> Lanes {
        let mut out = [0.0; LANES];
        for n in 0..LANES {
            let v3 = input[n] - self.ic2[n];
            let v1 = c.a1[n] * self.ic1[n] + c.a2[n] * v3;
            let v2 = self.ic2[n] + c.a2[n] * self.ic1[n] + c.a3[n] * v3;
            self.ic1[n] = 2.0 * v1 - self.ic1[n];
            self.ic2[n] = 2.0 * v2 - self.ic2[n];
            out[n] = v1 * c.k[n];
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::Svf;
    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn each_lane_has_the_samples_of_one_filter() {
        let hz: Lanes = std::array::from_fn(|n| 90.0 * 2.0_f32.powi(n as i32));
        let c = LaneCoefficients::new(&warped(&hz, RATE), 0.3);
        let one = hz.map(|hz| SvfCoefficients::new(hz, 0.3, RATE));
        let (mut lanes, mut filters) = (SvfLanes::default(), [Svf::new(); LANES]);
        let mut seed = 1_u32;
        for _ in 0..5_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = seed as f32 / u32::MAX as f32 - 0.5;
            let out = lanes.band(&[x; LANES], &c);
            for n in 0..LANES {
                let wanted = filters[n].process_with(x, &one[n]).band * one[n].k;
                assert_eq!(out[n].to_bits(), wanted.to_bits(), "{n}");
            }
        }
    }

    #[test]
    fn the_fast_cutoff_is_near_the_exact_one() {
        // Over the limit of the cutoff too.
        for hz in [20.0, 440.0, 5_000.0, 19_000.0, 60_000.0] {
            let [exact, fast] = [warped, warped_fast].map(|f| f(&[hz; LANES], RATE)[3]);
            assert!((fast / exact - 1.0).abs() < 0.005, "{hz}: {fast} {exact}");
        }
    }
}
