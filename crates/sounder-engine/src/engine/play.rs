//! Start, stop, jumps, scrub, and the change between the arrangement and the grid.

use super::Engine;
use crate::clip::TransportFrame;
use crate::metronome::CountIn;
use crate::session::{GRID_EPSILON, Source};

/// The time that a scrub plays after each pointer move, in seconds.
const SCRUB_SECONDS: f64 = 0.12;

impl Engine {
    /// Start the transport. The arrangement plays, but a recording that runs goes on.
    pub(super) fn play(&mut self) {
        self.scrub_frames = 0;
        let records = self.recording && self.transport.is_playing();
        if self.graph.is_off_arrangement() && !records {
            self.back_to_arrangement();
        }
        self.transport.play();
    }

    /// Stop the transport, the count-in or the scrub.
    pub(super) fn stop(&mut self) {
        if self.count_in.take().is_some() {
            // The launches and recordings that wait for the play do not start.
            self.count_in_grid = false;
            self.graph.cancel_waiting(None);
        }
        if self.scrub_frames > 0 {
            self.end_scrub();
        } else if self.transport.is_playing() {
            self.halt();
        } else {
            self.transport.stop();
        }
        self.scenes.clear();
    }

    /// Count `bars` bars, then start the transport. See [`Command::CountIn`](super::Command::CountIn).
    pub(super) fn start_count_in(&mut self, bars: u32) {
        self.end_scrub();
        if bars == 0 {
            self.transport.play();
        } else if !self.transport.is_playing() {
            let signature = self.transport.signature();
            let samples_per_tick = self.transport.samples_per_tick();
            self.count_in = Some(CountIn::new(bars, signature, samples_per_tick));
        }
    }

    /// Play the audio at `ticks` for a short time. See [`Command::Scrub`](super::Command::Scrub).
    pub(super) fn scrub(&mut self, ticks: f64) {
        if self.count_in.is_some() {
            return;
        }
        let ticks = ticks.max(0.0);
        if self.transport.is_playing() && self.scrub_frames == 0 {
            self.locate(ticks);
            return;
        }
        if self.graph.source() == Source::Grid {
            // The ruler plays the arrangement.
            self.back_to_arrangement();
        }
        let window = (SCRUB_SECONDS * self.sample_rate) as usize;
        // A pointer near the sound lets it play on without a jump: a jump
        // only when the pointer is further away than one scrub window.
        let near = window as f64 / self.transport.samples_per_tick();
        if !self.transport.is_playing() || (ticks - self.transport.position()).abs() > near {
            self.transport.locate(ticks);
        }
        self.scrub_frames = window.max(1);
        self.transport.play();
    }

    /// Stop the transport if a scrub plays.
    pub(super) fn end_scrub(&mut self) {
        if self.scrub_frames > 0 {
            self.scrub_frames = 0;
            self.transport.stop();
        }
    }

    /// Count one frame of a scrub. The last frame stops the transport.
    pub(super) fn step_scrub(&mut self) {
        if self.scrub_frames > 0 {
            self.scrub_frames -= 1;
            if self.scrub_frames == 0 {
                self.transport.stop();
            }
        }
    }

    /// Go to a position. While the grid plays, only the song position moves:
    /// the clips are not at a place of the timeline. An arrangement recording
    /// of the grid writes at the play position, so nothing moves.
    pub(super) fn locate(&mut self, ticks: f64) {
        let grid = self.graph.source() == Source::Grid && self.transport.is_playing();
        if !grid {
            self.transport.locate(ticks);
        } else if let Some(home) = &mut self.home {
            *home = ticks.max(0.0);
        }
    }

