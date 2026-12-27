//! The sources of a track: arrangement clips, session clips and the instrument.

use sounder_core::midi::MidiEvent;
use sounder_dsp::silence::is_silence;

use super::block::{TrackContext, transport_info};
use super::instrument::renders_blocks;
use super::{TRACK_MIDI_OUT_CAPACITY, TrackNode, note_bit};
use crate::clip::TransportFrame;
use crate::midi::{MidiMessage, NO_PORT, NoteTag};

impl TrackNode {
    /// End the notes that nothing else ends, before the events of this frame.
    fn end_lost_notes(&mut self) {
        self.repeated.clear();
        // A note that starts again in this frame ends first: a later end would cut the new note.
        for event in self.notes.events() {
            if let MidiEvent::NoteOn { pitch, .. } = event
                && self.lost_notes & note_bit(*pitch) != 0
            {
                self.lost_notes &= !note_bit(*pitch);
                self.repeated.note_off(*pitch);
            }
        }
        // The rest of the buffer is for the events of the frame. More notes end in the next one.
        for pitch in 0..128 {
            if self.repeated.events().len() < 32 && self.lost_notes & note_bit(pitch) != 0 {
                self.lost_notes &= !note_bit(pitch);
                self.repeated.note_off(pitch);
            }
        }
        for (event, tag) in self.notes.with_tags() {
            self.repeated.set_tag(tag);
            self.repeated.push(event);
        }
        std::mem::swap(&mut self.notes, &mut self.repeated);
    }

    /// Give the transport of the arrangement clips for the frame `ahead`:
    /// while the track is not in the arrangement, they stop with their short
    /// fade, and they start again at the position of the return.
    pub(super) fn arrangement_frame(&self, ahead: &TransportFrame) -> TransportFrame {
        TransportFrame {
            playing: ahead.playing && self.session.is_arrangement(),
            ..*ahead
        }
    }

    /// Make the input of the device chain for frame `frame`: the MIDI input,
    /// the automation, the clips and the instrument.
    pub(super) fn source_frame(
        &mut self,
        frame: usize,
        next_input: &mut usize,
        context: &TrackContext<'_>,
    ) {
        let input = context.input;
        let transport = input.transports[frame];
        let index = input.frame_offset + frame;
        let live = input.live_transport(frame);
        while let Some(message) = input.midi_in.get(*next_input).filter(|m| m.frame <= index) {
            self.midi_input(message, &live, context);
            *next_input += 1;
        }
        for n in 0..self.pad_len {
            let event = self.pad_events[n];
            self.pad_event(event, &live, context);
        }
        self.pad_len = 0;
        if !self.repeat.is_idle() {
            self.repeated.clear();
            self.repeat.process(&transport, &mut self.repeated);
            for index in 0..self.repeated.events().len() {
                let Some((event, tag)) = self.repeated.with_tags().nth(index) else {
                    break;
                };
                self.notes.set_tag(tag);
                self.notes.push(event);
                // A repeat of a held note is recorded like a key press. Only the starts
                // and ends that the repeat makes, not the held press itself.
                self.record_event(event, &transport, context);
            }
            self.notes.set_tag(NoteTag::default());
        }
        let ahead = context.ahead(&transport);
        if frame == 0 || ahead.generation != self.transport_generation {
            self.render_instrument(frame, context);
            self.transport_generation = ahead.generation;
            let info = transport_info(&ahead, input, context.sample_rate);
            self.devices.set_transport(&info);
            if let Some(node) = &mut self.instrument {
                node.instrument.set_transport(&info);
            }
        }
        // First the launches: the envelopes of a clip act from its first frame.
        self.session
            .advance(&ahead, (input.grid, input.bar_origin), input.signature);
        if context.reads_automation(frame) {
            self.render_instrument(frame, context);
            let mute_changed = self.read_automation(ahead.position, ahead.samples_per_tick);
            self.modulate();
            if mute_changed {
                self.strip
                    .update_activity_kept(context.track_solo, self.solo_keep);
            }
        }

        let clips = self.arrangement_frame(&ahead);
        let (mut arr_left, mut arr_right) = (0.0, 0.0);
        for (_, player) in &mut self.players {
            let (left, right) = player.next_frame(&clips);
            arr_left += left;
            arr_right += right;
        }
        let arrangement = self.session.is_arrangement();
        for (_, player) in &mut self.midi_players {
            player.set_enabled(arrangement);
            player.next_frame(&ahead, &mut self.notes);
        }
        let (session_left, session_right) = self.session.mix(&ahead, &mut self.notes);
        while let Some(&(at, event, offsets)) = self.track_midi.get(self.track_midi_cursor) {
            if at > frame {
                break;
            }
            self.notes.set_tag(offsets.into());
            self.notes.push(event);
            self.track_midi_cursor += 1;
        }
        self.notes.set_tag(NoteTag::default());
        if !self.midi_fx.is_empty() {
            self.midi_fx.process(&mut self.notes, &ahead);
        }
        if self.lost_notes != 0 {
            self.end_lost_notes();
        }
        if !self.notes.events().is_empty() {
            // The frames before the events render first.
            self.render_instrument(frame, context);
        }
        for (event, tag) in self.notes.with_tags() {
            if self.routes_midi && self.routed.len() < TRACK_MIDI_OUT_CAPACITY {
                self.routed.push((frame, event, tag.offsets));
            }
            match event {
                MidiEvent::NoteOn { pitch, .. } => {
                    self.instrument_meter.notes = true;
                    self.instrument_meter.started |= note_bit(pitch);
                    self.held_notes |= note_bit(pitch);
                    self.devices.note_start(frame - self.part_start);
                }
                MidiEvent::NoteOff { pitch, .. } => self.held_notes &= !note_bit(pitch),
                MidiEvent::Control { .. } => {}
            }
            if let Some(node) = &mut self.instrument {
                match event {
                    MidiEvent::NoteOn { pitch, velocity } if tag.test => {
                        node.instrument.test_note_on(pitch, velocity, tag.offsets);
                    }
                    MidiEvent::NoteOn { pitch, velocity } => {
                        node.instrument
                            .note_on_offsets(pitch, velocity, tag.offsets);
                    }
                    MidiEvent::NoteOff { pitch, velocity } => {
                        node.instrument.note_off_velocity(pitch, velocity);
                    }
                    MidiEvent::Control { kind, value } => node.instrument.control(kind, value),
                }
            }
            if let Some((port, channel)) = self.output
                && port != NO_PORT
                && self.midi_events.len() < TRACK_MIDI_OUT_CAPACITY
            {
                match &mut self.mpe_out {
                    Some(mpe) => {
                        for message in mpe.messages(event).into_iter().flatten() {
                            if self.midi_events.len() < TRACK_MIDI_OUT_CAPACITY {
                                self.midi_events.push((frame, port, message));
                            }
                        }
                    }
                    None => {
                        let message = MidiMessage::from_event(channel, event);
                        self.midi_events.push((frame, port, message));
                    }
                }
            }
        }
        let sources = (arr_left + session_left, arr_right + session_right);
        let instrument = match &mut self.instrument {
            Some(node) if !self.aux.is_empty() => {
                let count = self.aux_delays.len();
                let aux = &mut self.aux[frame * count..(frame + 1) * count];
                aux.fill((0.0, 0.0));
                node.instrument.next_frame_aux(aux)
            }
            Some(node) if self.instrument_input => {
                // The instrument takes the audio input: the input is not mixed in.
                let external = match self.instrument_device {
                    Some(device) => input.device_frame(frame, device),
                    None => self.ext_in.get(frame).copied().unwrap_or((0.0, 0.0)),
                };
                node.instrument.next_frame_input(external)
            }
            Some(_) if self.slicing => {
                // `render_instrument` mixes the frame when its slice renders.
                self.notes.clear();
                self.chain[frame] = sources;
                return;
            }
            Some(node) => node.instrument.next_frame(),
            None => (0.0, 0.0),
        };
        self.notes.clear();
        self.mix_source(frame, sources, instrument, context);
    }

