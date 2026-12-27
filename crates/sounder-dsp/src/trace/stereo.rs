//! The stereo picture of a sound over a short time: how much both sides have in common, for the
//! whole sound and for bands of the frequency, and some points of the sound itself.

/// The number of the bands of a [`StereoParts`].
pub const STEREO_BANDS: usize = 8;

/// The most points of the sound in a [`StereoParts`].
pub const STEREO_POINTS: usize = 16;

/// The lowest frequency of the lowest band in Hz.
const LOWEST_HZ: f32 = 20.0;

/// The width of a band in octaves: all bands go from 20 Hz to 20 kHz.
const BAND_OCTAVES: f32 = 1.245_72;

/// The steps of a point of the sound for a sample of 1: a point goes up to 4 (12 dB).
const POINT_STEPS: f32 = 8_191.0;

/// Give the frequency in the middle of a band in Hz.
pub fn stereo_band_hz(band: usize) -> f32 {
    LOWEST_HZ * ((band as f32 + 0.5) * BAND_OCTAVES).exp2()
}

/// Give the lowest and the highest frequency of a band in Hz.
pub fn stereo_band_range(band: usize) -> (f32, f32) {
    let hz = |edge: usize| LOWEST_HZ * (edge as f32 * BAND_OCTAVES).exp2();
    (hz(band), hz(band + 1))
}

/// The powers of both sides and of their product over a time.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SidePowers {
    /// The sum of the squares of the left side.
    pub left: f32,
    /// The sum of the squares of the right side.
    pub right: f32,
    /// The sum of the products of both sides.
    pub both: f32,
}

impl SidePowers {
    /// The least power of a sound with a correlation: about -100 dB for 0.1 s.
    const LEAST: f32 = 1e-7;

    /// Add a frame.
    #[inline(always)]
    pub fn add(&mut self, left: f32, right: f32) {
        self.left += left * left;
        self.right += right * right;
        self.both += left * right;
    }

    /// Add the powers of another time, by a part from 0 to 1.
    pub fn join(&mut self, next: Self, part: f32) {
        self.left += next.left * part;
        self.right += next.right * part;
        self.both += next.both * part;
    }

    /// Give the correlation from -1 (the sides cancel in mono) over 0 (nothing in common, or one
    /// side is silent) to 1 (mono), or `None` for silence.
    pub fn correlation(&self) -> Option<f32> {
        if self.left + self.right < Self::LEAST {
            return None;
        }
        let power = (self.left * self.right).sqrt();
        Some((self.both / power.max(1e-12)).clamp(-1.0, 1.0))
    }

    /// Give the balance from -1 (only left) to 1 (only right), or `None` for silence.
    pub fn balance(&self) -> Option<f32> {
        let sum = self.left + self.right;
        (sum >= Self::LEAST).then_some((self.right - self.left) / sum)
    }
}

/// Some frames of the sound in a small form.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundPoints {
    frames: [[i16; 2]; STEREO_POINTS],
    count: u8,
}

impl SoundPoints {
    const NONE: Self = Self {
        frames: [[0; 2]; STEREO_POINTS],
        count: 0,
    };

    /// Add a frame. A full list drops it.
    #[inline]
    pub fn push(&mut self, left: f32, right: f32) {
        if let Some(place) = self.frames.get_mut(usize::from(self.count)) {
            // The cast keeps the limits.
            *place = [left, right].map(|x| (x * POINT_STEPS) as i16);
            self.count += 1;
        }
    }

    /// Give the frames: the left and the right sample.
    pub fn iter(&self) -> impl Iterator<Item = [f32; 2]> {
        let frames = &self.frames[..usize::from(self.count)];
        frames.iter().map(|f| f.map(|x| f32::from(x) / POINT_STEPS))
    }
}

/// The stereo picture of the output of a utility.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StereoParts {
    /// The powers of the whole sound.
    pub total: SidePowers,
    /// The powers of each band (see [`stereo_band_hz`]).
    pub bands: [SidePowers; STEREO_BANDS],
    /// Frames of the sound with the same time between them.
    pub points: SoundPoints,
}

impl StereoParts {
    const NO_POWER: SidePowers = SidePowers {
        left: 0.0,
        right: 0.0,
        both: 0.0,
    };

    /// A time without a sound.
    pub const SILENCE: Self = Self {
        total: Self::NO_POWER,
        bands: [Self::NO_POWER; STEREO_BANDS],
        points: SoundPoints::NONE,
    };

    /// Add the time after this one.
    pub fn join(&mut self, next: &Self) {
        self.total.join(next.total, 1.0);
        for (band, next) in self.bands.iter_mut().zip(next.bands) {
            band.join(next, 1.0);
        }
        for [left, right] in next.points.iter() {
            self.points.push(left, right);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_correlation_tells_what_both_sides_have_in_common() {
        let of = |frames: &[(f32, f32)]| {
            let mut powers = SidePowers::default();
            frames.iter().for_each(|(l, r)| powers.add(*l, *r));
            (powers.correlation(), powers.balance())
        };
        assert_eq!(of(&[(0.0, 0.0)]), (None, None));
        assert_eq!(of(&[(0.5, 0.5), (-0.2, -0.2)]).0, Some(1.0));
        assert_eq!(of(&[(0.5, -0.5)]), (Some(-1.0), Some(0.0)));
        assert_eq!(of(&[(0.5, 0.5), (0.5, -0.5)]).0, Some(0.0));
        assert_eq!(of(&[(0.5, 0.0)]), (Some(0.0), Some(-1.0)));
    }

    #[test]
    fn the_bands_go_over_all_frequencies() {
        assert_eq!(stereo_band_range(0).0, 20.0);
        let top = stereo_band_range(STEREO_BANDS - 1).1;
        assert!((top - 20_000.0).abs() < 10.0, "{top}");
        for band in 0..STEREO_BANDS {
            let (low, high) = stereo_band_range(band);
            let middle = stereo_band_hz(band);
            assert!((middle / (low * high).sqrt() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn joined_points_keep_their_order_and_their_limit() {
        let mut first = StereoParts::SILENCE;
        first.points.push(0.5, -0.25);
        let mut second = StereoParts::SILENCE;
        for _ in 0..20 {
            second.points.push(9.0, 0.0);
        }
        second.total.add(1.0, 0.5);
        first.join(&second);
        assert_eq!(first.total, second.total);
        let points: Vec<_> = first.points.iter().collect();
        assert_eq!(points.len(), STEREO_POINTS);
        assert!((points[0][0] - 0.5).abs() < 1e-3 && (points[0][1] + 0.25).abs() < 1e-3);
        // The limit of the small form.
        assert!((points[1][0] - 4.0).abs() < 1e-2);
    }
}
