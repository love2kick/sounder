//! The commands of the UI thread in the engine.

use super::messages::Command;
use super::{Engine, MIN_FREQUENCY};
use crate::metronome::CountIn;
use crate::session::RecordSpan;

impl Engine {
    /// Apply all commands that are in the queue now.
    pub(super) fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.pop() {
            match command {
                Command::SetFrequency(hz) => {
                    self.frequency
                        .set_target(hz.clamp(MIN_FREQUENCY, self.max_frequency));
                }
                Command::SetVolume(gain) => self.volume.set_target(gain.clamp(0.0, 1.0)),
                Command::Play => {
                    self.scrub_frames = 0;
                    let records = self.recording && self.transport.is_playing();
                    if self.graph.is_off_arrangement() && !records {
                        self.back_to_arrangement();
                    }
                    self.transport.play();
                }
                Command::Stop => {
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
                Command::CountIn(bars) => {
                    self.end_scrub();
                    if bars == 0 {
                        self.transport.play();
                    } else if !self.transport.is_playing() {
                        let signature = self.transport.signature();
                        let samples_per_tick = self.transport.samples_per_tick();
                        self.count_in = Some(CountIn::new(bars, signature, samples_per_tick));
                    }
                }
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
                Command::SwapGraph(mut graph) => {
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
                    self.return_graph(old);
                    self.transport.set_changes(self.graph.tempo_changes());
                    match self.graph.scene_map() {
                        Some(map) => self.scenes.remap(map),
                        None => self.scenes.limit(self.graph.scenes().len()),
                    }
                }
                Command::SetChannel(target, param) => {
                    self.graph.set_channel(target, param);
                }
                Command::SetCrossfader(position) => self.graph.set_crossfader(position),
                Command::SetScope(device) => {
                    self.scope_device = device;
                    if let Some(scope) = self.scope.take().or_else(|| self.graph.take_scope()) {
                        self.place_scope(scope);
                    }
                }
                Command::SetTraced(devices) => {
                    self.traced = devices;
                    self.graph.set_traced(&devices, self.sample_rate as f32);
                }
                Command::Resample(set) => self.resampler.set(set),
                Command::SetInstrumentScope(track) => {
                    self.scope_track = track;
                    if let Some(scope) = self
                        .instrument_scope
                        .take()
                        .or_else(|| self.graph.take_instrument_scope())
                    {
                        self.place_instrument_scope(scope);
                    }
                }
                Command::SetSend {
                    track,
                    target,
                    level,
                    pre_fader,
                } => {
                    self.graph.set_send(track, target, level, pre_fader);
                }
                Command::PressSlot(track, slot) => {
                    let counting = self.count_in.is_some();
                    let waited = self.graph.waits_record();
                    if self.transport.is_playing() || self.graph.has_clip(track, slot) {
                        let now = counting || self.start_transport();
                        self.graph.press_slot(track, slot, now);
                    } else if counting {
                        self.graph.cancel_waiting(Some(track));
                    }
                    self.drop_line_request(waited);
                }
                Command::PrepareSlot(track, slot) => self.graph.prepare_slot(track, slot),
                Command::StartGrid => {
                    if self.count_in.is_none() && self.graph.session_waits() {
                        self.start_transport();
                    }
                }
                Command::ReleaseSlot(track, slot) => {
                    let stopped = !self.transport.is_playing();
                    self.graph.release_slot(track, slot, stopped);
                }
                Command::SetSlotMode(track, slot, mode) => {
                    self.graph.set_slot_mode(track, slot, mode);
                }
                Command::LaunchScene(scene, velocity) => {
                    self.record_launch = false;
                    self.request_scene(scene, velocity, false);
                }
                Command::PlayLines(line) => self.play_lines(line),
                Command::LeaveOrder => self.scenes.leave_order(),
                Command::StopClips(track) => {
                    if self.transport.is_playing() {
                        self.graph.stop_clips(track);
                    } else {
                        self.graph.cancel_waiting(track);
                    }
                    if track.is_none() {
                        self.scenes.clear();
                    }
                }
                Command::BackToArrangement => self.back_to_arrangement(),
                Command::SetArrangementRecord(on) => self.set_recording(on),
                Command::SetLaunchQuantization(quantization) => {
                    self.launch_quantization = quantization;
                }
                Command::SetInstrumentParam(track, index, value) => {
                    self.graph.set_instrument_param(track, index, value);
                }
                Command::NoteInstrumentParam(track, index, value) => {
                    self.graph.note_instrument_param(track, index, value);
                }
                Command::EditInstrumentMods(track, edit) => {
                    self.graph.edit_instrument_mods(track, &edit);
                }
                Command::SetArmed(track, armed) => self.graph.set_armed(track, armed),
                Command::SetMonitor(track, monitor) => self.graph.set_monitor(track, monitor),
                Command::SetRecordMidi(on) => self.graph.set_record_midi(on),
                Command::SetOverdub(on) => self.graph.set_overdub(on),
                Command::SetKeys(keys) => self.graph.set_keys(keys),
                Command::SetClock(settings) => self.clock_out.set(settings),
                Command::RecordSlot(track, slot) => {
                    // During a count-in the recording starts with the play.
                    let counting = self.count_in.is_some();
                    self.scenes.drop_order();
                    self.count_in_grid |= counting && !self.recording;
                    let now = counting || self.start_transport();
                    self.graph.record_slot(track, slot, now);
                }
                Command::RecordLine {
                    track,
                    scene,
                    length,
                    line,
                    bar,
                    count_in,
                } => self.record_line(track, scene, RecordSpan { length, bar }, line, count_in),
                Command::CancelRecord(track) => {
                    let waited = self.graph.waits_record();
                    self.graph.cancel_record(track);
                    self.drop_line_request(waited);
                }
                Command::RecordingTaken(track) => self.graph.recording_taken(track),
                Command::PlaySlotFrom(track, slot, tick) => {
                    // The user can stop the transport before the clip is ready.
                    if self.transport.is_playing() {
                        self.graph.play_slot_from(track, slot, tick);
                    }
                }
                Command::ResetLoudness(Some(device)) => {
                    self.graph.reset_loudness(device);
                }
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
                    self.graph.track_note(track, pitch, velocity);
                }
                Command::PadNote(track, pitch, velocity) => {
                    self.graph.pad_note(track, pitch, velocity);
                }
                Command::NoteRepeat(track, rate) => self.graph.set_note_repeat(track, rate),
            }
        }
        if self.count_in_grid && !self.graph.session_waits() {
            // The user cancelled all that the count-in counts for.
            self.count_in = None;
            self.count_in_grid = false;
        }
    }
}
