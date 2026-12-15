//! Warp settings that the model and the time-stretch share.
//!
//! A warp map connects the frames of a source to beat positions (ticks). The
//! anchors are points of a line made of straight parts: between two anchors,
//! the audio plays at one speed.

use serde::{Deserialize, Serialize};

/// The algorithm that makes the audio of a warped clip for the project tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum WarpMode {
    /// Cut the audio at its transients and play each part at its original
    /// speed. Good for drums and other rhythmic material.
    #[default]
    Beats,
    /// Overlap-add with a search for the best match (WSOLA). Good for
    /// instruments and voices with a clear pitch.
    Tones,
    /// Overlap-add of grains without a search. Good for pads and noise.
    Texture,
    /// Change the speed like a tape: the pitch follows the tempo.
    RePitch,
    /// A phase vocoder. Good for full mixes.
    Complex,
}

impl WarpMode {
    /// All modes, in the order of the menu.
    pub const ALL: [Self; 5] = [
        Self::Beats,
        Self::Tones,
        Self::Texture,
        Self::RePitch,
        Self::Complex,
    ];

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Beats => "Beats",
            Self::Tones => "Tones",
            Self::Texture => "Texture",
            Self::RePitch => "Re-Pitch",
            Self::Complex => "Complex",
        }
    }
}

/// A warp marker: a source frame that plays at a beat position.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WarpMarker {
    /// The frame in the source.
    pub frame: u64,
    /// The position in ticks from the first frame of the source.
    pub tick: f64,
}

/// Give the `y` value at `x` on the line through `points`.
///
/// `points` are sorted with `x` and `y` that increase. Before the first point
/// the line continues with the slope of the first part. After the last point,
/// and for a single point, it continues with `end_slope` (`y` for each `x`).
/// An empty list gives `x * end_slope`.
pub fn piecewise(points: &[(f64, f64)], end_slope: f64, x: f64) -> f64 {
    let Some(&(last_x, last_y)) = points.last() else {
        return x * end_slope;
    };
    if x >= last_x || points.len() == 1 {
        return last_y + (x - last_x) * end_slope;
    }
    let index = points.partition_point(|&(px, _)| px <= x);
    let (a, b) = match index {
        0 => (points[0], points[1]),
        i => (points[i - 1], points[i]),
    };
    let slope = (b.1 - a.1) / (b.0 - a.0);
    a.1 + (x - a.0) * slope
}

/// Give the points with `x` and `y` swapped: the inverse line of [`piecewise`].
pub fn inverse(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    points.iter().map(|&(x, y)| (y, x)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piecewise_follows_parts_and_end_slope() {
        let points = [(0.0, 0.0), (10.0, 20.0), (20.0, 25.0)];
        assert_eq!(piecewise(&points, 1.0, 5.0), 10.0);
        assert_eq!(piecewise(&points, 1.0, 15.0), 22.5);
        assert_eq!(piecewise(&points, 1.0, 30.0), 35.0);
        assert_eq!(piecewise(&points, 1.0, -1.0), -2.0);
        assert_eq!(piecewise(&[(0.0, 0.0)], 3.0, 2.0), 6.0);
        assert_eq!(piecewise(&[], 3.0, 2.0), 6.0);
    }

    #[test]
    fn inverse_gives_back_x() {
        let points = [(0.0, 0.0), (10.0, 20.0), (20.0, 25.0)];
        let back = inverse(&points);
        for x in [-3.0, 0.0, 4.0, 12.0, 40.0] {
            let y = piecewise(&points, 0.5, x);
            assert!((piecewise(&back, 2.0, y) - x).abs() < 1e-9, "{x}");
        }
    }
}
