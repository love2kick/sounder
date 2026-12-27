//! The statuses that the engine sends to the UI thread at the end of a block.

use super::messages::{BlockStatus, DeviceStatus, InstrumentStatus, Status};
use super::{Engine, NANOS_PER_SECOND};
use crate::devices::DeviceMeter;
use crate::graph::InstrumentMeter;
use crate::metronome::CountIn;

/// The peak level over which a meter, a device or an instrument wakes the
/// window while the transport stops (about -100 dB).
const WAKE_LEVEL: f32 = 1e-5;

/// The values of an engine block for its status.
pub(super) struct BlockReport {
    /// The time of the block in nanoseconds of the MIDI clock.
    pub(super) now: u64,
    /// The song position at the start of the block, in ticks.
    pub(super) start_position: f64,
    /// The samples of one tick at the start of the block.
    pub(super) samples_per_tick: f64,
    /// The highest sample of the master in the block.
    pub(super) peak: f32,
}

impl Engine {
    /// Send the status of the block. Tell if the play state changed.
    pub(super) fn send_block(&mut self, block: &BlockReport, load: f32, worker_load: f32) -> bool {
        let block_playing = self.transport.is_playing() && self.scrub_frames == 0;
        // While the transport stops, the window draws no frame of its own: a
        // status that the window must show wakes it.
        let changed = block_playing != self.status_playing;
        self.status_playing = block_playing;
        // A full queue means the UI thread is slow. Drop the message. The next block sends a new one.
        let _ = self.status.push(Status::Block(BlockStatus {
            peak: block.peak,
            playing: block_playing,
            position: self.transport.position(),
            source: self.graph.source(),
            song_position: self.home.unwrap_or(self.transport.position()),
            limiter_gain: self.limiter.gain(),
            start_position: block.start_position,
            time: block.now,
            samples_per_tick: block.samples_per_tick,
            load,
            worker_load,
            count_in: self.count_in.as_ref().map_or(0, CountIn::beats_left),
            input: self.input.stats(),
            resample_dropped: self.resampler.dropped(),
        }));
        changed
    }

    /// Send the changes of the tempo, the session, the scenes and the recordings. Tell if there
    /// is one.
    pub(super) fn send_changes(&mut self) -> bool {
        let mut news = false;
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
        news
    }

    /// Count `frames` frames. At the end of a meter interval, send the meters, the loads and the
    /// traces. Tell if the window must show one of them.
    pub(super) fn send_meters(&mut self, frames: usize) -> bool {
        self.frames_since_meters += frames;
        if self.frames_since_meters < self.meter_interval {
            return false;
        }
        let mut news = false;
        let interval_nanos = self.frames_since_meters as f64 * NANOS_PER_SECOND / self.sample_rate;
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
        news
    }
}
