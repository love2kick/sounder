//! The commands of the UI thread in the engine.

use super::messages::Command;
use super::{Engine, MIN_FREQUENCY};
use crate::graph::RenderGraph;
use crate::session::RecordSpan;

impl Engine {
    /// Apply all commands that are in the queue now.
    pub(super) fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.pop() {
            self.apply_command(command);
        }
        if self.count_in_grid && !self.graph.session_waits() {
            // The user cancelled all that the count-in counts for.
            self.count_in = None;
            self.count_in_grid = false;
        }
    }

    /// Apply one command. Longer work has its own function, next to its subject.
    fn apply_command(&mut self, command: Command) {
        match command {
            Command::SetFrequency(hz) => {
                self.frequency
                    .set_target(hz.clamp(MIN_FREQUENCY, self.max_frequency));
            }
            Command::SetVolume(gain) => self.volume.set_target(gain.clamp(0.0, 1.0)),
            Command::Play => self.play(),
            Command::Stop => self.stop(),
            Command::CountIn(bars) => self.start_count_in(bars),
            Command::Locate(ticks) => self.locate(ticks),
            Command::Scrub(ticks) => self.scrub(ticks),
            Command::ScrubEnd => self.end_scrub(),
            Command::SetTempo(tempo) => self.transport.set_tempo(tempo),
            Command::NudgeTempo(tempo) => self.transport.nudge(tempo),
            Command::SetTimeSignature(signature) => self.transport.set_signature(signature),
            Command::SetLoopRange(range) => self.transport.set_loop_range(range),
            Command::SetLoopEnabled(enabled) => self.transport.set_loop_enabled(enabled),
            Command::SetMetronome(enabled) => self.metronome.set_enabled(enabled),
            Command::Preview(sound) => self.preview.play(sound),
            Command::SetOutput { gain, mono } => self.monitor.set_output(gain, mono),
            Command::SetReference(reference) => self.monitor.set_reference(reference),
            Command::SeekReference(frame) => self.monitor.seek(frame),
            Command::HearReference(gain) => self.monitor.hear_reference(gain),
            Command::SetCue(gain) => self.cue = gain.map(|g| g.clamp(0.0, 4.0)),
            Command::SwapGraph(graph) => self.swap_graph(graph),
            Command::SetChannel(target, param) => {
                self.graph.set_channel(target, param);
            }
            Command::SetCrossfader(position) => self.graph.set_crossfader(position),
            Command::SetScope(device) => self.set_scope_device(device),
            Command::SetTraced(devices) => self.set_traced(devices),
            Command::Resample(set) => self.resampler.set(set),
            Command::SetInstrumentScope(track) => self.set_scope_track(track),
            Command::SetSend {
                track,
                target,
                level,
                pre_fader,
            } => {
                self.graph.set_send(track, target, level, pre_fader);
            }
            Command::PressSlot(track, slot) => self.press_slot(track, slot),
            Command::PrepareSlot(track, slot) => self.graph.prepare_slot(track, slot),
            Command::StartGrid => self.start_grid(),
            Command::ReleaseSlot(track, slot) => self.release_slot(track, slot),
            Command::SetSlotMode(track, slot, mode) => self.graph.set_slot_mode(track, slot, mode),
            Command::LaunchScene(scene, velocity) => {
                self.record_launch = false;
                self.request_scene(scene, velocity, false);
            }
            Command::PlayLines(line) => self.play_lines(line),
            Command::LeaveOrder => self.scenes.leave_order(),
            Command::StopClips(track) => self.stop_clips(track),
            Command::BackToArrangement => self.back_to_arrangement(),
            Command::SetArrangementRecord(on) => self.set_recording(on),
            Command::SetLaunchQuantization(quantization) => {
                self.launch_quantization = quantization;
            }
            Command::SetInstrumentParam(track, index, value) => {
                self.graph.set_instrument_param(track, index, value)
            }
            Command::NoteInstrumentParam(track, index, value) => {
                self.graph.note_instrument_param(track, index, value)
            }
            Command::EditInstrumentMods(track, edit) => {
                self.graph.edit_instrument_mods(track, &edit)
            }
            Command::SetArmed(track, armed) => self.graph.set_armed(track, armed),
            Command::SetMonitor(track, monitor) => self.graph.set_monitor(track, monitor),
            Command::SetRecordMidi(on) => self.graph.set_record_midi(on),
            Command::SetOverdub(on) => self.graph.set_overdub(on),
            Command::SetKeys(keys) => self.graph.set_keys(keys),
            Command::SetClock(settings) => self.clock_out.set(settings),
            Command::RecordSlot(track, slot) => self.record_slot(track, slot),
            Command::RecordLine {
                track,
                scene,
                length,
                line,
                bar,
                count_in,
            } => self.record_line(track, scene, RecordSpan { length, bar }, line, count_in),
            Command::CancelRecord(track) => self.cancel_record(track),
            Command::RecordingTaken(track) => self.graph.recording_taken(track),
            Command::PlaySlotFrom(track, slot, tick) => self.play_slot_from(track, slot, tick),
            Command::ResetLoudness(Some(device)) => self.graph.reset_loudness(device),
            Command::ResetLoudness(None) => self.master_loudness.reset(),
            Command::SetDeviceParam(device, index, value) => {
                self.graph.set_device_param(device, index, value);
            }
            Command::NoteDeviceParam(device, index, value) => {
                self.graph.note_device_param(device, index, value);
            }
            Command::SetDeviceBypass(device, bypass) => {
                self.graph.set_device_bypass(device, bypass);
            }
            Command::SetModulation(device, route) => {
                self.graph.set_modulation(device, &route);
            }
            Command::TrackNote(track, pitch, velocity) => {
                self.graph.track_note(track, pitch, velocity)
            }
            Command::PadNote(track, pitch, velocity) => self.graph.pad_note(track, pitch, velocity),
            Command::NoteRepeat(track, rate) => self.graph.set_note_repeat(track, rate),
        }
    }

    /// Play `graph` in place of the old graph, which goes back to the UI thread.
    fn swap_graph(&mut self, mut graph: Box<RenderGraph>) {
        graph.take_state_from(&mut self.graph);
        let mut old = std::mem::replace(&mut self.graph, graph);
        // The old graph goes to the UI thread: the spectrum queue stays here.
        if let Some(scope) = old.take_scope().or_else(|| self.graph.take_scope()) {
            self.place_scope(scope);
        }
        if let Some(scope) = old
            .take_instrument_scope()
            .or_else(|| self.graph.take_instrument_scope())
        {
            self.place_instrument_scope(scope);
        }
        if self.is_tracing() {
            // A device that started new does not know it.
            self.graph.set_traced(&self.traced, self.sample_rate as f32);
        }
        // The plugins that this graph did not take end here: the UI thread must not stop them.
        old.stop_processing();
        self.return_graph(old);
        self.transport.set_changes(self.graph.tempo_changes());
        match self.graph.scene_map() {
            Some(map) => self.scenes.remap(map),
            None => self.scenes.limit(self.graph.scenes().len()),
        }
    }
}
