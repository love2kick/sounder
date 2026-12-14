//! Audio tracks.

use std::fmt;

use sounder_dsp::SmoothedValue;

use crate::clip::{ClipParams, ClipPlayer, TransportFrame};

/// The length of a track gain ramp in seconds.
const GAIN_RAMP_SECONDS: f32 = 0.02;

/// The ID of a track. The UI thread gives the IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TrackId(pub u32);

impl fmt::Display for TrackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// An audio track: one clip player and a gain.
pub struct AudioTrack {
    id: TrackId,
    gain: SmoothedValue,
    player: ClipPlayer,
}

impl AudioTrack {
    /// Make a track. `gain` is a linear gain.
    pub fn new(id: TrackId, player: ClipPlayer, gain: f32, sample_rate: f32) -> Self {
        let ramp = SmoothedValue::ramp_samples_for(GAIN_RAMP_SECONDS, sample_rate);
        Self {
            id,
            gain: SmoothedValue::new(gain.max(0.0), ramp),
            player,
        }
    }

    /// The track ID.
    pub fn id(&self) -> TrackId {
        self.id
    }

    /// The clip player.
    pub fn player(&self) -> &ClipPlayer {
        &self.player
    }

    /// Change the gain with a short ramp. `gain` is a linear gain.
    pub fn set_gain(&mut self, gain: f32) {
        self.gain.set_target(gain.max(0.0));
    }

    /// Change the clip settings.
    pub fn set_clip_params(&mut self, params: ClipParams) {
        self.player.set_params(params);
    }

    /// Give the left and right sample for the current transport sample.
    pub(crate) fn next_frame(&mut self, transport: &TransportFrame) -> (f32, f32) {
        let (left, right) = self.player.next_frame(transport);
        let gain = self.gain.next_value();
        (left * gain, right * gain)
    }
}

impl fmt::Debug for AudioTrack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioTrack")
            .field("id", &self.id)
            .field("source", self.player.source())
            .finish_non_exhaustive()
    }
}
