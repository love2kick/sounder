//! What a block gives to the tracks: the transport, the block input and the track context.

use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_dsp::TransportInfo;
use sounder_model::ExternalInput;

use super::live_input::KeysInput;
use crate::automation::AUTOMATION_STEP;
use crate::clip::TransportFrame;
use crate::midi::{MidiMessage, ScheduledMidi};

/// The input of one graph block. All slices have one element for each frame.
pub(crate) struct BlockInput<'a> {
    /// The frames of the audio input device, interleaved, one frame for each
    /// frame of the block. Empty if no input stream runs.
    pub audio_in: &'a [f32],
    /// The number of channels of `audio_in`.
    pub audio_channels: usize,
    /// The transport state at each frame.
    pub transports: &'a [TransportFrame],
    /// The output time of each frame in nanoseconds of the MIDI clock.
    pub times: &'a [u64],
    /// The launch grid step in ticks, or `None` for launches at once.
    pub grid: Option<f64>,
    /// The bar line that the grid steps count from: the start of the bars of
    /// the time signature that plays.
    pub bar_origin: f64,
    /// The time signature: it gives the grid of clips with their own launch grid.
    pub signature: TimeSignature,
    /// The MIDI input messages of the engine block, in time order. Their
    /// frames count from the start of the engine block.
    pub midi_in: &'a [ScheduledMidi],
    /// The MIDI clock messages of this block and their frames, in time order.
    pub clock: &'a [(usize, MidiMessage)],
    /// The output ports of the clock messages, one bit for each port index.
    pub clock_ports: u32,
    /// The index of the first frame of this graph block in the engine block.
    pub frame_offset: usize,
    /// The ticks from the first frame to the end of the count-in and the ticks
    /// of one frame, or `None` without a count-in.
    pub count_in: Option<(f64, f64)>,
    /// The tick of the next tempo change and the samples of one tick after it, or
    /// `None`. The players that read ahead over it use the new tempo from there.
    pub next_tempo: Option<(f64, f64)>,
}

impl BlockInput<'_> {
    /// Give the transport of frame `frame` for the live events. During the
    /// count-in, the position counts up to the start of the play.
    pub(super) fn live_transport(&self, frame: usize) -> TransportFrame {
        let transport = self.transports[frame];
        let left = self
            .count_in
            .filter(|_| !transport.playing)
            .map_or(0.0, |(ticks, step)| (ticks - step * frame as f64).max(0.0));
        TransportFrame {
            position: transport.position - left,
            ..transport
        }
    }

    /// Give the input device signal of `input` at frame `frame` of the block.
    /// A channel that the device does not have falls back to channel 0, like
    /// the recorder. A mono input plays on both sides. Without an input
    /// stream (no channels) the signal is silence.
    pub(super) fn device_frame(&self, frame: usize, input: ExternalInput) -> (f32, f32) {
        let channels = self.audio_channels;
        let Some(samples) = self
            .audio_in
            .get(frame * channels..(frame + 1) * channels)
            .filter(|samples| !samples.is_empty())
        else {
            return (0.0, 0.0);
        };
        let first = usize::from(input.first);
        let left = if first < channels { first } else { 0 };
        let right = if input.stereo && first + 1 < channels {
            first + 1
        } else {
            left
        };
        (samples[left], samples[right])
    }
}

/// The data of a block that all tracks read.
pub(super) struct TrackContext<'a> {
    pub(super) input: &'a BlockInput<'a>,
    /// The read-ahead of the clip players in ticks: the graph latency.
    pub(super) read_ahead: f64,
    /// The first frame of the block with an automation read.
    pub(super) automation_start: usize,
    /// Tells if any track is soloed.
    pub(super) track_solo: bool,
    /// The number of return tracks: the stride of the send outputs.
    pub(super) returns: usize,
    /// Tells if the armed MIDI tracks record for the arrangement.
    pub(super) record_midi: bool,
    /// Tells if the armed MIDI tracks record into the session clips that play.
    pub(super) overdub: bool,
    /// The track that the live MIDI input plays without the arm.
    pub(super) keys: KeysInput,
    /// Tells if a track records into a slot or waits for it: these tracks
    /// take the live input in place of the keys track.
    pub(super) slot_records: bool,
    /// The sample rate in Hz.
    pub(super) sample_rate: f64,
}

impl TrackContext<'_> {
    /// Tell if frame `frame` of the block reads the automation.
    pub(super) fn reads_automation(&self, frame: usize) -> bool {
        frame >= self.automation_start
            && (frame - self.automation_start).is_multiple_of(AUTOMATION_STEP as usize)
    }

    /// Give the frame that the players read for the frame `transport`: it is
    /// later by the graph latency.
    ///
    /// The samples of the latency that come after the next tempo change have the
    /// new tempo. So a clip of the new tempo is at its place from its first sample.
    pub(super) fn ahead(&self, transport: &TransportFrame) -> TransportFrame {
        let mut ahead = TransportFrame {
            position: transport.position + self.read_ahead,
            read_ahead: self.read_ahead,
            ..*transport
        };
        if let Some((tick, samples_per_tick)) = self.input.next_tempo
            && self.read_ahead > 0.0
            && ahead.position > tick
            && transport.position < tick
        {
            let after = (ahead.position - tick) * transport.samples_per_tick / samples_per_tick;
            ahead.position = tick + after;
            ahead.read_ahead = ahead.position - transport.position;
            ahead.samples_per_tick = samples_per_tick;
        }
        ahead
    }
}

/// Give the transport of `frame` for the devices.
pub(super) fn transport_info(
    frame: &TransportFrame,
    input: &BlockInput<'_>,
    sample_rate: f64,
) -> TransportInfo {
    let signature = input.signature;
    let ticks_per_quarter = f64::from(TICKS_PER_QUARTER);
    let beats_per_frame = 1.0 / (frame.samples_per_tick * ticks_per_quarter);
    TransportInfo {
        playing: frame.playing,
        tempo: sample_rate * 60.0 * beats_per_frame,
        beats: frame.position / ticks_per_quarter,
        beats_per_frame,
        numerator: u16::from(signature.numerator()),
        denominator: u16::from(signature.denominator()),
        bar_origin: input.bar_origin / ticks_per_quarter,
    }
}
