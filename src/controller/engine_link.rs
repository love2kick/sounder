//! The commands to an engine that is too slow to take them.
//!
//! The command queue has room for 1024 commands, and the engine empties it at
//! the start of each block. It fills only if the engine stops for a long time.
//! Then the commands of the transport (Play, Stop, Locate, the count-in, the
//! way back to the arrangement) wait
//! here in their order, and [`Controller::tick`] sends them again. They also
//! wait while the output starts again. The other commands change values that
//! the project has too: when the queue has room again, the engine gets all of
//! them from the project.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use sounder_engine::{Command, EngineHandle, TrackId};

use super::{Controller, NoticeKind};

/// The time after which a Play that the engine did not confirm shows as waiting.
const PLAY_WAIT: Duration = Duration::from_millis(300);

/// The time between two tries to send the waiting commands.
const SEND_INTERVAL: Duration = Duration::from_millis(10);

/// The largest number of waiting commands. More clicks than this drop the
/// oldest command.
const MAX_WAITING: usize = 64;

/// The free places in the command queue before the engine gets the project again.
const RESYNC_ROOM: usize = 512;

/// What happened to a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    /// The engine gets it with its next block.
    Queued,
    /// It waits for room in the queue.
    Waits,
    /// The queue is full. The engine gets the value from the project later.
    Lost,
}

/// The commands that the engine did not take yet.
#[derive(Default)]
pub(super) struct EngineLink {
    /// The transport commands that wait, the oldest first.
    waiting: VecDeque<Command>,
    /// Tells if a command that does not wait was lost.
    lost: bool,
    /// The time of a Play that the engine did not confirm yet.
    pub(super) play_sent: Option<Instant>,
}

/// Tell if a command must not get lost: the project does not have its effect.
fn must_arrive(command: &Command) -> bool {
    matches!(
        command,
        Command::Play
            | Command::Stop
            | Command::Locate(_)
            | Command::CountIn(_)
            | Command::LaunchScene(..)
            | Command::PlayLines(_)
            | Command::LeaveOrder
            | Command::PrepareSlot(..)
            | Command::StartGrid
            | Command::BackToArrangement
            | Command::SetArrangementRecord(_)
    )
}

impl EngineLink {
    /// Send a command, or keep it behind the commands that wait already.
    fn send(&mut self, engine: &mut EngineHandle, command: Command) -> Sent {
        let keep = must_arrive(&command);
        let refused = if keep && !self.waiting.is_empty() {
            command
        } else {
            match engine.send(command) {
                Ok(()) => return Sent::Queued,
                Err(command) => command,
            }
        };
        if keep {
            self.keep(refused);
            Sent::Waits
        } else {
            self.lost = true;
            Sent::Lost
        }
    }

    /// Put a command at the end of the waiting commands. A new position
    /// replaces a position that waits directly before it.
    fn keep(&mut self, command: Command) {
        if matches!(command, Command::Locate(_))
            && matches!(self.waiting.back(), Some(Command::Locate(_)))
        {
            self.waiting.pop_back();
        }
        if self.waiting.len() >= MAX_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(command);
    }

    /// Send the waiting commands while the queue has room.
    fn flush(&mut self, engine: &mut EngineHandle) {
        while let Some(command) = self.waiting.pop_front() {
            if let Err(command) = engine.send(command) {
                self.waiting.push_front(command);
                return;
            }
        }
    }

    /// Tell once after a loss when the queue has room for the project.
    fn take_resync(&mut self, engine: &EngineHandle) -> bool {
        let ready = self.lost && self.waiting.is_empty() && engine.free_commands() >= RESYNC_ROOM;
        self.lost &= !ready;
        ready
    }

    /// Forget the lost commands: a new engine starts with the project. The
    /// waiting commands stay.
    pub(super) fn new_engine(&mut self) {
        self.lost = false;
    }
}

impl Controller {
    /// Send a command to the engine. If the output does not run, the next
    /// engine gets the state from `settings` and `project`, and the transport
    /// commands wait for it.
    pub(super) fn send(&mut self, command: Command) {
        let Some(engine) = self.output.engine() else {
            #[cfg(test)]
            self.sent.push(format!("{command:?}"));
            if self.output.restart_at().is_some() && must_arrive(&command) {
                self.link.keep(command);
            }
            return;
        };
        let told = self.link.lost || !self.link.waiting.is_empty();
        let sent = self.link.send(engine, command);
        if sent == Sent::Queued {
            return;
        }
        self.load.add_full_queue(Instant::now());
        if !told {
            tracing::warn!("The engine command queue is full");
            self.notice(
                NoticeKind::Error,
                "The engine is overloaded. Your last clicks wait until it takes them. \
                 \"Fix…\" at the top right shows what helps."
                    .to_owned(),
            );
        }
    }

