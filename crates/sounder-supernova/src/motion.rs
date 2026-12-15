//! Motion control: two sets that record the movement of one parameter in a loop and play it again.
//!
//! A set has a target parameter, a mode (off, play, record) and a loop length
//! in bars. The loop follows the song position when the transport plays, and
//! an own clock at the transport tempo when it stops. A set keeps 8 points
//! for each quarter note, at most [`MAX_POINTS`] (32 quarter notes). The play
//! goes in a straight line from one point to the next.
//!
//! The data of a set is a flat list of `f32` values, so the plugin can save
//! it in its state: the first value tells if the set has a recording (1) or
//! not (0), then come the points. The points are the parameter values as a
//! part of the parameter range (0 to 1).

/// The number of points for each quarter note.
pub const POINTS_PER_BEAT: f64 = 8.0;

/// The largest number of points of one set.
pub const MAX_POINTS: usize = 256;

/// The number of values of one set in the saved data.
pub const SET_LEN: usize = MAX_POINTS + 1;

/// The longest loop in quarter notes.
pub const MAX_BEATS: f64 = MAX_POINTS as f64 / POINTS_PER_BEAT;

/// The mode of a motion set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionMode {
    /// The set does nothing.
    Off,
    /// The recording sets the target parameter.
    Play,
    /// The target parameter goes into the recording.
    Record,
}

impl MotionMode {
    /// All modes, in the order of the parameter steps.
    pub const ALL: [Self; 3] = [Self::Off, Self::Play, Self::Record];

    /// The names for a stepped parameter.
    pub const NAMES: [&str; 3] = ["Off", "Play", "Record"];

    /// Give the mode for a parameter step. A step out of range gives off.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Off)
    }
}

/// The names of the loop lengths for a stepped parameter.
pub const LENGTH_NAMES: [&str; 4] = ["1 bar", "2 bars", "4 bars", "8 bars"];

/// Give the loop length in quarter notes for a length step and a bar length in quarter notes.
pub fn loop_beats(step: f32, bar_beats: f64) -> f64 {
    let bars = f64::from(1_u8 << (step.max(0.0).round() as u8).min(3));
    (bars * bar_beats).clamp(1.0 / POINTS_PER_BEAT, MAX_BEATS)
}

/// Give the point index and the part of the way to the next point at `beats`, for a loop of `length` quarter notes.
fn point_at(beats: f64, length: f64) -> (usize, usize, f32) {
    let count = ((length * POINTS_PER_BEAT).ceil() as usize).clamp(1, MAX_POINTS);
    let position = beats.rem_euclid(length) * POINTS_PER_BEAT;
    let index = (position.floor() as usize).min(count - 1);
    (index, count, (position - index as f64) as f32)
}

/// Tell if the set data has a recording.
pub fn has_recording(set: &[f32]) -> bool {
    set.first().is_some_and(|flag| *flag >= 0.5)
}

/// Start a new recording: all points get `value` (0 to 1).
pub fn start_recording(set: &mut [f32], value: f32) {
    if let Some((flag, points)) = set.split_first_mut() {
        *flag = 1.0;
        points.fill(value);
    }
}

/// Write `value` (0 to 1) into the point at `beats` of a loop of `length` quarter notes.
pub fn record(set: &mut [f32], beats: f64, length: f64, value: f32) {
    let (index, _, _) = point_at(beats, length);
    if let Some(point) = set.get_mut(1 + index) {
        *point = value;
    }
}

/// Give the recorded value (0 to 1) at `beats` of a loop of `length` quarter notes, or `None` without a recording.
pub fn play(set: &[f32], beats: f64, length: f64) -> Option<f32> {
    if !has_recording(set) {
        return None;
    }
    let points = set.get(1..)?;
    let (index, count, part) = point_at(beats, length);
    let now = *points.get(index)?;
    let next = *points.get((index + 1) % count)?;
    Some(now + (next - now) * part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_length_follows_bars_and_limit() {
        assert_eq!(loop_beats(0.0, 4.0), 4.0);
        assert_eq!(loop_beats(2.0, 3.0), 12.0);
        assert_eq!(loop_beats(3.0, 7.0), MAX_BEATS);
    }

    #[test]
    fn record_and_play_in_a_loop() {
        let mut set = [0.0; SET_LEN];
        assert_eq!(play(&set, 0.0, 4.0), None);
        start_recording(&mut set, 0.5);
        for beat in 0..4 {
            record(&mut set, f64::from(beat) + 0.01, 4.0, beat as f32 / 4.0);
        }
        assert!(has_recording(&set));
        // The point at each beat start has the recorded value. The next loop plays the same.
        assert_eq!(play(&set, 1.0, 4.0), Some(0.25));
        assert_eq!(play(&set, 6.0, 4.0), Some(0.5));
        // Between the beat start point and the next point (still 0.5): half way.
        let half = play(&set, 2.0 + 0.5 / POINTS_PER_BEAT, 4.0).unwrap_or(0.0);
        assert!((half - 0.5).abs() < 1e-6, "{half}");
        // The last point goes back to the first point of the loop.
        let wrap = play(&set, 4.0 - 0.5 / POINTS_PER_BEAT, 4.0).unwrap_or(0.0);
        assert!((wrap - 0.25).abs() < 1e-6, "{wrap}");
    }
}