    /// Give the tick where a waiting launch, slot recording or stop of all
    /// clips gives the tracks to the grid, if it is due at the current frame.
    ///
    /// The lanes read ahead by the latency and each waits for its own launch
    /// grid. This check uses their numbers (the frame of the read-ahead at
    /// the start of the graph block), so it finds the frame where the first lane fires.
    pub(super) fn takeover(&self, watch: &mut TakeoverWatch) -> Option<f64> {
        if self.graph.source() == Source::Grid
            || self.recording
            || self.scrub_frames > 0
            || !self.transport.is_playing()
        {
            return None;
        }
        let read_ahead = *watch.read_ahead.get_or_insert_with(|| self.latency_ticks());
        let position = self.transport.position() + read_ahead;
        let generation = self.transport.generation();
        if watch.generation != Some(generation) {
            watch.generation = Some(generation);
            let frame = TransportFrame {
                playing: true,
                position,
                generation,
                samples_per_tick: self.transport.samples_per_tick(),
                loop_start: None,
                read_ahead,
                tempo_generation: self.transport.tempo_generation(),
            };
            let grid = (self.grid(), self.transport.bar_origin());
            let signature = self.transport.signature();
            watch.tick = self.graph.takeover_tick(&frame, grid, signature);
        }
        watch.tick.filter(|tick| position + GRID_EPSILON >= *tick)
    }

    /// The read-ahead of the clip players in ticks: the latency of the graph.
    pub(super) fn latency_ticks(&self) -> f64 {
        f64::from(self.graph.latency()) / self.transport.samples_per_tick()
    }

    /// Give all tracks to the grid before the current frame. `tick` is the
    /// launch tick: the song waits there.
    pub(super) fn take_grid(&mut self, tick: f64) {
        self.home.get_or_insert(tick);
        self.graph.set_source(Source::Grid);
        self.tempo_news |= self.transport.has_changes();
        self.transport.leave_song();
    }

    /// Stop the grid and give all tracks back to the arrangement, at the song position.
    pub(super) fn back_to_arrangement(&mut self) {
        let grid = self.graph.source() == Source::Grid;
        self.graph.set_source(Source::Arrangement);
        let home = self.home.take();
        if grid {
            self.transport.follow_song(home);
            self.tempo_news = true;
        }
        self.scenes.clear();
    }

    /// Stop the transport that plays: end the slot recordings and the session
    /// clips. A play of the grid goes back to the song position.
    fn halt(&mut self) {
        let position = self.transport.position() + self.latency_ticks();
        self.graph.halt_session(position);
        self.transport.stop();
        if let Some(home) = self.home.take() {
            self.transport.locate(home);
        }
        self.scenes.clear();
    }

    /// Stop the transport when the grid has nothing to play: no clip plays or
    /// fades out, and no launch, recording or follow action waits. The tails of
    /// the instruments and the effects go on. The next launch starts at once.
    pub(super) fn end_silent_grid(&mut self) {
        if self.graph.source() == Source::Grid
            && self.transport.is_playing()
            && !self.recording
            && self.count_in.is_none()
            && self.scenes.is_idle()
            && !self.graph.grid_works()
        {
            self.halt();
        }
    }

    /// Note that an arrangement recording starts or ends. A recording from
    /// stop plays the arrangement. A recording of a grid that plays writes at
    /// the play position: this is the song position from now on.
    pub(super) fn set_recording(&mut self, on: bool) {
        self.recording = on;
        if !on {
            // The song waits at the end of the recording while the grid plays on.
            if self.transport.is_playing() && self.graph.source() == Source::Grid {
                self.home = Some(self.transport.position());
            }
        } else if self.transport.is_playing() {
            self.home = None;
        } else if self.graph.source() == Source::Grid {
            self.back_to_arrangement();
        }
    }

    /// Start the transport if it is stopped. Give `true` if it was stopped:
    /// then a launch acts at once, not at the next grid step.
    pub(super) fn start_transport(&mut self) -> bool {
        let stopped = !self.transport.is_playing();
        if stopped {
            if !self.recording {
                self.home = Some(self.transport.position());
            }
            self.transport.play();
        }
        stopped
    }
}

/// The search for the frame where the grid takes the tracks, in one graph block.
#[derive(Debug, Default)]
pub(super) struct TakeoverWatch {
    /// The read-ahead of the lanes in this graph block, in ticks.
    read_ahead: Option<f64>,
    /// The transport generation of `tick`.
    generation: Option<u64>,
    /// The first tick where a lane takes the grid, or `None`.
    tick: Option<f64>,
}
