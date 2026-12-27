//! The processing of an audio block in the engine.

use std::time::Instant;

use super::messages::{PadHits, Status};
use super::play::TakeoverWatch;
use super::reports::BlockReport;
use super::{CLOCK_CAPACITY, Engine, NANOS_PER_SECOND};
use crate::clip::TransportFrame;
use crate::graph::{BlockInput, MAX_BLOCK};
use crate::metronome::CountIn;
use crate::midi::{INPUT_CAPACITY, ScheduledMidi, input_frame, output_time};

/// A part of an engine block: the frames that the graph processes in one call.
struct Part {
    /// The first frame of the part in the engine block.
    offset: usize,
    frames: usize,
    /// The number of MIDI clock messages in the part.
    clock_count: usize,
    /// Tells if a scrub plays.
    scrubbing: bool,
    /// See [`BlockInput::grid`].
    grid: Option<f64>,
    /// See [`BlockInput::count_in`].
    count_in: Option<(f64, f64)>,
    /// See [`BlockInput::next_tempo`].
    next_tempo: Option<(f64, f64)>,
}

impl Engine {
    /// Fill one block of interleaved output samples.
    ///
    /// The engine first applies all commands in the queue. Then it processes
    /// the render graph, adds the metronome and the test tone, and sends the
    /// result through the output limiter and the monitor stage. Channel 1 gets the left side,
    /// channel 2 gets the right side and other channels are silent. A mono
    /// device gets the mean of both sides. The length of `output` must be a
    /// multiple of `channels`.
    pub fn process(&mut self, output: &mut [f32], channels: usize) {
        let now = self.clock.now();
        self.process_at(output, channels, now);
    }

    /// Fill one block like [`Engine::process`], with the time `now` of the MIDI
    /// clock in nanoseconds. Tests use this to place MIDI input exactly.
    pub fn process_at(&mut self, output: &mut [f32], channels: usize, now: u64) {
        let started = Instant::now();
        // The audio callback, the offline render and the tests all come here:
        // flush-to-zero is on for each thread that runs the graph.
        sounder_core::denormal::flush_denormals();
        if let Some(pool) = self.pool.as_deref().filter(|_| self.pool_on) {
            // The workers wake while this thread reads the commands and the
            // MIDI input: the first job of the block then finds them awake.
            pool.wake();
        }
        self.apply_commands();

        let channels = channels.max(1);
        let block_frames = output.len() / channels;
        let scheduled = self.schedule_midi_input(now, block_frames);

        let mut block = BlockReport {
            now,
            start_position: self.transport.position(),
            samples_per_tick: self.transport.samples_per_tick(),
            peak: 0.0,
        };
        let mut done = 0;
        // Tells if the window must show something new (see [`Engine::set_wake`]).
        let mut news = false;
        while done < block_frames {
            self.start_part();
            let part = self.play_part(now, done, block_frames);
            news |= self.mix_part(&part, scheduled, now);
            let output = &mut output[done * channels..(done + part.frames) * channels];
            block.peak = self.write_part(output, channels, block.peak);
            done += part.frames;
        }
        let (load, worker_load) = self.measure_load(started, block_frames);
        let changed = self.send_block(&block, load, worker_load);
        news |= self.send_changes();
        news |= self.send_meters(block_frames);
        // While the transport plays, the window draws at its play frame rate
        // and needs no wake. A full queue needs no wake either: it drops
        // only block and meter messages, and the next block sends new ones.
        // The session, scene and recording messages wait in the engine.
        if changed || (news && !self.status_playing) {
            self.wake.wake();
        }
    }

    /// Do the events before the first frame of a part.
    fn start_part(&mut self) {
        // A change of the source and a scene event end the graph block
        // before their frame: the next block starts with the event, so all
        // tracks get the source, the new tempo, the grid and the launches at the
        // right frame.
        self.end_silent_grid();
        if let Some(tick) = self.takeover(&mut TakeoverWatch::default()) {
            self.take_grid(tick);
        }
        if self.scene_due() {
            self.fire_scene();
        }
        self.queue_order();
    }

