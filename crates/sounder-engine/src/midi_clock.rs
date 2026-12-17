//! The MIDI clock output: clock pulses, start, stop and the song position.
//!
//! The clock has 24 pulses for each quarter note. While the transport plays,
//! the pulses follow the play position, so they stay in time with the clips.
//! While the transport is stopped, the pulses continue at the tempo, so a
//! device that follows the clock keeps the tempo. A start from the timeline
//! start sends "start". A start at another position, or a jump while the
//! transport plays, sends the song position and "continue".

use sounder_core::time::TICKS_PER_QUARTER;

use crate::clip::TransportFrame;
use crate::midi::MidiMessage;

/// The number of clock pulses for each quarter note.
const PULSES_PER_QUARTER: u32 = 24;

/// The length of one clock pulse in ticks.
const PULSE_TICKS: f64 = (TICKS_PER_QUARTER / PULSES_PER_QUARTER) as f64;

/// The length of one song position step (a sixteenth note) in ticks.
const SONG_POSITION_TICKS: f64 = (TICKS_PER_QUARTER / 4) as f64;

/// The MIDI clock output settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClockSettings {
    /// One bit for each output port index that gets the clock (bit 0 is port 0).
    /// 0 turns the clock off.
    pub ports: u32,
}

/// The state of the MIDI clock output.
#[derive(Debug, Default)]
pub(crate) struct ClockOut {
    settings: ClockSettings,
    playing: bool,
    generation: u64,
    /// The index of the last pulse while the transport plays.
    pulse: Option<i64>,
    /// The frames until the next pulse while the transport is stopped.
    countdown: f64,
}

impl ClockOut {
    /// Change the settings.
    pub(crate) fn set(&mut self, settings: ClockSettings) {
        self.settings = settings;
        self.pulse = None;
        self.countdown = 0.0;
    }

    /// The output ports of the clock, one bit for each port index.
    pub(crate) fn ports(&self) -> u32 {
        self.settings.ports
    }

    /// Give the clock messages of one frame to `send`.
    pub(crate) fn frame(&mut self, transport: &TransportFrame, mut send: impl FnMut(MidiMessage)) {
        let was_playing = self.playing;
        let jump = transport.generation != self.generation;
        self.playing = transport.playing;
        self.generation = transport.generation;
        if self.settings.ports == 0 {
            return;
        }
        if transport.playing && (!was_playing || jump) {
            if was_playing {
                send(MidiMessage::Stop);
            }
            if transport.position <= 0.0 {
                send(MidiMessage::Start);
            } else {
                let steps = (transport.position / SONG_POSITION_TICKS).floor();
                send(MidiMessage::SongPosition(steps.min(16_383.0) as u16));
                send(MidiMessage::Continue);
            }
            self.pulse = None;
        } else if !transport.playing && was_playing {
            send(MidiMessage::Stop);
            self.countdown = PULSE_TICKS * transport.samples_per_tick;
        }
        if transport.playing {
            let index = (transport.position / PULSE_TICKS).floor() as i64;
            if self.pulse != Some(index) {
                self.pulse = Some(index);
                send(MidiMessage::Clock);
            }
        } else {
            self.countdown -= 1.0;
            if self.countdown <= 0.0 {
                self.countdown += PULSE_TICKS * transport.samples_per_tick;
                send(MidiMessage::Clock);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At 48 kHz and 120 BPM, one tick is 25 frames: one pulse is 1000 frames.
    fn frame(position: f64, playing: bool, generation: u64) -> TransportFrame {
        TransportFrame {
            playing,
            position,
            generation,
            samples_per_tick: 25.0,
            loop_start: None,
            read_ahead: 0.0,
            tempo_generation: 0,
        }
    }

    fn run(
        clock: &mut ClockOut,
        frames: impl Iterator<Item = TransportFrame>,
    ) -> Vec<(usize, MidiMessage)> {
        let mut sent = Vec::new();
        for (n, transport) in frames.enumerate() {
            clock.frame(&transport, |message| sent.push((n, message)));
        }
        sent
    }

    #[test]
    fn start_sends_start_and_pulses_on_the_tick_grid() {
        let mut clock = ClockOut::default();
        clock.set(ClockSettings { ports: 1 });
        let frames = (0..2_500).map(|n| frame(f64::from(n) / 25.0, true, 0));
        let sent = run(&mut clock, frames);
        assert_eq!(
            sent,
            [
                (0, MidiMessage::Start),
                (0, MidiMessage::Clock),
                (1_000, MidiMessage::Clock),
                (2_000, MidiMessage::Clock),
            ]
        );
    }

    #[test]
    fn jump_sends_song_position_and_stop_continues_pulses() {
        let mut clock = ClockOut::default();
        clock.set(ClockSettings { ports: 1 });
        run(&mut clock, (0..10).map(|n| frame(f64::from(n), true, 0)));
        // A jump to bar 2 (tick 3840 = sixteenth 16).
        let sent = run(&mut clock, std::iter::once(frame(3_840.0, true, 1)));
        assert_eq!(
            sent,
            [
                (0, MidiMessage::Stop),
                (0, MidiMessage::SongPosition(16)),
                (0, MidiMessage::Continue),
                (0, MidiMessage::Clock),
            ]
        );
        let sent = run(&mut clock, (0..2_001).map(|_| frame(3_840.0, false, 1)));
        assert_eq!(
            sent,
            [
                (0, MidiMessage::Stop),
                (999, MidiMessage::Clock),
                (1_999, MidiMessage::Clock),
            ]
        );
    }

    #[test]
    fn no_ports_send_nothing() {
        let mut clock = ClockOut::default();
        let sent = run(&mut clock, (0..5_000).map(|n| frame(f64::from(n), true, 0)));
        assert!(sent.is_empty());
    }
}
