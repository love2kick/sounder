//! The transport: play, stop, position, tempo, time signature, loop, metronome and test tone.

use std::sync::Arc;

use sounder_core::time::{TimeSignature, bar_to_ticks};
use sounder_engine::{Command, LoopRange};
use sounder_model::TransportValues;

use super::Controller;

/// The key of the cached tempo map: the project revision, the tempo bits and the time signature.
pub(super) type TempoKey = (u64, u64, sounder_core::time::TimeSignature);

impl Controller {
    /// Play the arrangement from the song position. If the grid plays, its
    /// clips stop. See [`Controller::play_grid`] for the grid.
    pub fn play(&mut self) {
        self.note_play_owner();
        self.expect_play();
        self.send(Command::Play);
    }

    /// Stop. If the transport is already stopped, go to the start. A stop in
    /// the count-in cancels the arrangement recording that waits for it.
    pub fn stop(&mut self) {
        if self.record.count_in_beats > 0 {
            self.cancel_arrangement_recording();
        } else if !self.wants_play() {
            self.located = Some(0.0);
        }
        self.link.play_sent = None;
        self.send(Command::Stop);
    }

    /// Go to the start of a bar. Bars start at 1.
    pub fn locate_bar(&mut self, bar: u64) {
        self.locate(bar_to_ticks(bar, self.settings.time_signature));
    }

    /// Go to a position of the song in ticks. A negative position goes to
    /// the start. While the grid plays, its clips play on.
    pub fn locate(&mut self, ticks: f64) {
        let ticks = ticks.max(0.0);
        self.located = Some(ticks);
        if !self.settings.playing {
            // A recording that starts in this frame begins here.
            self.settings.position = ticks;
        }
        self.send(Command::Locate(ticks));
    }

    /// Give the position of the last jump (a locator, the ruler, "Go to bar 1",
    /// a second stop, an agent) since the last call, or `None`.
    pub fn take_located(&mut self) -> Option<f64> {
        self.located.take()
    }

    /// Play the audio at `ticks` for a short time: a scrub of the ruler.
    /// While the transport plays, the play position jumps there. Give `false`
    /// during an arrangement recording: a scrub must not record.
    pub fn scrub(&mut self, ticks: f64) -> bool {
        if self.is_arrangement_recording() || !ticks.is_finite() {
            return false;
        }
        self.send(Command::Scrub(ticks.max(0.0)));
        true
    }

    /// End a scrub: the sound of the scrub stops at once.
    pub fn end_scrub(&mut self) {
        self.send(Command::ScrubEnd);
    }

    /// Set the tempo in BPM as an edit of the user: one undo step. The
    /// changes of a drag of the tempo field merge into one step.
    pub fn set_tempo(&mut self, bpm: f64) {
        self.transport_edit("Tempo", "tempo", |c| c.apply_tempo(bpm));
    }

    /// Set the tempo in BPM without an undo step: a project load or the
    /// external clock. The engine clamps the value.
    pub(super) fn apply_tempo(&mut self, bpm: f64) {
        if bpm.is_nan() {
            return;
        }
        let bpm = bpm.clamp(sounder_core::time::MIN_TEMPO, sounder_core::time::MAX_TEMPO);
        self.settings.tempo = bpm;
        self.set_play_values(Some(bpm), None);
        self.send(Command::SetTempo(bpm));
        // A drag sends many changes: the renders wait for the last one.
        self.timeline.warp_queue.tempo_changed();
        self.refresh_warp();
        // The changes of the tempo map carry the start tempo.
        if self.project.song().has_tempo_changes() {
            self.rebuild_graph();
        }
    }

    /// Set the time signature as an edit of the user: one undo step.
    pub fn set_signature(&mut self, signature: TimeSignature) {
        self.transport_edit("Time signature", "signature", |c| {
            c.apply_signature(signature);
        });
    }

    /// Set the time signature without an undo step.
    pub(super) fn apply_signature(&mut self, signature: TimeSignature) {
        self.settings.time_signature = signature;
        self.set_play_values(None, Some(signature));
        self.send(Command::SetTimeSignature(signature));
        if self.project.song().has_tempo_changes() {
            self.rebuild_graph();
        }
    }

    /// The transport values of the engine settings, for the undo history.
    fn transport_values(&self) -> TransportValues {
        let s = &self.settings;
        TransportValues {
            tempo: s.tempo,
            signature: s.time_signature,
            loop_range: (s.loop_range.start(), s.loop_range.end()),
            loop_enabled: s.loop_enabled,
        }
    }

    /// Keep the transport values of the engine settings in the project, without an undo step.
    pub(super) fn keep_transport_values(&mut self) {
        self.project.transport = self.transport_values();
    }

    /// Change the transport with `apply` as one undo step with the merge key
    /// `merge`. Nothing is recorded if the values do not change.
    fn transport_edit(&mut self, label: &str, merge: &str, apply: impl FnOnce(&mut Self)) {
        apply(self);
        let values = self.transport_values();
        if values == self.project.transport {
            return;
        }
        // The transport changes do not change the project: it still has the
        // old values for the undo step.
        self.checkpoint(label, Some(merge));
        self.project.transport = values;
    }

