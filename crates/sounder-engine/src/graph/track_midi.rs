//! The MIDI input of a track: live notes, pads and the recording.

use sounder_core::midi::{BEND_CENTER, ControlKind, MidiEvent, NoteOffsets};
use sounder_model::{MidiInputRoute, MidiOutputRoute, RecordedEvent, TrackModel};

use super::block::TrackContext;
use super::live_input::{LiveInput, SUSTAIN_PEDAL};
use super::{TRACK_MIDI_OUT_CAPACITY, TRACK_RECORD_CAPACITY, TrackNode, note_bit};
use crate::clip::TransportFrame;
use crate::midi::{
    ALL_PORTS, MidiMessage, MpeInput, MpeOutput, NO_PORT, NoteBuffer, NoteTag, ScheduledMidi,
};
use crate::note_repeat::NoteRepeat;

/// The MIDI that a track gives: to an output port and to other tracks.
pub(super) struct MidiOutput {
    /// The MIDI output route of the model, or `None`.
    pub(super) route: Option<MidiOutputRoute>,
    /// The output port index ([`ALL_PORTS`], [`NO_PORT`]) and the channel, or `None`.
    pub(super) port: Option<(u8, u8)>,
    /// The channel of each note of an MPE output, or `None` for a plain output.
    pub(super) mpe: Option<MpeOutput>,
    /// The MIDI output of the block: the frame, the port and the message.
    pub(super) events: Vec<(usize, u8, MidiMessage)>,
    /// The next MIDI output event to send.
    pub(super) cursor: usize,
    /// Tells if another track plays the MIDI of this track.
    pub(super) feeds_tracks: bool,
    /// The MIDI events of this block after the MIDI effects (frame, event), for other tracks.
    pub(super) routed: Vec<(usize, MidiEvent, NoteOffsets)>,
}

impl MidiOutput {
    /// Make the output of a track with the route `route`. `feeds_tracks` tells if another track
    /// plays its MIDI.
    pub(super) fn new(route: Option<&MidiOutputRoute>, feeds_tracks: bool) -> Self {
        Self {
            route: route.cloned(),
            port: route.map(|route| {
                let port = if route.port.is_some() {
                    NO_PORT
                } else {
                    ALL_PORTS
                };
                (port, route.channel)
            }),
            mpe: route.filter(|r| r.mpe).map(|_| MpeOutput::default()),
            events: Vec::with_capacity(TRACK_MIDI_OUT_CAPACITY),
            cursor: 0,
            feeds_tracks,
            routed: Vec::with_capacity(TRACK_MIDI_OUT_CAPACITY),
        }
    }
}

/// The MIDI that a track gets: from the devices, the keyboard, the pads and another track.
pub(super) struct MidiInput {
    /// The MIDI input route of the model. [`RenderGraph::set_midi_ports`](super::RenderGraph::set_midi_ports) finds its port.
    pub(super) route: MidiInputRoute,
    /// The index of the input port, [`NO_PORT`], or `None` for all ports.
    pub(super) port: Option<u8>,
    /// The notes of the channels of an MPE input.
    pub(super) mpe: MpeInput,
    /// The live MIDI input of the track in this block.
    pub(super) live: LiveInput,
    /// The drum pad notes of the window for the next frame (see [`RenderGraph::pad_note`](super::RenderGraph::pad_note)).
    pub(super) pads: [MidiEvent; 16],
    pub(super) pad_count: usize,
    /// The note repeat of the live input.
    pub(super) repeat: NoteRepeat,
    /// The notes of the note repeat for one frame, kept between frames.
    pub(super) repeated: NoteBuffer,
    /// The track whose MIDI this track plays (index in the graph), or `None`.
    pub(super) source: Option<usize>,
    /// The MIDI events of the source track for this block (frame, event).
    pub(super) from_track: Vec<(usize, MidiEvent, NoteOffsets)>,
    /// The next event of `track_midi`.
    pub(super) cursor: usize,
    /// The MIDI events that the track recorded in the block.
    pub(super) recorded: Vec<RecordedEvent>,
}

impl MidiInput {
    /// Make the input of `track`. `source` is the track whose MIDI it plays.
    pub(super) fn new(track: &TrackModel, source: Option<usize>) -> Self {
        Self {
            route: track.midi_input.clone(),
            port: track.midi_input.port.as_ref().map(|_| NO_PORT),
            mpe: MpeInput::default(),
            live: LiveInput::default(),
            pads: [MidiEvent::default(); 16],
            pad_count: 0,
            repeat: NoteRepeat::default(),
            repeated: NoteBuffer::default(),
            source,
            from_track: Vec::with_capacity(TRACK_MIDI_OUT_CAPACITY),
            cursor: 0,
            recorded: Vec::with_capacity(TRACK_RECORD_CAPACITY),
        }
    }
}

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
        if self.midi_in.port.is_some_and(|port| port != input.port)
            || (!self.midi_in.route.mpe && self.midi_in.route.channel.is_some_and(|c| c != channel))
        {
            return;
        }
        let event = if self.midi_in.route.mpe {
            self.midi_in.mpe.event(input.message)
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
        if self.midi_in.live.plays {
            self.midi_in.live.follow(event);
            self.midi_in.repeat.live(event, &mut self.notes);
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
        self.midi_in.repeat.live(event, &mut self.notes);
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
        if !self.midi_in.live.takes || self.midi_in.recorded.len() >= TRACK_RECORD_CAPACITY {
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
        self.midi_in.recorded.push(RecordedEvent {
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
        self.midi_in.live.takes = self.midi && (self.armed || keys);
        let plays = self.midi && self.monitor.plays(self.midi_in.live.takes);
        if self.midi_in.live.plays && !plays {
            for pitch in 0..128 {
                if self.midi_in.live.held & note_bit(pitch) != 0 {
                    self.midi_in
                        .repeat
                        .live(MidiEvent::note_off(pitch), &mut self.notes);
                }
            }
            for (moved, kind, rest) in [
                (self.midi_in.live.pedal, SUSTAIN_PEDAL, 0),
                (self.midi_in.live.bend, ControlKind::PitchBend, BEND_CENTER),
            ] {
                if moved {
                    self.notes.push(MidiEvent::Control { kind, value: rest });
                }
            }
            self.midi_in.live = LiveInput {
                takes: self.midi_in.live.takes,
                ..LiveInput::default()
            };
        }
        self.midi_in.live.plays = plays;
    }
}