    /// Tell if the instrument renders each slice between two of its events
    /// in one [`Instrument::next_frames`] call: a plain instrument, not one
    /// with separate outputs, an audio input or block rendering.
    pub(super) fn slices_instrument(&self) -> bool {
        self.aux.is_empty()
            && !self.instrument_input
            && self
                .instrument
                .as_ref()
                .is_some_and(|node| !renders_blocks(node.kind))
    }

    /// Render the instrument frames from `instrument_from` to `to` in one
    /// call and mix each frame with the clips that `chain` keeps. Does
    /// nothing if the part does not slice the instrument.
    pub(super) fn render_instrument(&mut self, to: usize, context: &TrackContext<'_>) {
        let from = self.instrument_from;
        if !self.slicing || from >= to {
            return;
        }
        self.instrument_from = to;
        if let Some(node) = &mut self.instrument {
            node.instrument
                .next_frames(&mut self.instrument_out[from..to]);
        }
        // Silence without a clip, an input or a scope: `chain` stays silence.
        if self.instrument_scope.is_none()
            && self.source_delay.frames() == 0
            && self.ext_in.is_empty()
            && self.device_input.is_none()
            && is_silence(&self.instrument_out[from..to])
            && is_silence(&self.chain[from..to])
        {
            return;
        }
        for frame in from..to {
            self.mix_source(
                frame,
                self.chain[frame],
                self.instrument_out[frame],
                context,
            );
        }
    }

    /// Mix the input of the device chain for frame `frame`: `sources` (the
    /// clips) and the `instrument` output, then the source delay, the audio
    /// input and the monitor. Update the meter and the scope of the instrument.
    pub(super) fn mix_source(
        &mut self,
        frame: usize,
        sources: (f32, f32),
        instrument: (f32, f32),
        context: &TrackContext<'_>,
    ) {
        let input = context.input;
        let (inst_left, inst_right) = instrument;
        let meter = &mut self.instrument_meter;
        meter.peak = meter.peak.max(inst_left.abs()).max(inst_right.abs());
        let blocks = self
            .instrument
            .as_ref()
            .is_some_and(|n| renders_blocks(n.kind));
        if let Some(scope) = self.instrument_scope.as_mut().filter(|_| !blocks) {
            // A full queue drops the sample: the scope shows the newest samples.
            let _ = scope.push(0.5 * (inst_left + inst_right));
        }
        let mut left = sources.0 + inst_left;
        let mut right = sources.1 + inst_right;
        if self.source_delay.frames() > 0 {
            (left, right) = self.source_delay.process(left, right);
        }
        if let Some(external) = self.ext_in.get(frame).filter(|_| !self.instrument_input) {
            left += external.0;
            right += external.1;
        }
        if let Some(device) = self.device_input
            && self.monitor.plays(self.armed)
        {
            let (in_left, in_right) = input.device_frame(frame, device);
            left += in_left;
            right += in_right;
        }
        self.source_peak = self.source_peak.max(left.abs()).max(right.abs());
        self.chain[frame] = (left, right);
    }
}
