//! The monitor stage: what the person hears, after the master and its limiter.
//!
//! It makes the output quieter ("Dim"), sums left and right ("Mono") and plays a
//! reference in place of the mix ("Ref"). Only the outputs 1 and 2 of the audio device
//! go through it. The meters, the loudness meter and the resample recording read the
//! signal before it, and the offline render never turns it on: its output then has the
//! same bits as its input.
//!
//! No change makes a step in the signal: each one is a linear ramp, and a reference
//! that jumps or changes fades from the old place to the new one. A change that comes
//! during such a fade waits for its end.
//!
//! The audio thread never frees a buffer: the UI thread keeps a reference to each one.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::{Limiter, SmoothedValue};

/// The ramp of the gain and of the mono sum in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The fade between the mix and the reference, and between two places of the
/// reference, in seconds.
const FADE_SECONDS: f32 = 0.03;

/// The ramp of the gain of a reference that sounds, in seconds: slow, because the
/// change can be large.
const GAIN_SECONDS: f32 = 0.3;

/// A reference: the audio that the person hears in place of the mix.
///
/// The buffer must have the engine sample rate. Keep a reference to the buffer in the UI
/// thread: the engine must not free it.
#[derive(Debug, Clone)]
pub struct Reference {
    /// The audio.
    pub buffer: Arc<AudioBuffer>,
    /// The frame where it starts.
    pub frame: usize,
    /// The gain. The engine uses at most 1.
    pub gain: f32,
}

/// The state of the monitor stage. A new engine starts with it, without a ramp.
#[derive(Debug, Clone)]
pub struct MonitorState {
    /// The gain of the output, from 0 to 1.
    pub gain: f32,
    /// Tells if both sides play the mean of left and right.
    pub mono: bool,
    /// The reference, or `None` before the first one.
    pub reference: Option<Reference>,
    /// Tells if the reference plays in place of the mix.
    pub hear_reference: bool,
}

impl Default for MonitorState {
    fn default() -> Self {
        Self {
            gain: 1.0,
            mono: false,
            reference: None,
            hear_reference: false,
        }
    }
}

/// What came out of the monitor stage over the last meter interval.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MonitorStatus {
    /// The largest sample of all outputs of the device, also of the cue output.
    pub peak: f32,
    /// The next frame of the reference while it sounds, or `None`.
    pub reference_frame: Option<usize>,
}

/// One place in a reference that plays.
struct Head {
    buffer: Arc<AudioBuffer>,
    frame: usize,
    gain: SmoothedValue,
}

impl Head {
    fn new(reference: Reference, gain_ramp: u32) -> Self {
        Self {
            frame: reference.frame % reference.buffer.frames().max(1),
            gain: SmoothedValue::new(safe_gain(reference.gain), gain_ramp),
            buffer: reference.buffer,
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        let (left, right) = self.buffer.stereo_frame(self.frame);
        let gain = self.gain.next_value();
        self.frame += 1;
        (left * gain, right * gain)
    }

    /// Give the same audio with the same gain at another frame.
    fn at(&self, frame: usize) -> Reference {
        Reference {
            buffer: Arc::clone(&self.buffer),
            frame,
            gain: self.gain.target(),
        }
    }
}

/// Give a gain that is safe for the ears: from 0 to 1.
fn safe_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The monitor stage of the engine.
pub(crate) struct Monitor {
    gain: SmoothedValue,
    /// The part of the mono sum, from 0 to 1.
    mono: SmoothedValue,
    /// Tells if the person wants to hear the reference.
    hear: bool,
    /// The part of the reference in the output, from 0 to 1.
    heard: f32,
    /// The change of `heard` and `faded` for each frame.
    step: f32,
    /// The length of a fade in frames.
    fade_frames: usize,
    gain_ramp: u32,
    head: Option<Head>,
    /// The place before the last jump, while it fades out.
    ending: Option<Head>,
    /// The level of `head` in its fade with `ending`, from 0 to 1.
    faded: f32,
    /// The change that waits for the end of the fade.
    waiting: Option<Reference>,
    /// Keeps the reference and a preview on top of it in the range. It changes nothing
    /// under full scale.
    limiter: Limiter,
    /// The largest output sample since the last [`Monitor::take_status`].
    peak: f32,
}

impl Monitor {
    /// Make a stage that changes nothing, for a sample rate in Hz.
    pub(crate) fn new(sample_rate: f32) -> Self {
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let fade_frames = (FADE_SECONDS * sample_rate).round().max(1.0);
        Self {
            gain: SmoothedValue::new(1.0, ramp),
            mono: SmoothedValue::new(0.0, ramp),
            hear: false,
            heard: 0.0,
            step: 1.0 / fade_frames,
            fade_frames: fade_frames as usize,
            gain_ramp: SmoothedValue::ramp_samples_for(GAIN_SECONDS, sample_rate),
            head: None,
            ending: None,
            faded: 1.0,
            waiting: None,
            limiter: Limiter::new(sample_rate, 1.0),
            peak: 0.0,
        }
    }

