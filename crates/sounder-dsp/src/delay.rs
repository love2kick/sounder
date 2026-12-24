//! A fixed stereo delay line.

/// Give the next index of a ring buffer of `len` entries.
///
/// A compare is cheaper than the integer division of `%` in the loops of
/// each sample.
#[inline(always)]
pub(crate) fn wrap_next(index: usize, len: usize) -> usize {
    let next = index + 1;
    if next >= len { 0 } else { next }
}

/// A stereo delay with a fixed length in frames.
///
/// The constructor allocates the buffer. `process` does not allocate.
#[derive(Debug, Clone)]
pub struct DelayLine {
    buffer: Box<[(f32, f32)]>,
    position: usize,
}

impl DelayLine {
    /// Make a delay of `frames` frames. 0 frames gives no delay.
    pub fn new(frames: usize) -> Self {
        Self {
            buffer: vec![(0.0, 0.0); frames].into_boxed_slice(),
            position: 0,
        }
    }

    /// The delay in frames.
    pub fn frames(&self) -> usize {
        self.buffer.len()
    }

    /// Copy the content and the position of `other` if it has the same length.
    ///
    /// Thus a new delay line continues the signal of the old one. Does not allocate.
    pub fn copy_state_from(&mut self, other: &DelayLine) {
        if self.buffer.len() == other.buffer.len() {
            self.buffer.copy_from_slice(&other.buffer);
            self.position = other.position;
        }
    }

    /// Tell if the delay holds only silence: silence in then gives silence
    /// out and changes nothing.
    pub fn is_clear(&self) -> bool {
        crate::silence::is_silence(&self.buffer)
    }

    /// Put one frame in and give the frame from `frames` frames before.
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.buffer.is_empty() {
            return (left, right);
        }
        let out = std::mem::replace(&mut self.buffer[self.position], (left, right));
        self.position = wrap_next(self.position, self.buffer.len());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_delay_passes_through() {
        let mut delay = DelayLine::new(0);
        assert_eq!(delay.process(0.5, -0.5), (0.5, -0.5));
    }

    #[test]
    fn copy_state_continues_signal() {
        let mut old = DelayLine::new(2);
        old.process(1.0, 0.0);
        let mut new = DelayLine::new(2);
        new.copy_state_from(&old);
        new.process(2.0, 0.0);
        assert_eq!(new.process(3.0, 0.0).0, 1.0);
    }

    #[test]
    fn delays_by_exact_frames() {
        let mut delay = DelayLine::new(3);
        let out: Vec<f32> = (1..=6).map(|n| delay.process(n as f32, 0.0).0).collect();
        assert_eq!(out, [0.0, 0.0, 0.0, 1.0, 2.0, 3.0]);
    }
}