    /// Send the transport values of the project to the engine after an undo
    /// or a redo, if they are not the values of the state before (`old`).
    pub(super) fn restore_transport(&mut self, old: TransportValues) {
        let values = self.project.transport;
        if values == old {
            return;
        }
        if values.tempo != old.tempo {
            self.apply_tempo(values.tempo);
        }
        if values.signature != old.signature {
            self.apply_signature(values.signature);
        }
        if values.loop_range != old.loop_range
            && let Some(range) = LoopRange::new(values.loop_range.0, values.loop_range.1)
        {
            self.settings.loop_range = range;
            self.send(Command::SetLoopRange(range));
        }
        if values.loop_enabled != old.loop_enabled {
            self.apply_loop_enabled(values.loop_enabled);
        }
    }

    /// Give the tempo map of the project with the start tempo and time
    /// signature of the transport, at `sample_rate` (Hz).
    pub fn tempo_timeline(&self, sample_rate: f64) -> sounder_core::time::TempoTimeline {
        self.project.song().timeline(
            sample_rate,
            self.settings.tempo,
            self.settings.time_signature,
        )
    }

    /// Give the tempo map of the project at 48 kHz, the rate of the views.
    ///
    /// The views ask for it several times in each frame. The map is made
    /// again only after a change of the project, the tempo or the time
    /// signature.
    pub fn tempo_timeline_48k(&self) -> Arc<sounder_core::time::TempoTimeline> {
        let key = (
            self.project.revision(),
            self.settings.tempo.to_bits(),
            self.settings.time_signature,
        );
        let mut cache = self
            .tempo_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match cache.as_ref() {
            Some((cached, timeline)) if *cached == key => Arc::clone(timeline),
            _ => {
                let timeline = Arc::new(self.tempo_timeline(48_000.0));
                *cache = Some((key, Arc::clone(&timeline)));
                timeline
            }
        }
    }

    /// Set the loop range in bars and turn the loop on.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is not valid.
    pub fn set_loop_bars(&mut self, start_bar: u64, bars: u64) -> Result<(), String> {
        let mut result = Ok(());
        self.transport_edit("Loop", "loop", |c| {
            result = c.apply_loop_bars(start_bar, bars);
        });
        result
    }

    /// Set the loop range in bars and turn the loop on, without an undo step.
    fn apply_loop_bars(&mut self, start_bar: u64, bars: u64) -> Result<(), String> {
        let end_bar = start_bar
            .checked_add(bars)
            .filter(|end| *end <= sounder_model::MAX_BARS + 1)
            .ok_or_else(|| {
                format!(
                    "The loop must end before bar {}. Give a smaller start or length.",
                    sounder_model::MAX_BARS + 1
                )
            })?;
        // The bars follow the time signature changes of the tempo map.
        let map = self.tempo_timeline(48_000.0);
        let start = map.bar_tick(start_bar);
        let end = map.bar_tick(end_bar);
        let range = LoopRange::new(start, end).ok_or("Incorrect loop range.")?;
        self.settings.loop_range = range;
        self.settings.loop_enabled = true;
        self.send(Command::SetLoopRange(range));
        self.send(Command::SetLoopEnabled(true));
        Ok(())
    }

    /// Set the loop range from `start` to `end` (ticks) and turn the loop
    /// on. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is empty or starts before 0.
    pub fn set_loop_ticks(&mut self, start: f64, end: f64) -> Result<(), String> {
        let range = LoopRange::new(start, end)
            .ok_or("The loop needs a range with a length. Select a time range or a clip.")?;
        self.transport_edit("Loop", "loop", |c| {
            c.settings.loop_range = range;
            c.send(Command::SetLoopRange(range));
            c.apply_loop_enabled(true);
        });
        Ok(())
    }

    /// Turn the loop on or off. One undo step.
    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.transport_edit("Loop", "loop", |c| c.apply_loop_enabled(enabled));
    }

    /// Turn the loop on or off without an undo step.
    pub(super) fn apply_loop_enabled(&mut self, enabled: bool) {
        self.settings.loop_enabled = enabled;
        self.send(Command::SetLoopEnabled(enabled));
    }

    /// Turn the metronome on or off.
    pub fn set_metronome(&mut self, enabled: bool) {
        self.settings.metronome = enabled;
        self.send(Command::SetMetronome(enabled));
    }

    /// Set the test tone frequency in Hz.
    pub fn set_tone_frequency(&mut self, hz: f32) {
        self.settings.tone.frequency = hz;
        self.send(Command::SetFrequency(hz));
    }

    /// Set the test tone volume as a linear gain.
    pub fn set_tone_volume(&mut self, gain: f32) {
        self.settings.tone.volume = gain;
        self.send(Command::SetVolume(gain));
    }
}
