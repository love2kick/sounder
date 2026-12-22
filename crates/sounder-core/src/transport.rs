//! The transport state that the engine gives to devices: tempo, position and play state.

/// The transport at one frame, for tempo-synced devices and plugins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransportInfo {
    /// Tells if the transport plays.
    pub playing: bool,
    /// The tempo in quarter notes per minute.
    pub tempo: f64,
    /// The position in quarter notes from the song start.
    pub beats: f64,
    /// The number of quarter notes in one frame at this tempo.
    pub beats_per_frame: f64,
    /// The numerator of the time signature.
    pub numerator: u16,
    /// The denominator of the time signature.
    pub denominator: u16,
    /// A bar line in quarter notes: the start of the time signature. The bar
    /// lines count from it, also before it.
    pub bar_origin: f64,
}

impl Default for TransportInfo {
    fn default() -> Self {
        Self {
            playing: false,
            tempo: 120.0,
            beats: 0.0,
            beats_per_frame: 0.0,
            numerator: 4,
            denominator: 4,
            bar_origin: 0.0,
        }
    }
}

impl TransportInfo {
    /// Give the transport `frames` frames later. A stopped transport does not move.
    pub fn advanced(&self, frames: u32) -> Self {
        if !self.playing {
            return *self;
        }
        Self {
            beats: self.beats + self.beats_per_frame * f64::from(frames),
            ..*self
        }
    }

    /// The length of one bar in quarter notes.
    pub fn bar_beats(&self) -> f64 {
        f64::from(self.numerator.max(1)) * 4.0 / f64::from(self.denominator.max(1))
    }

    /// The number of the bar at the position, from 0. The time signature is the same for all bars.
    pub fn bar_number(&self) -> i32 {
        (self.beats / self.bar_beats()).floor() as i32
    }

    /// The start of the bar at the position, in quarter notes.
    pub fn bar_start(&self) -> f64 {
        f64::from(self.bar_number()) * self.bar_beats()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advanced_moves_only_while_playing() {
        let info = TransportInfo {
            playing: true,
            beats: 1.0,
            beats_per_frame: 0.001,
            ..TransportInfo::default()
        };
        assert!((info.advanced(500).beats - 1.5).abs() < 1e-12);
        let stopped = TransportInfo {
            playing: false,
            ..info
        };
        assert_eq!(stopped.advanced(500).beats, 1.0);
    }

    #[test]
    fn bar_of_three_four() {
        let info = TransportInfo {
            beats: 7.5,
            numerator: 3,
            denominator: 4,
            ..TransportInfo::default()
        };
        assert_eq!(info.bar_number(), 2);
        assert_eq!(info.bar_start(), 6.0);
    }
}
