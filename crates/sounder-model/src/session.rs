//! Session view data: scenes, clip slots, launch modes and launch quantization.
//!
//! The Session view is a grid: the tracks are the columns, the scenes are the
//! rows. Each cell is a clip slot. A slot can hold a clip that the user
//! launches and stops in real time.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};

use crate::automation::AutomationLane;
use crate::clip::ClipModel;
use crate::midi::MidiClip;

/// The grid for clip launches and clip stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Quantization {
    /// Launch at once.
    None,
    /// The next sixteenth note.
    Sixteenth,
    /// The next eighth note.
    Eighth,
    /// The next quarter note.
    Quarter,
    /// The next bar.
    #[default]
    Bar,
    /// The next start of a group of two bars.
    TwoBars,
    /// The next start of a group of four bars.
    FourBars,
}

impl Quantization {
    /// All values, in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Sixteenth,
        Self::Eighth,
        Self::Quarter,
        Self::Bar,
        Self::TwoBars,
        Self::FourBars,
    ];

    /// Give the grid step in ticks, or `None` for no quantization.
    pub fn ticks(self, signature: TimeSignature) -> Option<f64> {
        let quarter = f64::from(TICKS_PER_QUARTER);
        let bar = f64::from(signature.ticks_per_bar());
        match self {
            Self::None => None,
            Self::Sixteenth => Some(quarter / 4.0),
            Self::Eighth => Some(quarter / 2.0),
            Self::Quarter => Some(quarter),
            Self::Bar => Some(bar),
            Self::TwoBars => Some(bar * 2.0),
            Self::FourBars => Some(bar * 4.0),
        }
    }

    /// The short name: `none`, `1/16`, `1/8`, `1/4`, `1`, `2`, `4`.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sixteenth => "1/16",
            Self::Eighth => "1/8",
            Self::Quarter => "1/4",
            Self::Bar => "1",
            Self::TwoBars => "2",
            Self::FourBars => "4",
        }
    }

    /// Read a short name (see [`Quantization::label`]). `1 bar`, `2 bars` and `4 bars` also work.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text
            .trim()
            .trim_end_matches(" bars")
            .trim_end_matches(" bar");
        Self::ALL.into_iter().find(|q| q.label() == text)
    }
}

impl fmt::Display for Quantization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => write!(f, "None"),
            Self::Bar => write!(f, "1 bar"),
            Self::TwoBars => write!(f, "2 bars"),
            Self::FourBars => write!(f, "4 bars"),
            other => write!(f, "{}", other.label()),
        }
    }
}

/// What a press and a release of a clip slot do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LaunchMode {
    /// A press launches the clip. A second press launches it again from the start.
    #[default]
    Trigger,
    /// A press launches the clip. The release stops it.
    Gate,
    /// A press launches the clip. The next press stops it.
    Toggle,
    /// While the slot is pressed, the clip launches again at each grid step. The release stops it.
    Repeat,
}

impl LaunchMode {
    /// All values, in the order of the menu.
    pub const ALL: [Self; 4] = [Self::Trigger, Self::Gate, Self::Toggle, Self::Repeat];

    /// The lower-case name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Trigger => "trigger",
            Self::Gate => "gate",
            Self::Toggle => "toggle",
            Self::Repeat => "repeat",
        }
    }

    /// Read a lower-case name (see [`LaunchMode::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.label() == text)
    }
}

/// The state of a clip slot for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotState {
    /// The slot has no clip.
    Empty,
    /// The clip does not play.
    Stopped,
    /// The clip starts at the next grid step.
    Queued,
    /// The clip plays.
    Playing,
    /// The clip plays and stops at the next grid step.
    Stopping,
    /// The slot records MIDI notes.
    Recording,
}

/// The content of a clip slot: an audio clip or a MIDI clip.
#[derive(Debug, Clone)]
pub enum SlotClip {
    /// An audio clip. Its `params.start` is not used: a launch sets the start.
    Audio(ClipModel),
    /// A MIDI clip.
    Midi(Arc<MidiClip>),
}

impl SlotClip {
    /// Tell if the content repeats until a stop.
    pub fn looped(&self) -> bool {
        match self {
            Self::Audio(clip) => clip.params.looped,
            Self::Midi(clip) => clip.looped,
        }
    }

    /// Set if the content repeats until a stop.
    pub fn set_looped(&mut self, looped: bool) {
        match self {
            Self::Audio(clip) => clip.params.looped = looped,
            Self::Midi(clip) => Arc::make_mut(clip).looped = looped,
        }
    }

    /// The audio clip, or `None` for a MIDI clip.
    pub fn audio(&self) -> Option<&ClipModel> {
        match self {
            Self::Audio(clip) => Some(clip),
            Self::Midi(_) => None,
        }
    }

    /// The MIDI clip, or `None` for an audio clip.
    pub fn midi(&self) -> Option<&Arc<MidiClip>> {
        match self {
            Self::Audio(_) => None,
            Self::Midi(clip) => Some(clip),
        }
    }
}

/// A clip in a clip slot.
#[derive(Debug, Clone)]
pub struct SlotModel {
    /// The name for people.
    pub name: String,
    /// The source audio file, or `None`.
    pub file: Option<PathBuf>,
    /// The clip. If it is looped, the content repeats until a stop.
    pub clip: SlotClip,
    /// What a press and a release do.
    pub mode: LaunchMode,
    /// The clip envelopes. The point positions are ticks from the clip launch.
    /// While the clip plays, they replace the arrangement automation of the track.
    pub envelopes: Vec<AutomationLane>,
}

impl SlotModel {
    /// Make a slot with a clip, the default launch mode and no clip envelopes.
    pub fn new(name: impl Into<String>, file: Option<PathBuf>, clip: SlotClip) -> Self {
        Self {
            name: name.into(),
            file,
            clip,
            mode: LaunchMode::default(),
            envelopes: Vec::new(),
        }
    }
}

/// A row of the Session view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneModel {
    /// The name for people.
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantization_steps_in_four_four() {
        let sig = TimeSignature::default();
        let steps: Vec<Option<f64>> = Quantization::ALL.iter().map(|q| q.ticks(sig)).collect();
        assert_eq!(
            steps,
            [
                None,
                Some(240.0),
                Some(480.0),
                Some(960.0),
                Some(3_840.0),
                Some(7_680.0),
                Some(15_360.0)
            ]
        );
    }

    #[test]
    fn bar_quantization_follows_time_signature() {
        let six_eight = TimeSignature::new(6, 8).unwrap();
        assert_eq!(Quantization::Bar.ticks(six_eight), Some(2_880.0));
    }

    #[test]
    fn quantization_labels_round_trip() {
        for q in Quantization::ALL {
            assert_eq!(Quantization::parse(q.label()), Some(q));
        }
        assert_eq!(Quantization::parse("2 bars"), Some(Quantization::TwoBars));
        assert_eq!(Quantization::parse("1 bar"), Some(Quantization::Bar));
        assert_eq!(Quantization::parse("3"), None);
    }

    #[test]
    fn launch_mode_labels_round_trip() {
        for mode in LaunchMode::ALL {
            assert_eq!(LaunchMode::parse(mode.label()), Some(mode));
        }
        assert_eq!(LaunchMode::parse("hold"), None);
    }
}
