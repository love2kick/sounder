//! The render of Supernova: the voices of a control block, and a block without a voice.

use sounder_dsp::TransportInfo;
use sounder_dsp::lfo::{self, LfoShape};
use sounder_dsp::silence::process_or_skip;

use super::voice::{BlockSettings, FrameValues, VoiceFrame, VoiceShared};
use super::{CONTROL_FRAMES, SupernovaEngine};
use crate::table::Table;
use crate::{INSERTS, index};

impl SupernovaEngine {
    /// Render the frames from `first` of a control block without a voice, with
    /// the same result as the voice path: the LFOs, the ramps and the effects
    /// run on. `transport` is the transport at frame 0 of the render call.
    pub(super) fn render_idle(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        first: usize,
        transport: &TransportInfo,
    ) {
        let v = &self.effective;
        let rate = self.sample_rate;
        let frames = left.len();
        if self.arp_on() {
            self.arp.restart();
        }
        // Without a voice nothing reads the LFO values before the last frame:
        // the phases move on without the slow wave functions.
        let last = (first + frames - 1) as u32;
        let time = transport.advanced(last);
        let shape1 = LfoShape::from_step(v[index::LFO1_SHAPE]);
        let sync1 = lfo::sync_beats(v[index::LFO1_SYNC]);
        let sync2 = lfo::sync_beats(v[index::LFO2_SYNC]);
        let (rate1, rate2) = (v[index::LFO1_RATE], v[index::LFO2_RATE]);
        let skipped = first as u32..last;
        self.lfo1
            .skip(skipped.clone(), rate1, sync1, transport, rate);
        self.lfo2.skip(skipped, rate2, sync2, transport, rate);
        self.lfo_values = [
            self.lfo1.next_value(shape1, rate1, sync1, &time, rate),
            self.lfo2
                .next_value(LfoShape::Sine, rate2, sync2, &time, rate),
        ];
        self.cutoff.skip(frames);
        self.volume.skip(frames);
        left.fill(0.0);
        right.fill(0.0);
        if v[index::CHORUS_MIX] > 0.0 {
            process_or_skip(&mut self.chorus, left, right);
        }
        if v[index::DELAY_MIX] > 0.0 {
            process_or_skip(&mut self.delay, left, right);
        }
    }

    /// Add the voices for the frames `frames` of a control block to `sums`,
    /// one entry for each frame of the block. `now` has the shared values of
    /// each frame of the block.
    ///
    /// The voice loop is outside the frame loop: a voice keeps its state in
    /// the registers and the cache for a slice of [`Self::slice_frames`]
    /// frames. The sum of each frame adds the voices in the same order as a
    /// frame loop, so the result is the same to the bit.
    pub(super) fn render_voices(
        &mut self,
        block: &BlockSettings,
        now: &[FrameValues; CONTROL_FRAMES],
        frames: std::ops::Range<usize>,
        sums: &mut [(f32, f32); CONTROL_FRAMES],
    ) {
        let kit_on = self.kit.is_on();
        let kit_supersaw =
            self.kit.modulates(index::OSC1_CTRL1) || self.kit.modulates(index::OSC1_CTRL2);
        let length = self.line_length;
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
        };
        for first in frames.clone().step_by(slice_frames) {
            let slice = first..(first + slice_frames).min(frames.end);
            for ((n, voice), lines) in voices
                .iter_mut()
                .enumerate()
                .zip(insert_lines.chunks_mut(INSERTS * length))
            {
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
                        voice.next_frame(&shared, &mut fixed, v, &now[frame], frame, lines, length);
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