    /// Move the transport over the next part of the block: at most [`MAX_BLOCK`] frames, until
    /// the next event. Fill the transport, the times, the clock messages, the metronome and the
    /// test tone of its frames. `offset` is the first frame of the part in the block.
    fn play_part(&mut self, now: u64, offset: usize, block_frames: usize) -> Part {
        let next_tempo = self.next_tempo();
        let mut watch = TakeoverWatch::default();
        let grid = self.grid();
        let limit = (block_frames - offset).min(MAX_BLOCK);
        let count_in = self.count_in.as_ref().map(CountIn::ticks_left);
        let mut count = 0;
        let mut clock_count = 0;
        // A scrub plays the tracks but it is not a play: no loudness, no
        // resample recording and no MIDI clock start.
        let scrubbing = self.scrub_frames > 0;
        while count < limit {
            if count > 0 && (self.scene_due() || self.takeover(&mut watch).is_some()) {
                break;
            }
            let frame = count;
            count += 1;
            self.step_scrub();
            self.block_transports[frame] = TransportFrame {
                playing: self.transport.is_playing(),
                position: self.transport.position(),
                generation: self.transport.generation(),
                samples_per_tick: self.transport.samples_per_tick(),
                loop_start: self.transport.active_loop_start(),
                read_ahead: 0.0,
                tempo_generation: self.transport.tempo_generation(),
            };
            self.block_times[frame] =
                output_time(now, offset + frame, block_frames, self.sample_rate);
            let clock = &mut self.block_clock;
            let mut clock_frame = self.block_transports[frame];
            clock_frame.playing &= self.scrub_frames == 0;
            self.clock_out.frame(&clock_frame, |message| {
                // A full array drops the message: this needs a very short pulse.
                if clock_count < CLOCK_CAPACITY {
                    clock[clock_count] = (frame, message);
                    clock_count += 1;
                }
            });
            self.step_count_in();
            if let Some(beat) = self.transport.step()
                && self.scrub_frames == 0
            {
                self.metronome.on_beat(beat);
            }
            self.block_mono[frame] = self.next_tone() + self.metronome.next_sample();
        }
        Part {
            offset,
            frames: count,
            clock_count,
            scrubbing,
            grid,
            count_in,
            next_tempo,
        }
    }

    /// Move the count-in by one frame: play its click. At its end the transport starts.
    fn step_count_in(&mut self) {
        if let Some(count_in) = &mut self.count_in {
            let (beat, done) = count_in.step();
            if let Some(beat) = beat {
                self.metronome.click(beat);
            }
            if done {
                self.count_in = None;
                if std::mem::take(&mut self.count_in_grid) {
                    self.home = Some(self.transport.position());
                }
                self.transport.play();
            }
        }
    }

    /// Give the next sample of the test tone.
    fn next_tone(&mut self) -> f32 {
        let frequency = self.frequency.next_value();
        let volume = self.volume.next_value();
        // A silent test tone does not run its oscillator.
        if volume == 0.0 && !self.volume.is_smoothing() {
            0.0
        } else {
            self.oscillator.next_sample(frequency) * volume
        }
    }

