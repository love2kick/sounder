//! The pitch glide (portamento): the pitch moves to a new note in a set time.

/// A pitch in semitones that glides to a target pitch at a constant speed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Glide {
    current: f32,
    target: f32,
    /// The change in semitones for each frame, always positive.
    step: f32,
}

impl Glide {
    /// Make a glide that stays at `note`.
    pub fn new(note: f32) -> Self {
        Self {
            current: note,
            target: note,
            step: 0.0,
        }
    }

    /// Glide to `note` in `seconds`. A time of 0 jumps at once.
    pub fn set_target(&mut self, note: f32, seconds: f32, sample_rate: f32) {
        self.target = note;
        let frames = seconds * sample_rate;
        if frames < 1.0 {
            self.current = note;
            self.step = 0.0;
        } else {
            self.step = (note - self.current).abs() / frames;
        }
    }

    /// Jump to `note` at once.
    pub fn jump(&mut self, note: f32) {
        *self = Self::new(note);
    }

    /// Give the pitch of the next frame in semitones.
    pub fn next_note(&mut self) -> f32 {
        let distance = self.target - self.current;
        if distance.abs() <= self.step {
            self.current = self.target;
        } else {
            self.current += self.step.copysign(distance);
        }
        self.current
    }

    /// The pitch now in semitones.
    pub fn current(&self) -> f32 {
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_takes_the_set_time() {
        let mut glide = Glide::new(60.0);
        glide.set_target(72.0, 0.1, 1_000.0);
        let notes: Vec<f32> = (0..100).map(|_| glide.next_note()).collect();
        assert!(notes[49] > 65.5 && notes[49] < 66.5, "{}", notes[49]);
        assert!((notes[99] - 72.0).abs() < 1e-4);
        assert_eq!(glide.next_note(), 72.0);
    }

    #[test]
    fn zero_time_jumps() {
        let mut glide = Glide::new(60.0);
        glide.set_target(48.0, 0.0, 48_000.0);
        assert_eq!(glide.next_note(), 48.0);
        glide.jump(50.0);
        assert_eq!(glide.current(), 50.0);
    }
}
