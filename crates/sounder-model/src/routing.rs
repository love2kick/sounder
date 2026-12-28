//! Audio routing between tracks: groups, track outputs, audio inputs and side-chains.
//!
//! The tracks with their connections make a directed graph without cycles:
//!
//! - The output of a track goes to the master or to another track (a group
//!   track or an audio track). The receiving track adds it to its own signal
//!   before its device chain.
//! - An audio track can take the signal of another track as its audio input
//!   ([`AudioInput`]): the resample input. A MIDI track takes it for its instrument
//!   (a plugin with an input port).
//! - A device can take the signal of a track as its side-chain ([`Sidechain`]).
//!
//! [`crate::Project::routing_levels`] finds the order in which the tracks
//! must play, or the cycle that makes the routing impossible.

use serde::{Deserialize, Serialize};

use crate::project::TrackId;

/// The point in the signal flow of a track where a connection takes the signal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tap {
    /// Before the device chain: the clips, the instrument and the inputs.
    PreFx,
    /// After the device chain, before the volume, pan and mute.
    PostFx,
    /// After the volume, pan and mute.
    #[default]
    PostMixer,
}

impl Tap {
    /// All taps, in the order of the menus.
    pub const ALL: [Self; 3] = [Self::PreFx, Self::PostFx, Self::PostMixer];

    /// The name for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::PreFx => "Pre FX",
            Self::PostFx => "Post FX",
            Self::PostMixer => "Post mixer",
        }
    }

    /// Find a tap by the text of the console: `pre`, `post` or `mixer`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pre" | "prefx" => Some(Self::PreFx),
            "post" | "postfx" => Some(Self::PostFx),
            "mixer" | "postmixer" => Some(Self::PostMixer),
            _ => None,
        }
    }
}

/// The audio input of an audio track or a MIDI track from another track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioInput {
    /// The source track.
    pub track: TrackId,
    /// The point in the source track that gives the signal.
    pub tap: Tap,
}

/// The side-chain input of a device: the signal of a track controls the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sidechain {
    /// The source track.
    pub track: TrackId,
    /// The point in the source track that gives the signal.
    pub tap: Tap,
}

/// The crossfader assignment of a track.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Crossfade {
    /// The crossfader does not change the track.
    #[default]
    None,
    /// The track is on side A: full at the left end of the crossfader.
    A,
    /// The track is on side B: full at the right end of the crossfader.
    B,
}

impl Crossfade {
    /// The name for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "-",
            Self::A => "A",
            Self::B => "B",
        }
    }

    /// Give the gain of the assignment at crossfader position `position`
    /// (-1 is side A, 1 is side B). The curve keeps the constant power.
    pub fn gain(self, position: f32) -> f32 {
        let position = position.clamp(-1.0, 1.0);
        // Full gain up to the center, then a constant power fade to 0 at the other end.
        let fade = |t: f32| (t.max(0.0) * std::f32::consts::FRAC_PI_2).cos().max(0.0);
        match self {
            Self::None => 1.0,
            Self::A => fade(position),
            Self::B => fade(-position),
        }
    }
}

/// The routing settings of a track.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TrackRouting {
    /// Tells if the track is a group track: it has no clips, and the outputs
    /// of its member tracks go into it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    /// Tells if the views hide the member tracks of this group track.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
    /// The track that gets the output, or `None` for the master.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<TrackId>,
    /// The audio input from another track, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_input: Option<AudioInput>,
    /// The track delay in milliseconds: a positive value plays the track later,
    /// a negative value earlier.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub delay_ms: f32,
    /// The crossfader assignment.
    #[serde(default, skip_serializing_if = "is_no_crossfade")]
    pub crossfade: Crossfade,
    /// The channels of the audio input device that an audio track records
    /// and monitors.
    #[serde(default, skip_serializing_if = "ExternalInput::is_default")]
    pub external: ExternalInput,
    /// Tells if an audio track takes the master output as its input
    /// (resampling): it records the master and does not play it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resample: bool,
}

/// The channels of the audio input device for one track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalInput {
    /// The first channel, from 0.
    pub first: u16,
    /// Tells if the track takes two channels (`first` and `first + 1`), or one.
    pub stereo: bool,
}

impl Default for ExternalInput {
    fn default() -> Self {
        Self {
            first: 0,
            stereo: true,
        }
    }
}

impl ExternalInput {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The name for people: "1/2" for a pair, "3" for one channel.
    pub fn name(self) -> String {
        if self.stereo {
            format!("{}/{}", self.first + 1, self.first + 2)
        } else {
            format!("{}", self.first + 1)
        }
    }

    /// The channel indices of the input.
    pub fn channels(self) -> std::ops::Range<usize> {
        let first = usize::from(self.first);
        first..first + if self.stereo { 2 } else { 1 }
    }
}

impl TrackRouting {
    /// Tell if all settings have their default values.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_no_crossfade(value: &Crossfade) -> bool {
    *value == Crossfade::None
}

/// The largest track delay in milliseconds, in both directions.
pub const MAX_TRACK_DELAY_MS: f32 = 500.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossfade_gains_keep_power_and_full_center() {
        assert_eq!(Crossfade::None.gain(-1.0), 1.0);
        assert_eq!(Crossfade::A.gain(-1.0), 1.0);
        assert_eq!(Crossfade::A.gain(0.0), 1.0);
        assert_eq!(Crossfade::B.gain(0.0), 1.0);
        assert_eq!(Crossfade::A.gain(1.0), 0.0);
        assert_eq!(Crossfade::B.gain(-1.0), 0.0);
        let a = Crossfade::A.gain(0.5);
        assert!(a > 0.0 && a < 1.0, "{a}");
    }

    #[test]
    fn tap_parses_console_names() {
        assert_eq!(Tap::parse("pre"), Some(Tap::PreFx));
        assert_eq!(Tap::parse("mixer"), Some(Tap::PostMixer));
        assert_eq!(Tap::parse("x"), None);
    }
}