    /// Process a part in the graph and give its signal to the loudness meter and the resample
    /// recording. Tell if the window must show something new.
    fn mix_part(&mut self, part: &Part, scheduled: usize, now: u64) -> bool {
        let mut news = false;
        let (audio_in, audio_channels) = self.input.read(part.frames);
        let input = BlockInput {
            audio_in,
            audio_channels,
            transports: &self.block_transports[..part.frames],
            times: &self.block_times[..part.frames],
            grid: part.grid,
            bar_origin: self.transport.bar_origin(),
            signature: self.transport.signature(),
            midi_in: &self.scheduled[..scheduled],
            clock: &self.block_clock[..part.clock_count],
            clock_ports: self.clock_out.ports(),
            frame_offset: part.offset,
            count_in: part.count_in,
            next_tempo: part.next_tempo,
        };
        self.graph.process_block(
            &input,
            &mut self.block_mix[..part.frames],
            &mut self.midi_output,
            self.pool.as_deref().filter(|_| self.pool_on),
        );
        let ahead = part.offset + self.graph.latency() as usize;
        let time = now + (ahead as f64 * NANOS_PER_SECOND / self.sample_rate) as u64;
        let status = &mut self.status;
        self.graph.take_pad_hits(|track, pads| {
            news = true;
            let _ = status.push(Status::PadHits(track, PadHits { pads, time }));
        });
        let playing = self.block_transports[0].playing && !part.scrubbing;
        if playing {
            if !self.was_playing {
                self.master_loudness.reset();
            }
            self.master_loudness
                .process_block(&self.block_mix[..part.frames]);
        }
        self.was_playing = playing;
        if self
            .resampler
            .write(&self.graph, &self.block_mix[..part.frames], playing)
        {
            let position = self.block_transports[0].position;
            let _ = self.status.push(Status::ResampleStarted(position));
            self.wake.wake();
        }
        let status = &mut self.status;
        let mut recorded = false;
        self.graph.take_recorded(|track, event| {
            recorded = true;
            let _ = status.push(Status::Recorded(track, event));
        });
        if recorded {
            self.wake.wake();
        }
        news
    }

    /// Write the mix of a part with the metronome, the test tone and the preview through the
    /// limiter and the monitor stage into `output`. Give the peak of the master from `peak` on.
    fn write_part(&mut self, output: &mut [f32], channels: usize, mut peak: f32) -> f32 {
        let count = output.len() / channels;
        let frames = output.chunks_exact_mut(channels);
        // With 4 or more channels the cue output takes the preview.
        let cue = self.cue.filter(|_| channels >= 4);
        for ((frame, &(mix_left, mix_right)), &mono) in frames
            .zip(&self.block_mix[..count])
            .zip(&self.block_mono[..count])
        {
            let (preview_left, preview_right) = self.preview.next_frame();
            let (to_master, to_cue) = match cue {
                Some(gain) => ((0.0, 0.0), (preview_left * gain, preview_right * gain)),
                None => ((preview_left, preview_right), (0.0, 0.0)),
            };
            let mix_left = mix_left + mono + to_master.0;
            let mix_right = mix_right + mono + to_master.1;
            let (left, right) = if self.limiter_enabled {
                self.limiter.process(mix_left, mix_right)
            } else {
                (mix_left, mix_right)
            };
            // The meters show the master, not what the person hears.
            peak = peak.max(left.abs()).max(right.abs());
            let (left, right) = self.monitor.next_frame((left, right), to_master);
            write_frame(frame, left, right);
            if let [_, _, cue_left, cue_right, ..] = frame {
                *cue_left = to_cue.0.clamp(-1.0, 1.0);
                *cue_right = to_cue.1.clamp(-1.0, 1.0);
            }
            for &sample in frame.iter().take(4) {
                self.monitor.note_peak(sample);
            }
        }
        peak
    }

    /// Move the MIDI input messages up to `now` from the queue into the block
    /// schedule. Give the number of scheduled messages. A message that does not
    /// fit waits for the next block.
    fn schedule_midi_input(&mut self, now: u64, frames: usize) -> usize {
        let mut count = 0;
        while count < INPUT_CAPACITY {
            let Ok(input) = self.midi_input.peek().copied() else {
                break;
            };
            if input.time > now {
                break;
            }
            let _ = self.midi_input.pop();
            let frame = input_frame(input.time, now, frames, self.sample_rate);
            // Keep the time order also for messages out of order.
            let frame = if count > 0 {
                frame.max(self.scheduled[count - 1].frame)
            } else {
                frame
            };
            self.scheduled[count] = ScheduledMidi {
                frame,
                message: input.message,
                port: input.port,
            };
            count += 1;
        }
        count
    }
}

/// Write the stereo signal into one frame of the device.
pub(super) fn write_frame(frame: &mut [f32], left: f32, right: f32) {
    match frame {
        [mono] => *mono = 0.5 * (left + right),
        [first, second, rest @ ..] => {
            *first = left;
            *second = right;
            rest.fill(0.0);
        }
        [] => {}
    }
}
