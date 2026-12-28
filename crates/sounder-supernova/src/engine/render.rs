//! The render of Supernova: the voices of a control block, and a block without a voice.

use sounder_dsp::TransportInfo;
use sounder_dsp::lfo::{self, Lfo, LfoShape};
use sounder_synths::arp::ArpMode;

use super::voice::{BlockSettings, FrameValues, VoiceFrame, VoiceShared};
use super::{CONTROL_FRAMES, SupernovaEngine};
use crate::table::Table;
use crate::{PARAM_COUNT, index};

/// The settings of the two LFOs in one control block.
struct LfoSettings {
    shape1: LfoShape,
    rate1: f32,
    sync1: Option<f64>,
    rate2: f32,
    sync2: Option<f64>,
    sample_rate: f32,
}

impl LfoSettings {
    /// Give the settings of the parameter values `v` for a sample rate in Hz.
    fn new(v: &[f32; PARAM_COUNT], sample_rate: f32) -> Self {
        Self {
            shape1: LfoShape::from_step(v[index::LFO1_SHAPE]),
            rate1: v[index::LFO1_RATE],
            sync1: lfo::sync_beats(v[index::LFO1_SYNC]),
            rate2: v[index::LFO2_RATE],
            sync2: lfo::sync_beats(v[index::LFO2_SYNC]),
            sample_rate,
        }
    }

    /// Give the next values of the LFOs. `time` is the transport at the frame.
    #[inline]
    fn next_values(&self, lfo1: &mut Lfo, lfo2: &mut Lfo, time: &TransportInfo) -> [f32; 2] {
        let rate = self.sample_rate;
        [
            lfo1.next_value(self.shape1, self.rate1, self.sync1, time, rate),
            lfo2.next_value(LfoShape::Sine, self.rate2, self.sync2, time, rate),
        ]
    }
}

impl SupernovaEngine {
    /// Render the frames from `first` of a render call without a voice, with
    /// the same result as the voice path: the LFOs, the ramps and the effects
    /// run on. `transport` is the transport at frame 0 of the render call.
    pub(super) fn render_idle(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        first: usize,
        transport: &TransportInfo,
    ) {
        let rate = self.sample_rate;
        let frames = left.len();
        if self.arp_on() {
            self.arp.restart();
        }
        // Without a voice nothing reads the LFO values before the last frame:
        // the phases move on without the slow wave functions.
        let last = (first + frames - 1) as u32;
        let lfos = LfoSettings::new(&self.effective, rate);
        let skipped = first as u32..last;
        self.lfo1
            .skip(skipped.clone(), lfos.rate1, lfos.sync1, transport, rate);
        self.lfo2
            .skip(skipped, lfos.rate2, lfos.sync2, transport, rate);
        let time = transport.advanced(last);
        self.lfo_values = lfos.next_values(&mut self.lfo1, &mut self.lfo2, &time);
        self.cutoff.skip(frames);
        self.volume.skip(frames);
        self.effects.process_silence(&self.effective, left, right);
    }

    /// Render the control block from frame `first` of a render call.
    /// `transport` is the transport at frame 0 of the render call.
    pub(super) fn render_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        first: usize,
        transport: &TransportInfo,
    ) {
        let frames = left.len();
        let settings = self.block_settings();
        self.update_voice_parts(&settings, frames);
        let arp = self.arp_settings();
        let lfos = LfoSettings::new(&self.effective, self.sample_rate);
        let mut now = [FrameValues::default(); CONTROL_FRAMES];
        let mut gains = [0.0; CONTROL_FRAMES];
        let mut sums = [(0.0, 0.0); CONTROL_FRAMES];
        // The voices render the slices between the notes of the arpeggiator.
        let mut rendered = 0;
        for frame in 0..frames {
            let time = transport.advanced((first + frame) as u32);
            if arp.mode != ArpMode::Off
                && let Some(event) = self.next_arp_event(&arp, &time)
            {
                self.render_voices(&settings, &now, rendered..frame, &mut sums);
                rendered = frame;
                self.play_arp_event(event);
            }
            self.lfo_values = lfos.next_values(&mut self.lfo1, &mut self.lfo2, &time);
            now[frame] = FrameValues {
                lfo1: self.lfo_values[0],
                lfo2: self.lfo_values[1],
                cutoff: self.cutoff.next_value(),
            };
            gains[frame] = self.volume.next_value();
        }
        self.render_voices(&settings, &now, rendered..frames, &mut sums);
        let output = left.iter_mut().zip(right.iter_mut());
        for ((l, r), ((sum_l, sum_r), gain)) in output.zip(sums.into_iter().zip(gains)) {
            *l = sum_l * gain;
            *r = sum_r * gain;
        }
        self.effects.process(&self.effective, left, right);
    }

    /// Add the voices for the frames `frames` of a control block to `sums`,
    /// one entry for each frame of the block. `now` has the shared values of
    /// each frame of the block.
    ///
    /// The voice loop is outside the frame loop: a voice keeps its state in
    /// the registers and the cache for a slice of [`Self::slice_frames`]
    /// frames. The sum of each frame adds the voices in the same order as a
    /// frame loop, so the result is the same to the bit.
    fn render_voices(
        &mut self,
        block: &BlockSettings,
        now: &[FrameValues; CONTROL_FRAMES],
        frames: std::ops::Range<usize>,
        sums: &mut [(f32, f32); CONTROL_FRAMES],
    ) {
        let kit_on = self.kit.is_on();
        let kit_supersaw =
            self.kit.modulates(index::OSC1_CTRL1) || self.kit.modulates(index::OSC1_CTRL2);
        let rate = self.sample_rate;
        let slice_frames = self.slice_frames;
        let Self {
            voices,
            effective,
            voice_values,
            expression,
            allocators,
            banks,
            insert_lines,
            ..
        } = self;
        let shared = VoiceShared {
            block,
            rate,
            kit_on,
            kit_supersaw,
            expression,
            table: Table::of(effective[index::TABLE], banks.banks[0].as_deref()),
            base_cutoff: effective[index::CUTOFF],
            line_length: insert_lines.length(),
        };
        for first in frames.clone().step_by(slice_frames) {
            let slice = first..(first + slice_frames).min(frames.end);
            let lines = insert_lines.voices();
            for ((n, voice), lines) in voices.iter_mut().enumerate().zip(lines) {
                if !voice.active {
                    continue;
                }
                // Without routes all voices use the values of the synth.
                let v = if kit_on {
                    &voice_values[n]
                } else {
                    &*effective
                };
                let mut fixed = VoiceFrame::new(voice, &shared, v);
                for frame in slice.clone() {
                    let (left, right) =
                        voice.next_frame(&shared, &mut fixed, &now[frame], frame, lines);
                    sums[frame].0 += left;
                    sums[frame].1 += right;
                    if voice.amp_env.is_idle() {
                        voice.active = false;
                        allocators[voice.layer].voice_ended(voice.slot);
                        break;
                    }
                }
            }
        }
    }
}
