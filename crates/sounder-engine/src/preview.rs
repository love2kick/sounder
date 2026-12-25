//! The preview voice: plays one audio file once, on top of the mix.
//!
//! The browser uses it to listen to a sample or a kit before the load. The
//! voice fades in and out in a few milliseconds, so a start, a stop or a new
//! file makes no click. The UI thread keeps its own reference to each buffer,
//! so the audio thread never frees a buffer.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;

/// The length of the fade in and out in seconds.
const FADE_SECONDS: f32 = 0.005;

/// One playing buffer and its position.
struct Voice {
    buffer: Arc<AudioBuffer>,
    frame: usize,
    /// The gain of the fade, from 0 to 1.
    level: f32,
    /// The gain of the file from the UI thread.
    gain: f32,
}

/// The preview voice of the engine.
pub(crate) struct Preview {
    /// The buffer that plays and fades in.
    current: Option<Voice>,
    /// The buffer that fades out after a stop or a new file.
    ending: Option<Voice>,
    /// The change of the fade gain for each frame.
    step: f32,
}

impl Preview {
    /// Make a silent preview voice for a sample rate in Hz.
    pub(crate) fn new(sample_rate: f64) -> Self {
        Self {
            current: None,
            ending: None,
            step: 1.0 / (FADE_SECONDS * sample_rate as f32).max(1.0),
        }
    }

    /// Play a buffer from its start with a gain, or stop (`None`). The buffer that
    /// played fades out with its own gain.
    pub(crate) fn play(&mut self, sound: Option<(Arc<AudioBuffer>, f32)>) {
        // A buffer that still fades out stops at once: two fades are enough.
        self.ending = self.current.take();
        self.current = sound.map(|(buffer, gain)| Voice {
            buffer,
            frame: 0,
            level: 0.0,
            gain,
        });
    }

    /// Give the next stereo frame of the preview.
    pub(crate) fn next_frame(&mut self) -> (f32, f32) {
        let mut out = (0.0, 0.0);
        if let Some(voice) = &mut self.current {
            voice.level = (voice.level + self.step).min(1.0);
            let (left, right) = voice.buffer.stereo_frame(voice.frame);
            let gain = voice.level * voice.gain;
            out = (left * gain, right * gain);
            voice.frame += 1;
            if voice.frame >= voice.buffer.frames() {
                self.current = None;
            }
        }
        if let Some(voice) = &mut self.ending {
            voice.level -= self.step;
            let (left, right) = voice.buffer.stereo_frame(voice.frame);
            let gain = voice.level.max(0.0) * voice.gain;
            out.0 += left * gain;
            out.1 += right * gain;
            voice.frame += 1;
            if voice.level <= 0.0 || voice.frame >= voice.buffer.frames() {
                self.ending = None;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(frames: usize, value: f32) -> Arc<AudioBuffer> {
        Arc::new(AudioBuffer::new(48_000, vec![vec![value; frames]]))
    }

    #[test]
    fn plays_once_with_a_fade_in_then_stops() {
        let mut preview = Preview::new(48_000.0);
        preview.play(Some((buffer(1_000, 1.0), 0.25)));
        let frames: Vec<f32> = (0..1_200).map(|_| preview.next_frame().0).collect();
        assert!(frames[0] > 0.0 && frames[0] < 0.01);
        // 5 ms at 48 kHz: full level after 240 frames.
        assert!((frames[300] - 0.25).abs() < 1e-6);
        assert_eq!(frames[1_000], 0.0);
    }

    #[test]
    fn stop_and_new_file_fade_out_without_a_jump() {
        let mut preview = Preview::new(48_000.0);
        let old = buffer(10_000, 1.0);
        preview.play(Some((Arc::clone(&old), 0.7)));
        for _ in 0..500 {
            preview.next_frame();
        }
        preview.play(Some((buffer(10_000, -1.0), 0.5)));
        let mut last = preview.next_frame().0;
        assert!(last > 0.6, "{last}");
        for _ in 0..500 {
            let next = preview.next_frame().0;
            assert!((next - last).abs() < 0.02, "jump from {last} to {next}");
            last = next;
        }
        preview.play(None);
        for _ in 0..300 {
            preview.next_frame();
        }
        assert_eq!(preview.next_frame(), (0.0, 0.0));
        // The engine side gave back its references: only the test has the buffer.
        assert_eq!(Arc::strong_count(&old), 1);
    }
}
