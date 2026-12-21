//! Decoded audio in memory.

/// Decoded audio with one sample vector for each channel.
///
/// The engine shares a buffer through `Arc<AudioBuffer>`. The audio thread
/// only reads it.
#[derive(Clone, PartialEq)]
pub struct AudioBuffer {
    sample_rate: u32,
    channels: Box<[Box<[f32]>]>,
    frames: usize,
}

/// The debug text has the size, not the samples: the agent marks take a
/// fingerprint of the debug text of the project at each tool call (D120).
impl std::fmt::Debug for AudioBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "AudioBuffer({} Hz, {} channels, {} frames)",
            self.sample_rate,
            self.channels.len(),
            self.frames
        )
    }
}

impl AudioBuffer {
    /// Make a buffer from one sample vector for each channel.
    ///
    /// If the channels have different lengths, the buffer uses the shortest length.
    pub fn new(sample_rate: u32, channels: Vec<Vec<f32>>) -> Self {
        let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
        let channels = channels
            .into_iter()
            .map(|mut samples| {
                samples.truncate(frames);
                samples.into_boxed_slice()
            })
            .collect();
        Self {
            sample_rate,
            channels,
            frames,
        }
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The number of channels.
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    /// The number of frames.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// The samples of channel `index`, or `None` if the channel does not exist.
    pub fn channel(&self, index: usize) -> Option<&[f32]> {
        self.channels.get(index).map(|samples| &samples[..])
    }

    /// Give the left and right sample of a frame.
    ///
    /// A mono buffer gives the same sample on both sides. A buffer with more
    /// than two channels gives the first two channels. A frame after the end
    /// gives silence.
    pub fn stereo_frame(&self, frame: usize) -> (f32, f32) {
        match &self.channels[..] {
            [] => (0.0, 0.0),
            [mono] => {
                let sample = mono.get(frame).copied().unwrap_or(0.0);
                (sample, sample)
            }
            [left, right, ..] => (
                left.get(frame).copied().unwrap_or(0.0),
                right.get(frame).copied().unwrap_or(0.0),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_text_has_the_size_not_the_samples() {
        let buffer = AudioBuffer::new(48_000, vec![vec![0.25; 480_000]; 2]);
        assert_eq!(
            format!("{buffer:?}"),
            "AudioBuffer(48000 Hz, 2 channels, 480000 frames)"
        );
    }

    #[test]
    fn uses_shortest_channel() {
        let buffer = AudioBuffer::new(48_000, vec![vec![0.0; 10], vec![0.0; 7]]);
        assert_eq!(buffer.frames(), 7);
        assert_eq!(buffer.channel(0).unwrap().len(), 7);
    }

    #[test]
    fn mono_plays_on_both_sides() {
        let buffer = AudioBuffer::new(48_000, vec![vec![0.5, -0.5]]);
        assert_eq!(buffer.stereo_frame(1), (-0.5, -0.5));
    }

    #[test]
    fn stereo_frame_and_end() {
        let buffer = AudioBuffer::new(48_000, vec![vec![0.1, 0.2], vec![0.3, 0.4], vec![9.0, 9.0]]);
        assert_eq!(buffer.stereo_frame(1), (0.2, 0.4));
        assert_eq!(buffer.stereo_frame(2), (0.0, 0.0));
    }
}
