//! The launches of the lines of the grid: requests, the order and the recordings of a line.

use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_model::{Quantization, TrackId};

use super::Engine;
use crate::graph::MAX_BLOCK;
use crate::metronome::CountIn;
use crate::scenes::{AT_START, OrderStep, SceneEvent, SceneNode, next_line};
use crate::session::{FULL_VELOCITY, RecordSpan, Source, next_step};

impl Engine {
    /// Queue a scene launch at the next grid step, or at once if the transport
    /// was stopped. The tracks show the queued slots until the launch. `pause`
    /// lets a scene without a clip start the transport.
    pub(super) fn request_scene(&mut self, scene: usize, velocity: u8, pause: bool) {
        let playing = self.transport.is_playing();
        if scene >= self.graph.scenes().len()
            || !(playing || pause || self.graph.scene_starts(scene))
        {
            return;
        }
        if self.count_in.is_some() {
            // The scene starts with the play after the count-in.
            self.graph.launch_scene(scene, None, 0, velocity);
            self.scenes.request(scene, AT_START, 0, velocity);
            return;
        }
        self.start_transport();
        let position = self.transport.position();
        let tick = if playing {
            next_step(position, self.grid(), self.transport.bar_origin())
        } else {
            position
        };
        let generation = self.transport.generation();
        self.graph
            .launch_scene(scene, Some(tick), generation, velocity);
        self.scenes.request(scene, tick, generation, velocity);
    }

    /// Play the lines in order from `line` on, or from the line that plays
    /// (`None`). See [`Command::PlayLines`](super::Command::PlayLines).
    pub(super) fn play_lines(&mut self, line: Option<usize>) {
        if let Some(line) = line {
            let Some(first) = next_line(self.graph.scenes(), line) else {
                return;
            };
            self.record_launch = false;
            self.request_scene(first, FULL_VELOCITY, true);
        }
        let position = self.transport.position();
        self.scenes.start_order(self.graph.scenes(), position);
    }

    /// Give the tracks the next step of the order mode shortly before its tick.
    /// They read ahead by the latency, so they must know it before that time.
    pub(super) fn queue_order(&mut self) {
        self.graph.set_in_order(self.scenes.in_order());
        if !(self.scenes.in_order() && self.transport.is_playing()) {
            return;
        }
        let ahead = self.transport.position() + self.latency_ticks();
        let lead = (MAX_BLOCK + 1) as f64 / self.transport.samples_per_tick();
        let nodes = self.graph.scenes();
        let Some((tick, step)) = self.scenes.order_step(nodes, ahead, ahead + lead) else {
            return;
        };
        let generation = self.transport.generation();
        match step {
            OrderStep::Repeat(scene) => self.graph.repeat_scene(scene, tick, generation),
            OrderStep::Line(scene) => {
                self.graph
                    .launch_scene(scene, Some(tick), generation, FULL_VELOCITY);
                self.scenes.queue_line(scene, tick, generation);
            }
            OrderStep::End => self.graph.stop_clips_at(tick, generation),
        }
    }

    /// The tempo and the time signature that a scene sets. In the order mode, a
    /// scene without its own values has those of the song start.
    fn line_time(&self, node: &SceneNode) -> (Option<f64>, Option<TimeSignature>) {
        if !self.scenes.in_order() {
            return (node.tempo, node.signature);
        }
        let (tempo, signature) = self.transport.song_start();
        (
            node.tempo.or(Some(tempo)),
            node.signature.or(Some(signature)),
        )
    }

    /// Give the tick of the next tempo change that this moment knows, and the
    /// samples of one tick after it: a line that waits, or the tempo map.
    pub(super) fn next_tempo(&self) -> Option<(f64, f64)> {
        let (tick, tempo) = match self.scenes.waiting_launch() {
            Some((scene, tick, generation)) if self.graph.source() == Source::Grid => {
                let node = self.graph.scenes().get(scene)?;
                let valid = generation == self.transport.generation() && tick != AT_START;
                (tick, self.line_time(node).0.filter(|_| valid)?)
            }
            _ => self.transport.next_tempo()?,
        };
        let samples_per_tick = 60.0 / tempo * self.sample_rate / f64::from(TICKS_PER_QUARTER);
        Some((tick, samples_per_tick))
    }