    /// Send the commands that wait for the engine. Call this in each tick.
    pub(super) fn send_waiting(&mut self) {
        let Some(engine) = self.output.engine() else {
            return;
        };
        self.link.flush(engine);
        if self.link.take_resync(engine) {
            self.resync_engine();
        }
    }

    /// Give the engine all values again that a lost command can have changed.
    fn resync_engine(&mut self) {
        let settings = self.settings;
        for command in [
            Command::SetTempo(settings.tempo),
            Command::SetTimeSignature(settings.time_signature),
            Command::SetLoopRange(settings.loop_range),
            Command::SetLoopEnabled(settings.loop_enabled),
            Command::SetMetronome(settings.metronome),
            Command::SetLaunchQuantization(settings.launch_quantization),
            Command::SetOverdub(self.overdub()),
            Command::SetRecordMidi(self.is_arrangement_recording()),
            Command::SetCue(self.output.cue()),
        ] {
            self.send(command);
        }
        if self.play_tempo() != settings.tempo {
            // The line of the grid has its own tempo.
            self.send(Command::NudgeTempo(self.play_tempo()));
        }
        self.resync_monitor();
        self.send_clock_settings();
        self.keys.engine_restarted();
        self.rebuild_graph();
    }

    /// Note the time of a Play, to tell if the engine confirms it.
    pub(super) fn expect_play(&mut self) {
        let engine_comes = self.output.is_running() || self.output.restart_at().is_some();
        if engine_comes && !self.settings.playing {
            self.link.play_sent.get_or_insert_with(Instant::now);
        }
    }

    /// Tell if the user started the transport: it plays, or the engine did
    /// not confirm the Play yet.
    pub fn wants_play(&self) -> bool {
        self.settings.playing || self.link.play_sent.is_some()
    }

    /// Tell if a Play waits for the engine at `now` for more than 0.3 s.
    pub fn play_waits(&self, now: Instant) -> bool {
        (self.link.play_sent).is_some_and(|sent| now.duration_since(sent) >= PLAY_WAIT)
    }

    /// The time of the next change of the link that the window must show.
    pub(super) fn link_due(&self) -> Option<Instant> {
        let now = Instant::now();
        let play = (self.link.play_sent.map(|sent| sent + PLAY_WAIT)).filter(|&due| due > now);
        let send = (self.output.is_running() && !self.link.waiting.is_empty())
            .then_some(now + SEND_INTERVAL);
        [play, send].into_iter().flatten().min()
    }

    /// Stop all sound at once, also held notes, tails and a preview: the
    /// output starts again with a stopped transport. An arrangement
    /// recording ends and keeps its clips.
    pub fn stop_all_sound(&mut self) {
        self.read_engine_status();
        self.stop_preview();
        // An answer never fails for "off".
        let _ = self.hear_reference(false);
        self.link = EngineLink::default();
        self.settings.playing = false;
        self.record.count_in_beats = 0;
        self.record.started_transport.clear();
        self.end_arrangement_recording();
        if self.output.is_running() {
            self.restart_audio();
        }
    }

    /// Compile the project and send the new render graph to the engine.
    ///
    /// Use this for structural changes: tracks, return tracks and latency.
    pub(super) fn rebuild_graph(&mut self) {
        self.rebuild_graph_with_edits(&[]);
    }

    /// Compile the project and send the new render graph to the engine. The
    /// MIDI clips of the slots in `edited` changed: they continue to play.
    ///
    /// An edit that changes the graph can put a warped clip at another tempo
    /// (a move, a paste, a duplicate): the renders that it needs start here.
    pub(super) fn rebuild_graph_with_edits(&mut self, edited: &[(TrackId, usize)]) {
        #[cfg(test)]
        self.rebuilds.push((self.sent.len(), edited.to_vec()));
        if let Some(rate) = self.sample_rate() {
            let mut graph = self.compile_graph(rate);
            for &(track, slot) in edited {
                graph.set_edited_slot(track, slot);
            }
            self.send(Command::SwapGraph(graph));
        }
        self.close_unused_plugin_windows();
        // An undo or a removed track can change the keys track.
        self.sync_keys();
        self.refresh_warp();
        self.load_impulses();
    }
}

#[cfg(test)]
impl Controller {
    /// Act as if the output starts again soon: the transport commands wait.
    pub(crate) fn wait_for_output(&mut self) {
        let at = Instant::now() + Duration::from_secs(3_600);
        self.output.restart_later(at);
    }