    /// Take a full state at once, without a ramp. Only before the first block: it can
    /// free the buffers of the state before.
    pub(crate) fn start_with(&mut self, state: MonitorState) {
        self.gain.set_target_in(safe_gain(state.gain), 0);
        self.mono.set_target_in(f32::from(state.mono), 0);
        self.head = state.reference.map(|r| Head::new(r, self.gain_ramp));
        self.hear = state.hear_reference;
        self.heard = f32::from(self.hear && self.head.is_some());
    }

    /// Set the gain of the output and the mono sum.
    pub(crate) fn set_output(&mut self, gain: f32, mono: bool) {
        self.gain.set_target(safe_gain(gain));
        self.mono.set_target(f32::from(mono));
    }

    /// Use another reference, or the same one from another frame.
    pub(crate) fn set_reference(&mut self, reference: Reference) {
        if self.heard == 0.0 {
            // Nobody hears it: no fade.
            self.head = Some(Head::new(reference, self.gain_ramp));
            self.ending = None;
            self.waiting = None;
        } else if self.ending.is_some() {
            self.waiting = Some(reference);
        } else {
            self.jump(reference);
        }
    }

    /// Go to a frame of the reference.
    pub(crate) fn seek(&mut self, frame: usize) {
        if let Some(waiting) = &mut self.waiting {
            waiting.frame = frame;
        } else if let Some(reference) = self.head.as_ref().map(|head| head.at(frame)) {
            self.set_reference(reference);
        }
    }

    /// Play the reference with a gain in place of the mix, or the mix (`None`).
    pub(crate) fn hear_reference(&mut self, gain: Option<f32>) {
        self.hear = gain.is_some();
        let Some(gain) = gain.map(safe_gain) else {
            return;
        };
        if let Some(waiting) = &mut self.waiting {
            waiting.gain = gain;
        }
        if let Some(head) = &mut self.head {
            if self.heard == 0.0 {
                head.gain.set_target_in(gain, 0);
            } else {
                head.gain.set_target(gain);
            }
        }
    }

    /// Start the fade from the place that plays to a new one.
    fn jump(&mut self, reference: Reference) {
        let head = Head::new(reference, self.gain_ramp);
        self.ending = self.head.replace(head);
        self.faded = 0.0;
    }

    /// Give the next frame of the reference.
    fn next_reference(&mut self) -> (f32, f32) {
        if self.ending.is_none() {
            if let Some(next) = self.waiting.take() {
                self.jump(next);
            } else if let Some(head) = &self.head
                && head.frame + self.fade_frames >= head.buffer.frames()
            {
                // The end of the file: it plays again from its start.
                let start = head.at(0);
                self.jump(start);
            }
        }
        let Some(head) = &mut self.head else {
            return (0.0, 0.0);
        };
        let (left, right) = head.next_frame();
        let Some(ending) = &mut self.ending else {
            return (left, right);
        };
        self.faded = (self.faded + self.step).min(1.0);
        let (old_left, old_right) = ending.next_frame();
        let (new, old) = (self.faded, 1.0 - self.faded);
        if self.faded >= 1.0 {
            self.ending = None;
        }
        (left * new + old_left * old, right * new + old_right * old)
    }

    /// Process one frame of the master output `mix` (after the limiter, with the preview).
    /// `preview` alone plays on top of the reference.
    pub(crate) fn next_frame(&mut self, mix: (f32, f32), preview: (f32, f32)) -> (f32, f32) {
        let (mut left, mut right) = mix;
        let wanted = self.hear && self.head.is_some();
        if wanted || self.heard > 0.0 {
            self.heard = if wanted {
                (self.heard + self.step).min(1.0)
            } else {
                (self.heard - self.step).max(0.0)
            };
            let reference = self.next_reference();
            let reference = self
                .limiter
                .process(reference.0 + preview.0, reference.1 + preview.1);
            let song = 1.0 - self.heard;
            left = left * song + reference.0 * self.heard;
            right = right * song + reference.1 * self.heard;
        }
        let mono = self.mono.next_value();
        if mono > 0.0 {
            let middle = 0.5 * (left + right);
            left = left * (1.0 - mono) + middle * mono;
            right = right * (1.0 - mono) + middle * mono;
        }
        let gain = self.gain.next_value();
        (left * gain, right * gain)
    }

