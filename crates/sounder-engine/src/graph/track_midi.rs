//! The MIDI input of a track: live notes, pads and the recording.

use sounder_core::midi::{BEND_CENTER, ControlKind, MidiEvent};
use sounder_model::RecordedEvent;

use super::block::TrackContext;
use super::live_input::{LiveInput, SUSTAIN_PEDAL};
use super::{TRACK_RECORD_CAPACITY, TrackNode, note_bit};
use crate::clip::TransportFrame;
use crate::midi::{NoteTag, ScheduledMidi};

impl TrackNode {
    /// Give a MIDI input message to the track if its input route accepts it.
    ///
    /// The track plays the event if it takes the live input (see
    /// [`TrackNode::follow_live_input`]) and its monitor setting allows it. It
    /// records the event while it records a slot or the arrangement, and
    /// during an overdub of the session clip that plays.
    pub(super) fn midi_input(
        &mut self,
        input: &ScheduledMidi,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        if !self.midi {
            return;
        }
        let Some(channel) = input.message.channel() else {
            return;
        };
        if self.input_port.is_some_and(|port| port != input.port)
            || (!self.input_route.mpe && self.input_route.channel.is_some_and(|c| c != channel))
        {
            return;
        }
        let event = if self.input_route.mpe {
            self.mpe.event(input.message)
        } else {
            input.message.event()
        };
        let Some(event) = event else {
            return;
        };
        self.live_event(event, transport, context);
    }

    /// Play a live event of the MIDI input and record it like the MIDI input.
    fn live_event(
        &mut self,
        event: MidiEvent,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        if self.live.plays {
            self.live.follow(event);
            self.repeat.live(event, &mut self.notes);
        }
        self.record_event(event, transport, context);
    }

    /// Play a drum pad press of the window and record it like the MIDI input.
    ///
    /// A click on a pad always plays, also on a track that is not armed and on
    /// a pad with a mute: the person asks for the sound, so the monitor
    /// setting, the mutes and the solos of the pads do not apply.
    pub(super) fn pad_event(
        &mut self,
        event: MidiEvent,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        self.notes.set_tag(NoteTag {
            test: true,
            ..NoteTag::default()
        });
        self.repeat.live(event, &mut self.notes);
        self.notes.set_tag(NoteTag::default());
        self.record_event(event, transport, context);
    }

    /// Keep an event of the live input for the recording, the overdub, "Capture
    /// MIDI" or the step input, if the track takes the live input.
    pub(super) fn record_event(
        &mut self,
        event: MidiEvent,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        if !self.live.takes || self.recorded.len() >= TRACK_RECORD_CAPACITY {
            return;
        }
        let mut captured = false;
        let mut step = false;
        let keys = context.keys.track == Some(self.id);
        // The keys track is not armed: it records only if the user asked for it.
        let records = self.armed || (keys && context.keys.records);
        let phase = self
            .session
            .playing_phase(transport.position, transport.samples_per_tick);
        let own_clip = phase.filter(|&(slot, _)| keys && context.keys.overdub_slot == Some(slot));
        let records_slot = self.session.records_at(transport.position);
        let slot = records_slot || self.session.waits_record();
        let overdub = if records_slot || (slot && !transport.playing) {
            None
        } else if own_clip.is_some() {
            own_clip
        } else if context.record_midi && records {
            None
        } else if context.overdub && records && phase.is_some() {
            phase
        } else if transport.playing {
            // No recording: keep the event for "Capture MIDI".
            captured = true;
            None
        } else {
            // The transport stopped: the event is for the step input.
            step = true;
            None
        };
        self.recorded.push(RecordedEvent {
            tick: transport.position,
            event,
            overdub,
            captured,
            step,
            slot,
        });
    }

    /// Find if the track takes and plays the live MIDI input in this block.
    ///
    /// An armed track takes it, and the keys track. While a track records into
    /// a slot, or waits for it, that track takes the input in place of the keys
    /// track. A track that stops to play the input ends its live notes: the
    /// note ends go through the note repeat, the MIDI devices and the MIDI
    /// output. The notes of the clips go on.
    pub(super) fn follow_live_input(&mut self, context: &TrackContext<'_>) {
        let keys = if context.slot_records {
            self.session.takes_record()
        } else {
            context.keys.track == Some(self.id)
        };
        self.live.takes = self.midi && (self.armed || keys);
        let plays = self.midi && self.monitor.plays(self.live.takes);
        if self.live.plays && !plays {
            for pitch in 0..128 {
                if self.live.held & note_bit(pitch) != 0 {
                    self.repeat
                        .live(MidiEvent::note_off(pitch), &mut self.notes);
                }
            }
            for (moved, kind, rest) in [
                (self.live.pedal, SUSTAIN_PEDAL, 0),
                (self.live.bend, ControlKind::PitchBend, BEND_CENTER),
            ] {
                if moved {
                    self.notes.push(MidiEvent::Control { kind, value: rest });
                }
            }
            self.live = LiveInput {
                takes: self.live.takes,
                ..LiveInput::default()
            };
        }
        self.live.plays = plays;
    }
}