    /// The engine load, for the window tests.
    pub(crate) fn cpu_load_mut(&mut self) -> &mut super::CpuLoad {
        &mut self.load
    }

    /// Count one underrun, for the window tests.
    pub(crate) fn add_test_underrun(&mut self) {
        self.output.add_xrun();
        self.load.add_underrun(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::{Engine, EngineSettings, Status};

    use super::*;
    use crate::controller::offline_controller;

    /// Fill the command queue of an engine that does not run.
    fn full_engine() -> (Engine, EngineHandle) {
        let (engine, mut handle) = Engine::new(48_000.0, &EngineSettings::default());
        while handle.send(Command::SetVolume(0.0)).is_ok() {}
        (engine, handle)
    }

    /// The last block status of the engine.
    fn last_block(handle: &mut EngineHandle) -> sounder_engine::BlockStatus {
        std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Block(block) => Some(block),
                _ => None,
            })
            .last()
            .expect("the engine ran")
    }

    #[test]
    fn transport_commands_wait_in_order_and_arrive() {
        let (mut engine, mut handle) = full_engine();
        let mut link = EngineLink::default();
        for command in [
            Command::Locate(100.0),
            Command::Locate(960.0),
            Command::Play,
            Command::Stop,
            Command::Play,
        ] {
            assert_eq!(link.send(&mut handle, command), Sent::Waits);
        }
        // The newest position replaces the one before it.
        assert_eq!(link.waiting.len(), 4);
        link.flush(&mut handle);
        assert_eq!(link.waiting.len(), 4, "the queue is still full");
        engine.process(&mut [0.0; 512], 2);
        assert!(!last_block(&mut handle).playing);
        // The queue has room now, but a new command keeps its place in the order.
        assert_eq!(
            link.send(&mut handle, Command::Locate(1_920.0)),
            Sent::Waits
        );
        link.flush(&mut handle);
        assert!(link.waiting.is_empty());
        engine.process(&mut [0.0; 512], 2);
        let block = last_block(&mut handle);
        assert!(block.playing);
        assert!((1_920.0..2_000.0).contains(&block.position), "{block:?}");
        assert_eq!(link.send(&mut handle, Command::Stop), Sent::Queued);
    }

    #[test]
    fn a_lost_value_asks_for_the_project_when_the_queue_has_room() {
        let (mut engine, mut handle) = full_engine();
        let mut link = EngineLink::default();
        assert_eq!(link.send(&mut handle, Command::SetTempo(90.0)), Sent::Lost);
        assert!(!link.take_resync(&handle));
        engine.process(&mut [0.0; 512], 2);
        assert!(link.take_resync(&handle));
        assert!(!link.take_resync(&handle), "one time for each loss");
    }

    #[test]
    fn the_waiting_commands_have_a_limit() {
        let mut link = EngineLink::default();
        for _ in 0..MAX_WAITING {
            link.keep(Command::Stop);
        }
        link.keep(Command::Play);
        assert_eq!(link.waiting.len(), MAX_WAITING);
        assert!(matches!(link.waiting.back(), Some(Command::Play)));
    }

    #[test]
    fn a_play_waits_for_the_output_and_a_stop_ends_the_wait() {
        let mut c = offline_controller();
        c.play();
        assert!(!c.wants_play(), "no output comes: nothing to wait for");
        assert!(c.link.waiting.is_empty());
        c.wait_for_output();
        c.play();
        assert!(c.wants_play());
        let now = Instant::now();
        assert!(!c.play_waits(now));
        assert!(c.play_waits(now + PLAY_WAIT));
        assert!(c.next_due().is_some_and(|due| due <= now + PLAY_WAIT));
        c.stop();
        assert!(!c.wants_play());
        assert_eq!(c.link.waiting.len(), 2, "Play and Stop keep their order");
    }

    #[test]
    fn stop_all_sound_forgets_what_waits() {
        let mut c = offline_controller();
        c.wait_for_output();
        c.settings.playing = true;
        c.play();
        c.locate(960.0);
        c.stop_all_sound();
        assert!(!c.settings().playing);
        assert!(!c.wants_play());
        assert!(c.link.waiting.is_empty());
    }

    #[test]
    fn a_resync_sends_the_values_of_the_project() {
        let mut c = offline_controller();
        c.settings.tempo = 91.0;
        c.sent.clear();
        c.resync_engine();
        assert!(
            c.sent.contains(&"SetTempo(91.0)".to_owned()),
            "{:?}",
            c.sent
        );
    }
}
