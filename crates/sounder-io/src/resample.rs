//! Sample rate conversion of a stream of planar audio (`rubato`).

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Indexing, ResampleError, Resampler, ResamplerConstructionError};

/// The number of input frames for one resampler call.
const CHUNK_FRAMES: usize = 1024;

/// An error of the sample rate conversion.
#[derive(Debug, thiserror::Error)]
pub enum ResampleFailure {
    /// The resampler cannot use these sample rates.
    #[error("cannot make the resampler: {0}")]
    Construction(#[from] ResamplerConstructionError),
    /// The resampler stopped with an error.
    #[error("resampler error: {0}")]
    Process(#[from] ResampleError),
    /// A buffer has an incorrect size. This is a bug in Sounder.
    #[error("resampler buffer error: {0}")]
    Buffer(String),
}

/// Receives the resampler output: one vector for each channel and the number of valid frames.
pub(crate) type Sink<'a, E> = dyn FnMut(&[Vec<f32>], usize) -> Result<(), E> + 'a;

/// A resampler that takes input of any length and gives output in parts.
///
/// The output has no start delay and the correct total length:
/// `ceil(input frames * output rate / input rate)`.
pub(crate) struct StreamResampler {
    resampler: Fft<f32>,
    channels: usize,
    from: u64,
    to: u64,
    /// The input that waits for a full chunk.
    input: Vec<Vec<f32>>,
    filled: usize,
    output: Vec<Vec<f32>>,
    /// The output frames to drop at the start (the resampler delay).
    skip: usize,
    frames_in: u64,
    frames_out: u64,
}

impl StreamResampler {
    /// Make a resampler from `from` Hz to `to` Hz for `channels` channels.
    pub(crate) fn new(from: u32, to: u32, channels: usize) -> Result<Self, ResampleFailure> {
        let resampler = Fft::<f32>::new(
            from as usize,
            to as usize,
            CHUNK_FRAMES,
            channels,
            FixedSync::Input,
        )?;
        let input_frames = resampler.input_frames_max();
        let output_frames = resampler.output_frames_max();
        Ok(Self {
            skip: resampler.output_delay(),
            resampler,
            channels,
            from: u64::from(from),
            to: u64::from(to),
            input: vec![vec![0.0; input_frames]; channels],
            filled: 0,
            output: vec![vec![0.0; output_frames]; channels],
            frames_in: 0,
            frames_out: 0,
        })
    }

    /// Add input frames. Give the ready output frames to `sink`.
    ///
    /// `input` has one slice for each channel. All slices have the same length.
    pub(crate) fn push<E>(&mut self, input: &[&[f32]], sink: &mut Sink<'_, E>) -> Result<(), E>
    where
        E: From<ResampleFailure>,
    {
        let frames = input.first().map_or(0, |c| c.len());
        let mut done = 0;
        while done < frames {
            let needed = self.resampler.input_frames_next();
            let count = (needed - self.filled).min(frames - done);
            for (target, source) in self.input.iter_mut().zip(input) {
                target[self.filled..self.filled + count]
                    .copy_from_slice(&source[done..done + count]);
            }
            self.filled += count;
            done += count;
            self.frames_in += count as u64;
            if self.filled == needed {
                self.process(None, sink)?;
            }
        }
        Ok(())
    }

    /// Process the last input and the resampler delay. Give the rest of the output to `sink`.
    pub(crate) fn finish<E>(mut self, sink: &mut Sink<'_, E>) -> Result<(), E>
    where
        E: From<ResampleFailure>,
    {
        let expected = self.expected_output();
        let mut partial = Some(self.filled);
        while self.frames_out < expected {
            // After the last real input, the resampler gets silence until all output is out.
            self.process(partial.take().or(Some(0)), sink)?;
        }
        Ok(())
    }

    /// Give the total output length for the input so far. Integer math gives the exact value.
    fn expected_output(&self) -> u64 {
        (self.frames_in * self.to).div_ceil(self.from)
    }

    fn process<E>(&mut self, partial_len: Option<usize>, sink: &mut Sink<'_, E>) -> Result<(), E>
    where
        E: From<ResampleFailure>,
    {
        let input_frames = self.input[0].len();
        let output_frames = self.output[0].len();
        let input = SequentialSliceOfVecs::new(&self.input, self.channels, input_frames)
            .map_err(|error| ResampleFailure::Buffer(error.to_string()))?;
        let mut output =
            SequentialSliceOfVecs::new_mut(&mut self.output, self.channels, output_frames)
                .map_err(|error| ResampleFailure::Buffer(error.to_string()))?;
        let indexing = partial_len.map(|len| Indexing::new().partial_len(len));
        let (_, written) = self
            .resampler
            .process_into_buffer(&input, &mut output, indexing.as_ref())
            .map_err(ResampleFailure::from)?;
        self.filled = 0;

        let skipped = written.min(self.skip);
        self.skip -= skipped;
        let expected = self.expected_output();
        // At the end, give only the frames up to the expected total length.
        let available = written - skipped;
        let count = if partial_len.is_some() {
            available.min(expected.saturating_sub(self.frames_out) as usize)
        } else {
            available
        };
        if count == 0 {
            return Ok(());
        }
        if skipped > 0 {
            for channel in &mut self.output {
                channel.copy_within(skipped..skipped + count, 0);
            }
        }
        self.frames_out += count as u64;
        sink(&self.output, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resample(from: u32, to: u32, input: &[f32], push_size: usize) -> Vec<f32> {
        let mut resampler = StreamResampler::new(from, to, 1).unwrap();
        let mut out = Vec::new();
        let mut sink = |data: &[Vec<f32>], frames: usize| -> Result<(), ResampleFailure> {
            out.extend_from_slice(&data[0][..frames]);
            Ok(())
        };
        for part in input.chunks(push_size) {
            resampler.push(&[part], &mut sink).unwrap();
        }
        resampler.finish(&mut sink).unwrap();
        out
    }

    fn sine(rate: u32, hz: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| (std::f32::consts::TAU * hz * n as f32 / rate as f32).sin())
            .collect()
    }

    #[test]
    fn output_length_matches_ratio() {
        for frames in [1, 1_000, 44_100, 100_003] {
            let out = resample(44_100, 48_000, &vec![0.0; frames], 777);
            assert_eq!(
                out.len() as u64,
                (frames as u64 * 48_000).div_ceil(44_100),
                "{frames}"
            );
        }
    }

    #[test]
    fn output_has_no_start_delay() {
        // A sine at 44.1 kHz must match the same sine at 48 kHz after conversion.
        let input = sine(44_100, 441.0, 44_100);
        let expected = sine(48_000, 441.0, 48_000);
        let out = resample(44_100, 48_000, &input, 4_096);
        // Skip the edges: the filter has a transient at the start and the end of the signal.
        let max_error = out[1_000..47_000]
            .iter()
            .zip(&expected[1_000..47_000])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_error < 0.01, "max error: {max_error}");
    }

    #[test]
    fn push_size_does_not_change_output() {
        let input = sine(48_000, 1_000.0, 10_000);
        let a = resample(48_000, 44_100, &input, 1);
        let b = resample(48_000, 44_100, &input, 10_000);
        assert_eq!(a, b);
    }
}
