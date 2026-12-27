//! The start values of the engine.

use sounder_core::time::{DEFAULT_TEMPO, TimeSignature};
use sounder_model::Quantization;

use crate::transport::LoopRange;

/// The default loop length in bars.
const DEFAULT_LOOP_BARS: u32 = 4;

/// The parameters of the test tone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneParams {
    /// The frequency in Hz.
    pub frequency: f32,
    /// The volume as a linear gain in `0.0..=1.0`. 0 turns the tone off.
    pub volume: f32,
}

impl Default for ToneParams {
    fn default() -> Self {
        Self {
            frequency: 440.0,
            volume: 0.0,
        }
    }
}

/// The start state of a new engine.
///
/// The UI thread keeps a copy of these values. When the audio device changes,
/// a new engine starts with the copy and continues at the same position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineSettings {
    /// The test tone.
    pub tone: ToneParams,
    /// The tempo in quarter notes per minute.
    pub tempo: f64,
    /// The time signature.
    pub time_signature: TimeSignature,
    /// The loop range.
    pub loop_range: LoopRange,
    /// Tells if the loop is on.
    pub loop_enabled: bool,
    /// Tells if the metronome is on.
    pub metronome: bool,
    /// The start position in ticks.
    pub position: f64,
    /// Tells if the transport plays at the start.
    pub playing: bool,
    /// The grid for clip launches and clip stops.
    pub launch_quantization: Quantization,
}

impl Default for EngineSettings {
    fn default() -> Self {
        let time_signature = TimeSignature::default();
        let loop_end = f64::from(time_signature.ticks_per_bar() * DEFAULT_LOOP_BARS);
        Self {
            tone: ToneParams::default(),
            tempo: DEFAULT_TEMPO,
            time_signature,
            loop_range: LoopRange::new(0.0, loop_end).expect("the default loop range is valid"),
            loop_enabled: false,
            metronome: true,
            position: 0.0,
            playing: false,
            launch_quantization: Quantization::default(),
        }
    }
}
