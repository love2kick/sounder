//! The transport: play, stop, the position, the tempo, the loop and the metronome.

use sounder_core::time::TimeSignature;

use super::args::{parse_bar, parse_loop_bars, parse_on_off, parse_signature, parse_tempo};
use super::{Access, Line, Subject};
use crate::controller::Controller;
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Transport:
  play                Play the arrangement from the song position. The session clips stop.
  stop                Stop. Type `stop` again to go to the start.
  goto <BAR>          Go to the start of a bar, for example `goto 5`.
  pos                 Show the position, the tempo and the loop.
  tempo <BPM>         Set the tempo (20 to 999 BPM).
  sig <N>/<D>         Set the time signature, for example `sig 6/8`.
  loop <BAR> <BARS>   Set the loop start and length in bars and turn the loop on.
  loop on|off         Turn the loop on or off.
  metro on|off        Turn the metronome on or off.
";

/// The help line of the tap tempo.
pub(super) const HELP_TAP: &str =
    "  tap                 One tap of tap tempo. Tap two or more times in the beat.
";

/// A command of the transport.
#[derive(Debug, Clone, PartialEq)]
pub enum TransportCommand {
    /// Start to play.
    Play,
    /// Stop, or go to the start if already stopped.
    Stop,
    /// Go to the start of a bar. Bars start at 1.
    Goto(u64),
    /// Show the position, the tempo and the loop.
    Position,
    /// Set the tempo in BPM.
    Tempo(f64),
    /// Set the time signature.
    Signature(TimeSignature),
    /// Set the loop range in bars and turn the loop on.
    Loop {
        /// The first bar of the loop. Bars start at 1.
        start_bar: u64,
        /// The loop length in bars.
        bars: u64,
    },
    /// Turn the loop on or off.
    LoopEnabled(bool),
    /// Turn the metronome on or off.
    Metronome(bool),
    /// One tap of tap tempo.
    Tap,
}

impl Subject for TransportCommand {
    const WORDS: &'static [&'static str] = &[
        "play", "stop", "goto", "pos", "tempo", "sig", "loop", "metro", "tap",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("play", []) => Self::Play,
            ("stop", []) => Self::Stop,
            ("goto", [bar]) => Self::Goto(parse_bar(bar)?),
            ("pos", []) => Self::Position,
            ("tempo", [bpm]) => Self::Tempo(parse_tempo(bpm)?),
            ("sig", [signature]) => Self::Signature(parse_signature(signature)?),
            ("loop", [state]) => Self::LoopEnabled(parse_on_off(state)?),
            ("loop", [start, bars]) => Self::Loop {
                start_bar: parse_bar(start)?,
                bars: parse_loop_bars(bars)?,
            },
            ("metro", [state]) => Self::Metronome(parse_on_off(state)?),
            ("tap", []) => Self::Tap,
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Play => {
                controller.play();
                Ok(())
            }
            Self::Stop => {
                controller.stop();
                Ok(())
            }
            Self::Goto(bar) => {
                controller.locate_bar(bar);
                Ok(())
            }
            Self::Position => {
                controller.tick();
                views::print_position(controller);
                Ok(())
            }
            Self::Tempo(bpm) => {
                controller.set_tempo(bpm);
                Ok(())
            }
            Self::Signature(signature) => {
                controller.set_signature(signature);
                Ok(())
            }
            Self::Loop { start_bar, bars } => controller.set_loop_bars(start_bar, bars),
            Self::LoopEnabled(enabled) => {
                controller.set_loop_enabled(enabled);
                Ok(())
            }
            Self::Metronome(enabled) => {
                controller.set_metronome(enabled);
                Ok(())
            }
            Self::Tap => tap(controller),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Play | Self::Stop | Self::Goto(_) => Access::Transport,
            Self::Position
            | Self::Tempo(_)
            | Self::Signature(_)
            | Self::Loop { .. }
            | Self::LoopEnabled(_)
            | Self::Metronome(_)
            | Self::Tap => Access::Free,
        }
    }
}

/// Tap the tempo.
pub(super) fn tap(controller: &mut Controller) -> Result<(), String> {
    match controller.tap_tempo(std::time::Instant::now()) {
        Some(bpm) => say!("Tempo {bpm:.2} BPM."),
        None => say!("Tap again in the beat."),
    }
    Ok(())
}