    /// Launch the line `scene` and record its cell of `track` (see
    /// [`Command::RecordLine`](super::Command::RecordLine)).
    pub(super) fn record_line(
        &mut self,
        track: TrackId,
        scene: usize,
        span: RecordSpan,
        line: f64,
        count_in: u32,
    ) {
        let Some(node) = self.graph.scenes().get(scene).copied() else {
            return;
        };
        self.scenes.drop_order();
        let playing = self.transport.is_playing() && self.scrub_frames == 0;
        if playing && let Some(start) = self.graph.line_start(scene, track, line) {
            (self.graph).record_span(track, scene, span, Some((line, start)));
            return;
        }
        self.graph.record_span(track, scene, span, None);
        self.record_launch = true;
        if playing {
            let bar = Quantization::Bar.ticks(self.transport.signature());
            let step = self.grid().into_iter().chain(bar).reduce(f64::max);
            let tick = next_step(self.transport.position(), step, self.transport.bar_origin());
            let generation = self.transport.generation();
            self.graph
                .launch_scene(scene, Some(tick), generation, FULL_VELOCITY);
            self.scenes.request(scene, tick, generation, FULL_VELOCITY);
            return;
        }
        self.end_scrub();
        self.graph.launch_scene(scene, None, 0, FULL_VELOCITY);
        self.scenes.request(scene, AT_START, 0, FULL_VELOCITY);
        if self.count_in.is_none() && count_in > 0 {
            // The count-in has the tempo of the line, which plays after it.
            let signature = node.signature.unwrap_or(self.transport.signature());
            let tempo = node.tempo.unwrap_or(self.transport.tempo());
            let samples_per_tick = 60.0 / tempo * self.sample_rate / f64::from(TICKS_PER_QUARTER);
            self.count_in = Some(CountIn::new(count_in, signature, samples_per_tick));
        }
        if self.count_in.is_some() {
            self.count_in_grid |= !self.recording;
        } else {
            self.start_transport();
        }
    }

    /// Cancel the launch of a line that only [`Command::RecordLine`](super::Command::RecordLine) asked for,
    /// after the user cancelled its recording. `waited` tells if a recording
    /// waited before the command.
    pub(super) fn drop_line_request(&mut self, waited: bool) {
        if waited && self.record_launch && !self.graph.waits_record() {
            self.record_launch = false;
            if self.scenes.cancel_launch() {
                self.graph.cancel_waiting(None);
            }
        }
    }

    /// Tell if a scene event is due at the current transport position.
    pub(super) fn scene_due(&mut self) -> bool {
        self.transport.is_playing()
            && !self.scenes.is_idle()
            && self.scenes.is_due(
                self.transport.position(),
                self.transport.generation(),
                (self.grid(), self.transport.bar_origin()),
            )
    }

    /// Act on the scene event that is due: set the tempo and the time
    /// signature of the scene, launch its slots and start its follow time.
    pub(super) fn fire_scene(&mut self) {
        let Some(event) = self.scenes.take_event(self.graph.scenes()) else {
            return;
        };
        if self.graph.source() == Source::Arrangement && !self.recording {
            self.take_grid(self.transport.position());
        }
        match event {
            SceneEvent::Launch {
                scene,
                tick,
                velocity,
                queued,
            } => {
                let Some(node) = self.graph.scenes().get(scene).copied() else {
                    return;
                };
                let tick = if tick == AT_START {
                    self.transport.position()
                } else {
                    tick
                };
                // During an arrangement recording the other tracks play the
                // song, and the recording writes no tempo: it stays.
                let (tempo, signature) = self.line_time(&node);
                if self.graph.source() == Source::Grid
                    && self.transport.set_line(tempo, signature, tick)
                {
                    self.tempo_news = true;
                }
                let generation = self.transport.generation();
                if queued {
                    self.graph.confirm_scene(scene, tick, generation, velocity);
                } else {
                    self.graph
                        .launch_scene(scene, Some(tick), generation, velocity);
                }
                let follow_time = node.follow.map(|follow| {
                    if follow.linked {
                        self.graph
                            .scene_length(scene, self.transport.samples_per_tick())
                    } else {
                        follow.time
                    }
                });
                self.scenes.started(scene, tick, follow_time);
            }
            SceneEvent::Stop { tick } => {
                self.graph.stop_clips_at(tick, self.transport.generation());
                self.scenes.clear();
            }
        }
    }
}