    /// Note a sample that goes to the device.
    pub(crate) fn note_peak(&mut self, sample: f32) {
        self.peak = self.peak.max(sample.abs());
    }

    /// Give the values since the last call.
    pub(crate) fn take_status(&mut self) -> MonitorStatus {
        MonitorStatus {
            peak: std::mem::take(&mut self.peak),
            reference_frame: (self.head.as_ref())
                .filter(|_| self.heard > 0.0)
                .map(|head| head.frame),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;
    const FADE: usize = 1_440;

    fn buffer(frames: usize, value: impl Fn(usize) -> f32) -> Arc<AudioBuffer> {
        let wave: Vec<f32> = (0..frames).map(value).collect();
        Arc::new(AudioBuffer::new(48_000, vec![wave]))
    }

    fn reference(buffer: &Arc<AudioBuffer>, frame: usize, gain: f32) -> Reference {
        Reference {
            buffer: Arc::clone(buffer),
            frame,
            gain,
        }
    }

    /// Give the left side of `frames` frames with a constant mix.
    fn run(monitor: &mut Monitor, mix: (f32, f32), frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|_| monitor.next_frame(mix, (0.0, 0.0)).0)
            .collect()
    }

    fn largest_step(from: f32, samples: &[f32]) -> f32 {
        let before = std::iter::once(from).chain(samples.iter().copied());
        before
            .zip(samples)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_stage_that_is_off_changes_no_bit() {
        let mut monitor = Monitor::new(RATE);
        for n in 0..5_000 {
            let mix = ((n as f32 * 0.31).sin() * 1.7, -(n as f32 * 0.17).cos());
            assert_eq!(monitor.next_frame(mix, (0.3, 0.3)), mix);
        }
        // Also after each part was on and off again.
        monitor.set_reference(reference(&buffer(9_000, |_| 0.5), 0, 1.0));
        monitor.set_output(0.2, true);
        monitor.hear_reference(Some(1.0));
        run(&mut monitor, (0.1, 0.2), 4_000);
        monitor.set_output(1.0, false);
        monitor.hear_reference(None);
        run(&mut monitor, (0.1, 0.2), 4_000);
        assert_eq!(monitor.next_frame((0.7, -0.9), (0.0, 0.0)), (0.7, -0.9));
        assert_eq!(monitor.take_status().reference_frame, None);
    }

    /// LS-26: "Dim" and "Mono" go in a ramp of 20 ms.
    #[test]
    fn dim_and_mono_ramp_without_a_jump() {
        let mut monitor = Monitor::new(RATE);
        monitor.set_output(0.251, false);
        let dim = run(&mut monitor, (1.0, 1.0), 960);
        assert!(largest_step(1.0, &dim) < 1.0 / 900.0);
        assert_eq!(dim[959], 0.251);
        monitor.set_output(1.0, true);
        let mono: Vec<_> = (0..960)
            .map(|_| monitor.next_frame((1.0, -0.5), (0.0, 0.0)))
            .collect();
        assert_eq!(mono[959], (0.25, 0.25));
        // A gain over 1 or a value that is no number is never louder than the mix.
        for wrong in [4.0, f32::INFINITY, f32::NAN] {
            monitor.set_output(wrong, false);
            let out = run(&mut monitor, (0.5, 0.5), 2_000);
            assert!(out.iter().all(|x| *x <= 0.5), "{wrong}");
        }
    }

    /// LS-28: the reference comes and goes in 30 ms, and goes on from its last place.
    #[test]
    fn the_reference_takes_the_place_of_the_mix_and_keeps_its_place() {
        let mut monitor = Monitor::new(RATE);
        let sound = buffer(48_000, |n| n as f32 / 48_000.0);
        // Without a reference, "Ref" plays the mix.
        monitor.hear_reference(Some(0.5));
        assert_eq!(run(&mut monitor, (0.4, 0.4), 100), vec![0.4; 100]);
        monitor.hear_reference(None);
        monitor.set_reference(reference(&sound, 0, 0.5));
        monitor.hear_reference(Some(0.5));
        let start = run(&mut monitor, (0.4, 0.4), FADE + 1);
        assert!(largest_step(0.4, &start) < 0.001);
        assert_eq!(start[FADE], FADE as f32 / 48_000.0 * 0.5);
        monitor.hear_reference(None);
        let end = run(&mut monitor, (0.4, 0.4), FADE + 1);
        assert!(largest_step(start[FADE], &end) < 0.001);
        // The mix again, bit for bit. The reference waits.
        assert_eq!(end[FADE], 0.4);
        run(&mut monitor, (0.4, 0.4), 10_000);
        monitor.hear_reference(Some(0.5));
        let again = run(&mut monitor, (0.0, 0.0), FADE);
        let frame = monitor.take_status().reference_frame.unwrap();
        assert!((3 * FADE..3 * FADE + 4).contains(&frame), "{frame}");
        assert!((again[FADE - 1] - (frame - 1) as f32 / 96_000.0).abs() < 1e-6);
    }

    /// Fast jumps, another file and the end of the file: no step in the signal, and no
    /// buffer goes away here.
    #[test]
    fn jumps_and_the_end_of_the_file_make_no_click() {
        let mut monitor = Monitor::new(RATE);
        // Two levels: a cut from one to the other is a step of 1.6.
        let sound = buffer(48_000, |n| if n < 24_000 { 0.8 } else { -0.8 });
        let other = buffer(48_000, |_| 0.6);
        monitor.set_reference(reference(&sound, 0, 1.0));
        monitor.hear_reference(Some(1.0));
        run(&mut monitor, (0.0, 0.0), 3_000);
        let mut last = 0.8;
        for frame in [30_000, 1_000, 40_000, 2_000, 33_000] {
            // A drag on the overview: each jump comes before the fade of the last one ends.
            monitor.seek(frame);
            let out = run(&mut monitor, (0.0, 0.0), 300);
            assert!(largest_step(last, &out) < 0.002);
            last = out[299];
        }
        let out = run(&mut monitor, (0.0, 0.0), 2 * FADE);
        assert!(largest_step(last, &out) < 0.002);
        assert_eq!(out[2 * FADE - 1], -0.8, "the last jump wins");
        // To the end of the file and on from its start.
        let out = run(&mut monitor, (0.0, 0.0), 16_000);
        assert!(largest_step(-0.8, &out) < 0.002);
        assert_eq!(out[15_999], 0.8);
        assert!(monitor.take_status().reference_frame.unwrap() < 6_000);
        // Another file, and a jump in it before it sounds.
        monitor.set_reference(reference(&other, 0, 1.0));
        monitor.set_reference(reference(&sound, 0, 1.0));
        monitor.seek(30_000);
        let out = run(&mut monitor, (0.0, 0.0), 2 * FADE);
        assert!(largest_step(0.8, &out) < 0.002);
        assert_eq!(out[2 * FADE - 1], -0.8);
        assert_eq!(Arc::strong_count(&other), 1, "the engine let it go");
    }

    /// LS-29: a new gain of a reference that sounds is slow, and never over 0 dB.
    #[test]
    fn a_new_gain_of_the_reference_is_slow_and_never_over_full_scale() {
        let mut monitor = Monitor::new(RATE);
        monitor.set_reference(reference(&buffer(96_000, |_| 1.0), 0, 0.1));
        monitor.hear_reference(Some(0.1));
        run(&mut monitor, (0.0, 0.0), 2_000);
        monitor.hear_reference(Some(8.0));
        let out = run(&mut monitor, (0.0, 0.0), 14_400);
        // The last step takes the rounding errors of the ramp.
        assert!(largest_step(0.1, &out) < 0.001);
        assert!((out[7_200] - 0.55).abs() < 0.001);
        assert!(out[14_399] > 0.999 && out.iter().all(|x| *x <= 1.0));
    }

    /// A preview sounds on top of the reference, and both together stay in the range.
    #[test]
    fn a_preview_sounds_on_top_of_the_reference() {
        let mut monitor = Monitor::new(RATE);
        monitor.set_reference(reference(&buffer(96_000, |_| 0.2), 0, 1.0));
        monitor.hear_reference(Some(1.0));
        run(&mut monitor, (0.9, 0.9), 2_000);
        let (left, right) = monitor.next_frame((0.9, 0.9), (0.3, 0.1));
        assert!((left - 0.5).abs() < 1e-6 && (right - 0.3).abs() < 1e-6);
        monitor.set_reference(reference(&buffer(96_000, |_| 0.9), 0, 1.0));
        run(&mut monitor, (0.0, 0.0), 2_000);
        assert!(monitor.next_frame((0.0, 0.0), (0.7, 0.7)).0 <= 1.0);
    }

    /// A change of the audio device: the first frame has the full state.
    #[test]
    fn a_new_engine_starts_with_the_state() {
        let mut monitor = Monitor::new(RATE);
        monitor.start_with(MonitorState {
            gain: 0.5,
            mono: true,
            reference: Some(reference(&buffer(48_000, |_| 0.8), 24_000, 0.5)),
            hear_reference: true,
        });
        assert_eq!(monitor.next_frame((1.0, 1.0), (0.0, 0.0)), (0.2, 0.2));
        assert_eq!(monitor.take_status().reference_frame, Some(24_001));
    }
}
