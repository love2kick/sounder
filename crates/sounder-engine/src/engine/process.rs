//! The processing of an audio block in the engine.

use std::time::Instant;

use super::messages::{BlockStatus, DeviceStatus, InstrumentStatus, PadHits, Status};
use super::play::TakeoverWatch;
use super::{CLOCK_CAPACITY, Engine, NANOS_PER_SECOND};
use crate::clip::TransportFrame;
use crate::devices::DeviceMeter;
use crate::graph::{BlockInput, InstrumentMeter, MAX_BLOCK};
use crate::metronome::CountIn;
use crate::midi::{INPUT_CAPACITY, ScheduledMidi, input_frame, output_time};
use crate::workers::WorkerPool;

/// The peak level over which a meter, a device or an instrument wakes the
/// window while the transport stops (about -100 dB).
const WAKE_LEVEL: f32 = 1e-5;

impl Engine {
    /// Turn the worker pool on or off from the load of the last block (the
    /// time of the audio thread and the workers as a part of the block). The
    /// pool turns on over [`POOL_ON_LOAD`] and off under [`POOL_OFF_LOAD`].
    pub(super) fn choose_pool(&mut self, load: f32) {
        let (on, off) = self.pool_marks;
        if self.pool_on && load < off {
            self.pool_on = false;
        } else if !self.pool_on && load > on {
            self.pool_on = true;
        }
    }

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

        let start_position = self.transport.position();
        let samples_per_tick = self.transport.samples_per_tick();
        let mut peak = 0.0_f32;
        let mut done = 0;
        // Tells if the window must show something new (see [`Engine::set_wake`]).
        let mut news = false;
        while done < block_frames {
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
            let next_tempo = self.next_tempo();
            let mut watch = TakeoverWatch::default();
            let grid = self.grid();
            let limit = (block_frames - done).min(MAX_BLOCK);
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
                    output_time(now, done + frame, block_frames, self.sample_rate);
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
                if let Some(beat) = self.transport.step()
                    && self.scrub_frames == 0
                {
                    self.metronome.on_beat(beat);
                }
                let frequency = self.frequency.next_value();
                let volume = self.volume.next_value();
                // A silent test tone does not run its oscillator.
                let tone = if volume == 0.0 && !self.volume.is_smoothing() {
                    0.0
                } else {
                    self.oscillator.next_sample(frequency) * volume
                };
                self.block_mono[frame] = tone + self.metronome.next_sample();
            }
            let (audio_in, audio_channels) = self.input.read(count);
            let input = BlockInput {
                audio_in,
                audio_channels,
                transports: &self.block_transports[..count],
                times: &self.block_times[..count],
                grid,
                bar_origin: self.transport.bar_origin(),
                signature: self.transport.signature(),
                midi_in: &self.scheduled[..scheduled],
                clock: &self.block_clock[..clock_count],
                clock_ports: self.clock_out.ports(),
                frame_offset: done,
                count_in,
                next_tempo,
            };
            self.graph.process_block(
                &input,
                &mut self.block_mix[..count],
                &mut self.midi_output,
                self.pool.as_deref().filter(|_| self.pool_on),
            );
            let ahead = done + self.graph.latency() as usize;
            let time = now + (ahead as f64 * NANOS_PER_SECOND / self.sample_rate) as u64;
            let status = &mut self.status;
            self.graph.take_pad_hits(|track, pads| {
                news = true;
                let _ = status.push(Status::PadHits(track, PadHits { pads, time }));
            });
            let playing = self.block_transports[0].playing && !scrubbing;
            if playing {
                if !self.was_playing {
                    self.master_loudness.reset();
                }
                self.master_loudness.process_block(&self.block_mix[..count]);
            }
            self.was_playing = playing;
            if self
                .resampler
                .write(&self.graph, &self.block_mix[..count], playing)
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

