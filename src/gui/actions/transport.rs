//! The actions of the transport.

use sounder_engine::Quantization;

use crate::controller::Controller;

/// An action of the transport: play, loop, record and the launch grid.
#[derive(Debug, Clone, PartialEq)]
pub enum TransportAction {
    /// Play the arrangement from the song position.
    Play,
    /// Stop, or go to the start if already stopped.
    Stop,
    /// Go to bar 1.
    ToStart,
    /// Play as Space does from stop. The window decides by its view: in the
    /// Arrangement view the arrangement from the start marker (see
    /// [`crate::settings::SpaceStart`]), in the Session view the grid, in the other views
    /// what played last.
    PlayStart,
    /// The same as [`Self::PlayStart`], but the arrangement goes on from its stop
    /// position, also after a click on another place.
    Continue,
    /// Play the grid of the Session view (see [`Controller::play_grid`]).
    PlayGrid,
    /// Go to a position in ticks.
    Locate(f64),
    /// Turn the loop on or off.
    LoopEnabled(bool),
    /// Set the loop range in ticks (start, end) and turn the loop on.
    LoopTicks(f64, f64),
    /// Set the loop range in bars. The loop state (on or off) does not change.
    LoopRange {
        /// The first bar. Bars start at 1.
        start_bar: u64,
        /// The length in bars.
        bars: u64,
    },
    /// Turn the metronome on or off.
    Metronome(bool),
    /// Start or stop the arrangement recording.
    ArrangementRecord(bool),
    /// Turn the overdub into the session clips that play on or off.
    Overdub(bool),
    /// Set if an arrangement loop recording keeps the notes of all passes.
    LoopRecordAllPasses(bool),
    /// Set the grid for the note starts of a recording.
    RecordQuantization(Quantization),
    /// Set the launch grid.
    LaunchQuantization(Quantization),
    /// Stop all session clips and play the arrangement again.
    BackToArrangement,
    /// One tap of tap tempo.
    TapTempo,
    /// Nudge the tempo: 1 faster, -1 slower, 0 back to the set tempo.
    Nudge(i8),
    /// Play the audio under the pointer of a scrub of the ruler (ticks).
    Scrub(f64),
    /// End a scrub of the ruler.
    ScrubEnd,
}

impl TransportAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            // The window goes to the start marker before it applies the action.
            Self::Play => controller.play(),
            Self::PlayStart | Self::Continue => controller.play_last_source(),
            Self::PlayGrid => controller.play_grid(),
            Self::Stop => controller.stop(),
            Self::ToStart => controller.locate_bar(1),
            Self::LoopEnabled(enabled) => controller.set_loop_enabled(enabled),
            Self::LoopTicks(start, end) => controller.set_loop_ticks(start, end)?,
            Self::LoopRange { start_bar, bars } => {
                let enabled = controller.settings().loop_enabled;
                controller.set_loop_bars(start_bar, bars)?;
                if !enabled {
                    controller.set_loop_enabled(false);
                }
            }
            Self::Metronome(enabled) => controller.set_metronome(enabled),
            Self::Locate(ticks) => controller.locate(ticks),
            Self::ArrangementRecord(on) => controller.set_arrangement_record(on)?,
            Self::BackToArrangement => controller.back_to_arrangement(),
            Self::LaunchQuantization(quantization) => {
                controller.set_launch_quantization(quantization)
            }
            Self::Overdub(on) => controller.set_overdub(on),
            Self::LoopRecordAllPasses(all) => controller.set_loop_record_all_passes(all),
            Self::RecordQuantization(quantization) => {
                controller.set_record_quantization(quantization);
            }
            Self::TapTempo => {
                controller.tap_tempo(std::time::Instant::now());
            }
            Self::Nudge(direction) => controller.nudge(direction),
            Self::Scrub(ticks) => {
                controller.scrub(ticks);
            }
            Self::ScrubEnd => controller.end_scrub(),
        }
        Ok(())
    }
}