            let frames =
                output[done * channels..(done + count) * channels].chunks_exact_mut(channels);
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
            done += count;
        }
        let frames = block_frames;
        let block_nanos = block_frames as f64 * NANOS_PER_SECOND / self.sample_rate;
        let load = if block_nanos > 0.0 {
            (started.elapsed().as_nanos() as f64 / block_nanos) as f32
        } else {
            0.0
        };
        let pool = self.pool.as_deref().filter(|_| self.pool_on);
        if let Some(pool) = pool {
            // No job comes before the next block: the idle workers park now
            // instead of spinning, so they cost no CPU between the blocks.
            pool.rest();
        }
        let worker_load = match pool {
            Some(pool) if pool.workers() > 0 && block_nanos > 0.0 => {
                (pool.take_busy_nanos() as f64 / (block_nanos * pool.workers() as f64)) as f32
            }
            _ => 0.0,
        };
        if self.pool.is_some() && block_nanos > 0.0 {
            // The work of all threads as a part of the block decides the next
            // block. The wait of this thread for the workers is not work.
            let waited = pool.map_or(0, WorkerPool::take_wait_nanos) as f64 / block_nanos;
            let workers = pool.map_or(0, WorkerPool::workers) as f32;
            self.choose_pool(load - waited as f32 + worker_load * workers);
        }

        let block_playing = self.transport.is_playing() && self.scrub_frames == 0;
        // While the transport stops, the window draws no frame of its own: a
        // status that the window must show wakes it.
        let changed = block_playing != self.status_playing;
        self.status_playing = block_playing;
        // A full queue means the UI thread is slow. Drop the message. The next block sends a new one.
        let _ = self.status.push(Status::Block(BlockStatus {
            peak,
            playing: block_playing,
            position: self.transport.position(),
            source: self.graph.source(),
            song_position: self.home.unwrap_or(self.transport.position()),
            limiter_gain: self.limiter.gain(),
            start_position,
            time: now,
            samples_per_tick,
            load,
            worker_load,
            count_in: self.count_in.as_ref().map_or(0, CountIn::beats_left),
            input: self.input.stats(),
            resample_dropped: self.resampler.dropped(),
        }));

        if self.tempo_news {
            let (tempo, signature) = (self.transport.tempo(), self.transport.signature());
            let sent = self.status.push(Status::Transport(tempo, signature));
            self.tempo_news = sent.is_err();
            news = true;
        }
        let status = &mut self.status;
        self.graph.report_session(|track, lane| {
            news = true;
            status.push(Status::Session(track, lane)).is_ok()
        });
        self.scenes.report_change(self.graph.scenes(), |scene| {
            news = true;
            status.push(Status::Scene(scene)).is_ok()
        });
        self.graph.take_recordings(|track, finished| {
            news = true;
            status
                .push(Status::RecordingFinished(track, finished))
                .is_ok()
        });

        self.frames_since_meters += frames;
        if self.frames_since_meters >= self.meter_interval {
            let interval_nanos =
                self.frames_since_meters as f64 * NANOS_PER_SECOND / self.sample_rate;
            self.frames_since_meters = 0;
            let is_tracing = self.is_tracing();
            let status = &mut self.status;
            self.graph.take_meters(|target, levels| {
                news |= levels.peak[0].max(levels.peak[1]) > WAKE_LEVEL;
                let _ = status.push(Status::Meter(target, levels));
            });
            let _ = status.push(Status::Monitor(self.monitor.take_status()));
            if self.was_playing {
                let _ = status.push(Status::MasterLoudness(self.master_loudness.loudness()));
            }
            let load = |nanos: u64| (nanos as f64 / interval_nanos) as f32;
            self.graph.take_loads(|track, nanos| {
                let _ = status.push(Status::TrackLoad(track, load(nanos)));
            });
            self.graph.take_device_meters(|device, meter: DeviceMeter| {
                news |= meter.peak > WAKE_LEVEL || meter.reduction < -0.1;
                let _ = status.push(Status::Device(
                    device,
                    DeviceStatus {
                        peak: meter.peak,
                        reduction: meter.reduction,
                        load: load(meter.nanos),
                        display: meter.display,
                        loudness: meter.loudness,
                    },
                ));
            });
            if is_tracing {
                self.graph.take_traces(|device, point| {
                    let _ = status.push(Status::Trace(device, point));
                });
                self.graph.take_midi_traces(|device, point| {
                    let _ = status.push(Status::MidiTrace(device, point));
                });
            }
            self.graph
                .take_instrument_meters(|track, meter: InstrumentMeter| {
                    news |= meter.notes || meter.voices > 0 || meter.peak > WAKE_LEVEL;
                    let _ = status.push(Status::Instrument(
                        track,
                        InstrumentStatus {
                            peak: meter.peak,
                            voices: meter.voices,
                            notes: meter.notes,
                            load: load(meter.nanos),
                            display: meter.display,
                            held: meter.held,
                            started: meter.started,
                        },
                    ));
                });
        }
        // While the transport plays, the window draws at its play frame rate
        // and needs no wake. A full queue needs no wake either: it drops
        // only block and meter messages, and the next block sends new ones.
        // The session, scene and recording messages wait in the engine.
        if changed || (news && !block_playing) {
            self.wake.wake();
        }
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
